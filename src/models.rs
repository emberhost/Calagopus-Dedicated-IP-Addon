use serde::{Deserialize, Serialize};
use shared::models::{node_allocation::NodeAllocation, server_allocation::ServerAllocation};
use sqlx::{Row, postgres::PgRow, types::ipnetwork::IpNetwork};
use utoipa::ToSchema;
use uuid::Uuid;

pub const PORT_MIN: i32 = 1;
pub const PORT_MAX: i32 = 65535;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PortRange {
    pub start: i32,
    pub end: i32,
}

impl PortRange {
    pub fn contains(&self, port: i32) -> bool {
        port >= self.start && port <= self.end
    }
}

/// Sorts and merges overlapping/adjacent ranges, dropping anything invalid.
pub fn normalize_port_ranges(ranges: &[PortRange]) -> Vec<PortRange> {
    let mut valid: Vec<PortRange> = ranges
        .iter()
        .copied()
        .filter(|r| r.start >= PORT_MIN && r.end <= PORT_MAX && r.start <= r.end)
        .collect();

    if valid.is_empty() {
        return Vec::new();
    }

    valid.sort_by_key(|r| r.start);

    let mut merged: Vec<PortRange> = Vec::with_capacity(valid.len());
    let mut current = valid[0];

    for range in valid.into_iter().skip(1) {
        if range.start <= current.end.saturating_add(1) {
            current.end = current.end.max(range.end);
        } else {
            merged.push(current);
            current = range;
        }
    }

    merged.push(current);
    merged
}

pub fn count_ports(ranges: &[PortRange]) -> i64 {
    ranges
        .iter()
        .map(|r| (r.end - r.start) as i64 + 1)
        .sum()
}

/// Validates ranges the way the original addon did, with human readable errors.
pub fn validate_port_ranges(ranges: &[PortRange]) -> Result<Vec<PortRange>, String> {
    for (index, range) in ranges.iter().enumerate() {
        if range.start < PORT_MIN || range.end > PORT_MAX {
            return Err(format!(
                "Port range #{} is invalid: ports must be between {} and {}.",
                index + 1,
                PORT_MIN,
                PORT_MAX
            ));
        }

        if range.start > range.end {
            return Err(format!(
                "Port range #{} is invalid: start must be less than or equal to end.",
                index + 1
            ));
        }
    }

    let normalized = normalize_port_ranges(ranges);
    if normalized.is_empty() {
        return Err("Add at least one valid port range.".to_string());
    }

    Ok(normalized)
}

pub fn parse_ranges(value: &serde_json::Value) -> Vec<PortRange> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PoolStats {
    pub total: i64,
    pub used: i64,
    pub available: i64,
    pub assigned_to_server: i64,
    pub usage_percent: f64,
}

#[derive(Clone, Debug)]
pub struct Pool {
    pub id: i64,
    pub server_uuid: Uuid,
    pub ip: IpNetwork,
    pub ip_alias: Option<String>,
    pub port_ranges: Vec<PortRange>,
    pub allocation_limit: i32,
    pub enabled: bool,
}

impl Pool {
    pub fn contains_port(&self, port: i32) -> bool {
        self.port_ranges.iter().any(|r| r.contains(port))
    }

    pub fn total_ports(&self) -> i64 {
        count_ports(&self.port_ranges)
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminPool {
    pub id: i64,
    pub server_uuid: Uuid,
    pub server_name: String,
    pub server_short_id: Option<i32>,
    pub owner: Option<String>,
    pub node_name: Option<String>,
    pub ip: String,
    pub ip_alias: Option<String>,
    pub port_ranges: Vec<PortRange>,
    pub allocation_limit: i32,
    pub enabled: bool,
    pub stats: PoolStats,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct ServerOption {
    pub uuid: Uuid,
    pub name: String,
    pub short_id: Option<i32>,
    pub owner: Option<String>,
    pub node_name: Option<String>,
}

fn pool_from_row(row: &PgRow) -> Result<Pool, sqlx::Error> {
    let ranges: serde_json::Value = row.try_get("port_ranges")?;

    Ok(Pool {
        id: row.try_get("id")?,
        server_uuid: row.try_get("server_uuid")?,
        ip: row.try_get("ip")?,
        ip_alias: row.try_get("ip_alias")?,
        port_ranges: parse_ranges(&ranges),
        allocation_limit: row.try_get("allocation_limit")?,
        enabled: row.try_get("enabled")?,
    })
}

pub async fn pool_stats(
    database: &shared::database::Database,
    node_uuid: Uuid,
    server_uuid: Uuid,
    pool: &Pool,
) -> Result<PoolStats, sqlx::Error> {
    let starts: Vec<i32> = pool.port_ranges.iter().map(|r| r.start).collect();
    let ends: Vec<i32> = pool.port_ranges.iter().map(|r| r.end).collect();

    let used: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM node_allocations na
        WHERE
            na.node_uuid = $1
            AND na.ip = $2
            AND EXISTS (
                SELECT 1 FROM UNNEST($3::int[], $4::int[]) AS r(s, e)
                WHERE na.port BETWEEN r.s AND r.e
            )
        "#,
    )
    .bind(node_uuid)
    .bind(pool.ip)
    .bind(&starts)
    .bind(&ends)
    .fetch_one(database.read())
    .await?;

    let assigned: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM node_allocations na
        JOIN server_allocations sa ON sa.allocation_uuid = na.uuid
        WHERE
            na.node_uuid = $1
            AND na.ip = $2
            AND sa.server_uuid = $5
            AND EXISTS (
                SELECT 1 FROM UNNEST($3::int[], $4::int[]) AS r(s, e)
                WHERE na.port BETWEEN r.s AND r.e
            )
        "#,
    )
    .bind(node_uuid)
    .bind(pool.ip)
    .bind(&starts)
    .bind(&ends)
    .bind(server_uuid)
    .fetch_one(database.read())
    .await?;

    let total = pool.total_ports();
    let available = (total - used).max(0);

    Ok(PoolStats {
        total,
        used,
        available,
        assigned_to_server: assigned,
        usage_percent: if total > 0 {
            ((used as f64 / total as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        },
    })
}

pub async fn assigned_ports(
    database: &shared::database::Database,
    node_uuid: Uuid,
    server_uuid: Uuid,
    pool: &Pool,
) -> Result<Vec<i32>, sqlx::Error> {
    let starts: Vec<i32> = pool.port_ranges.iter().map(|r| r.start).collect();
    let ends: Vec<i32> = pool.port_ranges.iter().map(|r| r.end).collect();

    sqlx::query_scalar(
        r#"
        SELECT na.port
        FROM node_allocations na
        JOIN server_allocations sa ON sa.allocation_uuid = na.uuid
        WHERE
            na.node_uuid = $1
            AND na.ip = $2
            AND sa.server_uuid = $5
            AND EXISTS (
                SELECT 1 FROM UNNEST($3::int[], $4::int[]) AS r(s, e)
                WHERE na.port BETWEEN r.s AND r.e
            )
        "#,
    )
    .bind(node_uuid)
    .bind(pool.ip)
    .bind(&starts)
    .bind(&ends)
    .bind(server_uuid)
    .fetch_all(database.read())
    .await
}

pub async fn enabled_pools_for_server(
    database: &shared::database::Database,
    server_uuid: Uuid,
) -> Result<Vec<Pool>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT id, server_uuid, ip, ip_alias, port_ranges, allocation_limit, enabled
        FROM dev_andyishereboi_dedicatedallocationpool_pools
        WHERE server_uuid = $1 AND enabled = TRUE
        ORDER BY id ASC
        "#,
    )
    .bind(server_uuid)
    .fetch_all(database.read())
    .await?;

    rows.iter().map(pool_from_row).collect()
}

pub async fn enabled_pool_for_server(
    database: &shared::database::Database,
    server_uuid: Uuid,
    pool_id: i64,
) -> Result<Option<Pool>, sqlx::Error> {
    let row = sqlx::query(
        r#"
        SELECT id, server_uuid, ip, ip_alias, port_ranges, allocation_limit, enabled
        FROM dev_andyishereboi_dedicatedallocationpool_pools
        WHERE id = $1 AND server_uuid = $2 AND enabled = TRUE
        "#,
    )
    .bind(pool_id)
    .bind(server_uuid)
    .fetch_optional(database.read())
    .await?;

    row.as_ref().map(pool_from_row).transpose()
}

pub async fn pool_by_id(
    database: &shared::database::Database,
    pool_id: i64,
) -> Result<Option<Pool>, sqlx::Error> {
    let row = sqlx::query(
        r#"
        SELECT id, server_uuid, ip, ip_alias, port_ranges, allocation_limit, enabled
        FROM dev_andyishereboi_dedicatedallocationpool_pools
        WHERE id = $1
        "#,
    )
    .bind(pool_id)
    .fetch_optional(database.read())
    .await?;

    row.as_ref().map(pool_from_row).transpose()
}

pub async fn all_pools(database: &shared::database::Database) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query(
        r#"
        SELECT
            p.id,
            p.server_uuid,
            p.ip,
            p.ip_alias,
            p.port_ranges,
            p.allocation_limit,
            p.enabled,
            s.name AS server_name,
            s.uuid_short AS server_short_id,
            s.node_uuid,
            u.username AS owner,
            n.name AS node_name
        FROM dev_andyishereboi_dedicatedallocationpool_pools p
        JOIN servers s ON s.uuid = p.server_uuid
        LEFT JOIN users u ON u.uuid = s.owner_uuid
        LEFT JOIN nodes n ON n.uuid = s.node_uuid
        ORDER BY p.id DESC
        "#,
    )
    .fetch_all(database.read())
    .await
}

pub async fn insert_pool(
    database: &shared::database::Database,
    server_uuid: Uuid,
    ip: IpNetwork,
    ip_alias: Option<&str>,
    ranges: &[PortRange],
    allocation_limit: i32,
    enabled: bool,
) -> Result<i64, sqlx::Error> {
    let ranges_json = serde_json::to_value(ranges).unwrap_or_else(|_| serde_json::json!([]));
    let port_start = ranges.iter().map(|r| r.start).min().unwrap_or(0);
    let port_end = ranges.iter().map(|r| r.end).max().unwrap_or(0);

    let row = sqlx::query(
        r#"
        INSERT INTO dev_andyishereboi_dedicatedallocationpool_pools
            (server_uuid, ip, ip_alias, port_ranges, port_start, port_end, allocation_limit, enabled)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id
        "#,
    )
    .bind(server_uuid)
    .bind(ip)
    .bind(ip_alias)
    .bind(ranges_json)
    .bind(port_start)
    .bind(port_end)
    .bind(allocation_limit)
    .bind(enabled)
    .fetch_one(database.write())
    .await?;

    row.try_get("id")
}

pub async fn update_pool(
    database: &shared::database::Database,
    pool_id: i64,
    ip: IpNetwork,
    ip_alias: Option<&str>,
    ranges: &[PortRange],
    allocation_limit: i32,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    let ranges_json = serde_json::to_value(ranges).unwrap_or_else(|_| serde_json::json!([]));
    let port_start = ranges.iter().map(|r| r.start).min().unwrap_or(0);
    let port_end = ranges.iter().map(|r| r.end).max().unwrap_or(0);

    sqlx::query(
        r#"
        UPDATE dev_andyishereboi_dedicatedallocationpool_pools
        SET
            ip = $2,
            ip_alias = $3,
            port_ranges = $4,
            port_start = $5,
            port_end = $6,
            allocation_limit = $7,
            enabled = $8,
            updated = NOW()
        WHERE id = $1
        "#,
    )
    .bind(pool_id)
    .bind(ip)
    .bind(ip_alias)
    .bind(ranges_json)
    .bind(port_start)
    .bind(port_end)
    .bind(allocation_limit)
    .bind(enabled)
    .execute(database.write())
    .await?;

    Ok(())
}

pub async fn set_pool_enabled(
    database: &shared::database::Database,
    pool_id: i64,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE dev_andyishereboi_dedicatedallocationpool_pools
        SET enabled = $2, updated = NOW()
        WHERE id = $1
        "#,
    )
    .bind(pool_id)
    .bind(enabled)
    .execute(database.write())
    .await?;

    Ok(())
}

pub async fn delete_pool(
    database: &shared::database::Database,
    pool_id: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM dev_andyishereboi_dedicatedallocationpool_pools WHERE id = $1")
        .bind(pool_id)
        .execute(database.write())
        .await?;

    Ok(())
}

pub async fn search_servers(
    database: &shared::database::Database,
    search: &str,
    page: i64,
    per_page: i64,
) -> Result<Vec<ServerOption>, sqlx::Error> {
    let like = format!("%{}%", search);

    let rows = sqlx::query(
        r#"
        SELECT
            s.uuid,
            s.name,
            s.uuid_short AS short_id,
            u.username AS owner,
            n.name AS node_name
        FROM servers s
        LEFT JOIN users u ON u.uuid = s.owner_uuid
        LEFT JOIN nodes n ON n.uuid = s.node_uuid
        WHERE
            $1 = '%%'
            OR s.name ILIKE $1
            OR s.uuid::text ILIKE $1
            OR s.uuid_short::text = $2
            OR u.username ILIKE $1
            OR u.email ILIKE $1
            OR n.name ILIKE $1
        ORDER BY s.name ASC
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(&like)
    .bind(search)
    .bind(per_page)
    .bind((page - 1).max(0) * per_page)
    .fetch_all(database.read())
    .await?;

    Ok(rows
        .iter()
        .map(|row| ServerOption {
            uuid: row.try_get("uuid").unwrap_or_default(),
            name: row.try_get("name").unwrap_or_default(),
            short_id: row.try_get("short_id").ok(),
            owner: row.try_get("owner").ok(),
            node_name: row.try_get("node_name").ok(),
        })
        .collect())
}

/// Returns the node/pool context needed when assigning ports to a server.
pub struct ServerContext {
    pub node_uuid: Uuid,
    pub primary_allocation_uuid: Option<Uuid>,
}

pub async fn server_context(
    database: &shared::database::Database,
    server_uuid: Uuid,
) -> Result<Option<ServerContext>, sqlx::Error> {
    let row = sqlx::query(
        r#"
        SELECT node_uuid, allocation_uuid AS primary_allocation_uuid
        FROM servers
        WHERE uuid = $1
        "#,
    )
    .bind(server_uuid)
    .fetch_optional(database.read())
    .await?;

    Ok(row.map(|row| ServerContext {
        node_uuid: row.get("node_uuid"),
        primary_allocation_uuid: row.get("primary_allocation_uuid"),
    }))
}

pub enum AllocateError {
    PoolMissing,
    PortOutOfRange,
    LimitReached(i32),
    NoPortsAvailable,
    PortTakenByOther,
    PortAlreadyOnServer,
    Database(sqlx::Error),
    Internal(String),
}

impl From<sqlx::Error> for AllocateError {
    fn from(value: sqlx::Error) -> Self {
        AllocateError::Database(value)
    }
}

/// Assigns a dedicated port from a pool to a server, creating the node allocation
/// when it does not exist yet.
pub async fn allocate_port(
    database: &shared::database::Database,
    server_uuid: Uuid,
    context: &ServerContext,
    pool: &Pool,
    port: i32,
) -> Result<Uuid, AllocateError> {
    if !pool.contains_port(port) || !(PORT_MIN..=PORT_MAX).contains(&port) {
        return Err(AllocateError::PortOutOfRange);
    }

    let stats = pool_stats(database, context.node_uuid, server_uuid, pool).await?;

    if pool.allocation_limit > 0 && stats.assigned_to_server >= pool.allocation_limit as i64 {
        return Err(AllocateError::LimitReached(pool.allocation_limit));
    }

    if stats.available <= 0 {
        return Err(AllocateError::NoPortsAvailable);
    }

    let existing = sqlx::query(
        r#"
        SELECT na.uuid, sa.server_uuid
        FROM node_allocations na
        LEFT JOIN server_allocations sa ON sa.allocation_uuid = na.uuid
        WHERE na.node_uuid = $1 AND na.ip = $2 AND na.port = $3
        "#,
    )
    .bind(context.node_uuid)
    .bind(pool.ip)
    .bind(port)
    .fetch_optional(database.read())
    .await?;

    let allocation_uuid = match existing {
        Some(row) => {
            let uuid: Uuid = row.get("uuid");
            let assigned_to: Option<Uuid> = row.get("server_uuid");

            match assigned_to {
                Some(owner) if owner == server_uuid => {
                    return Err(AllocateError::PortAlreadyOnServer)
                }
                Some(_) => return Err(AllocateError::PortTakenByOther),
                None => {
                    ServerAllocation::create(database, server_uuid, uuid)
                        .await
                        .map_err(|err| AllocateError::Internal(err.to_string()))?;

                    uuid
                }
            }
        }
        None => {
            NodeAllocation::create(
                database,
                context.node_uuid,
                &pool.ip,
                pool.ip_alias.as_deref(),
                port,
            )
            .await
            .map_err(|err| AllocateError::Internal(err.to_string()))?;

            let uuid: Uuid = sqlx::query_scalar(
                "SELECT uuid FROM node_allocations WHERE node_uuid = $1 AND ip = $2 AND port = $3",
            )
            .bind(context.node_uuid)
            .bind(pool.ip)
            .bind(port)
            .fetch_one(database.read())
            .await?;

            ServerAllocation::create(database, server_uuid, uuid)
                .await
                .map_err(|err| AllocateError::Internal(err.to_string()))?;

            uuid
        }
    };

    Ok(allocation_uuid)
}

pub enum DeleteError {
    NotFound,
    PrimaryAllocation,
    NotInPool,
    Database(sqlx::Error),
    Internal(String),
}

impl From<sqlx::Error> for DeleteError {
    fn from(value: sqlx::Error) -> Self {
        DeleteError::Database(value)
    }
}

pub async fn delete_dedicated_allocation(
    state: &shared::State,
    server_uuid: Uuid,
    allocation_uuid: Uuid,
) -> Result<(), DeleteError> {
    use shared::models::DeletableModel as _;

    let Some(allocation) = ServerAllocation::by_server_uuid_uuid(
        &state.database,
        server_uuid,
        allocation_uuid,
    )
    .await
    .map_err(|err| DeleteError::Internal(err.to_string()))?
    else {
        return Err(DeleteError::NotFound);
    };

    let primary: Option<Uuid> =
        sqlx::query_scalar("SELECT allocation_uuid FROM servers WHERE uuid = $1")
            .bind(server_uuid)
            .fetch_optional(state.database.read())
            .await?;

    if primary == Some(allocation_uuid) {
        return Err(DeleteError::PrimaryAllocation);
    }

    let pools = enabled_pools_for_server(&state.database, server_uuid).await?;
    let in_pool = pools
        .iter()
        .any(|pool| pool.ip == allocation.allocation.ip && pool.contains_port(allocation.allocation.port));

    if !in_pool {
        return Err(DeleteError::NotInPool);
    }

    // Goes through the model so the panel's delete handlers run (the extension
    // registers one that removes the node allocation for pool ports).
    allocation
        .delete(state, ())
        .await
        .map_err(|err| DeleteError::Internal(err.to_string()))?;

    Ok(())
}

/// True when another pool (on the same node) already uses this IP.
pub async fn pool_ip_taken_on_node(
    database: &shared::database::Database,
    server_uuid: Uuid,
    ip: IpNetwork,
    exclude_pool_id: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let taken: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT p.id
        FROM dev_andyishereboi_dedicatedallocationpool_pools p
        JOIN servers s ON s.uuid = p.server_uuid
        WHERE
            p.ip = $2
            AND s.node_uuid = (SELECT node_uuid FROM servers WHERE uuid = $1)
            AND ($3::bigint IS NULL OR p.id <> $3)
        LIMIT 1
        "#,
    )
    .bind(server_uuid)
    .bind(ip)
    .bind(exclude_pool_id)
    .fetch_optional(database.read())
    .await?;

    Ok(taken.is_some())
}

/// Recomputes a server's allocation budget as `base + sum(enabled pool limits)`
/// so dedicated ports never eat into the server's own allocation quota.
///
/// `base_limit` is the administrator's intended regular quota; it is stored so
/// pool changes are reversible. If the value in `servers.allocation_limit` no
/// longer matches what we last wrote (an admin edited it by hand), the current
/// value is adopted as the new total and re-based, so we never fight manual
/// edits.
pub async fn sync_server_budget(
    database: &shared::database::Database,
    server_uuid: Uuid,
) -> Result<(), sqlx::Error> {
    let reserved: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(allocation_limit), 0)
        FROM dev_andyishereboi_dedicatedallocationpool_pools
        WHERE server_uuid = $1 AND enabled = TRUE AND allocation_limit > 0
        "#,
    )
    .bind(server_uuid)
    .fetch_one(database.read())
    .await?;

    let current: Option<i32> = sqlx::query_scalar("SELECT allocation_limit FROM servers WHERE uuid = $1")
        .bind(server_uuid)
        .fetch_optional(database.read())
        .await?;

    let Some(current) = current else {
        // Server is gone; nothing to budget.
        return Ok(());
    };

    let stored: Option<(i32, i32)> = sqlx::query_as(
        "SELECT base_limit, reserved_limit FROM dev_andyishereboi_dedicatedallocationpool_budgets
         WHERE server_uuid = $1",
    )
    .bind(server_uuid)
    .fetch_optional(database.read())
    .await?;

    let reserved_i32 = i32::try_from(reserved).unwrap_or(i32::MAX);

    let base = match stored {
        None => current,
        Some((base, previous_reserved)) => {
            let expected = base.saturating_add(previous_reserved);
            if current == expected {
                base
            } else {
                current.saturating_sub(reserved_i32).max(0)
            }
        }
    };

    let total = base.saturating_add(reserved_i32);

    if total != current {
        sqlx::query("UPDATE servers SET allocation_limit = $2 WHERE uuid = $1")
            .bind(server_uuid)
            .bind(total)
            .execute(database.write())
            .await?;
    }

    sqlx::query(
        r#"
        INSERT INTO dev_andyishereboi_dedicatedallocationpool_budgets
            (server_uuid, base_limit, reserved_limit, updated)
        VALUES ($1, $2, $3, NOW())
        ON CONFLICT (server_uuid)
        DO UPDATE SET base_limit = $2, reserved_limit = $3, updated = NOW()
        "#,
    )
    .bind(server_uuid)
    .bind(base)
    .bind(reserved_i32)
    .execute(database.write())
    .await?;

    Ok(())
}

/// Re-syncs every server that has pools or a stored budget. Run on startup so
/// the numbers self-heal after manual edits or a crashed update.
pub async fn sync_all_budgets(database: &shared::database::Database) -> Result<(), sqlx::Error> {
    let servers: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT server_uuid FROM dev_andyishereboi_dedicatedallocationpool_pools
        UNION
        SELECT server_uuid FROM dev_andyishereboi_dedicatedallocationpool_budgets
        "#,
    )
    .fetch_all(database.read())
    .await?;

    for server_uuid in servers {
        if let Err(err) = sync_server_budget(database, server_uuid).await {
            tracing::warn!(%server_uuid, %err, "failed to sync dedicated allocation budget");
        }
    }

    Ok(())
}
