use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod get {
    use serde::Serialize;
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };
    use sqlx::Row;
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct Summary {
        pools: i64,
        enabled: i64,
        assigned: i64,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        pools: Vec<crate::models::AdminPool>,
        #[schema(inline)]
        summary: Summary,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.read")?;

        let rows = crate::models::all_pools(&state.database).await?;

        let mut pools = Vec::with_capacity(rows.len());
        let mut enabled = 0i64;
        let mut assigned_total = 0i64;

        for row in &rows {
            let pool = crate::models::Pool {
                id: row.try_get("id")?,
                server_uuid: row.try_get("server_uuid")?,
                ip: row.try_get("ip")?,
                ip_alias: row.try_get("ip_alias")?,
                port_ranges: crate::models::parse_ranges(
                    &row.try_get::<serde_json::Value, _>("port_ranges")?,
                ),
                allocation_limit: row.try_get("allocation_limit")?,
                enabled: row.try_get("enabled")?,
            };

            let node_uuid: uuid::Uuid = row.try_get("node_uuid")?;
            let stats =
                crate::models::pool_stats(&state.database, node_uuid, pool.server_uuid, &pool)
                    .await?;

            if pool.enabled {
                enabled += 1;
            }
            assigned_total += stats.assigned_to_server;

            pools.push(crate::models::AdminPool {
                id: pool.id,
                server_uuid: pool.server_uuid,
                server_name: row.try_get("server_name")?,
                server_short_id: row.try_get("server_short_id").ok(),
                owner: row.try_get("owner").ok(),
                node_name: row.try_get("node_name").ok(),
                ip: pool.ip.ip().to_string(),
                ip_alias: pool.ip_alias,
                port_ranges: pool.port_ranges,
                allocation_limit: pool.allocation_limit,
                enabled: pool.enabled,
                stats,
            });
        }

        ApiResponse::new_serialized(Response {
            summary: Summary {
                pools: pools.len() as i64,
                enabled,
                assigned: assigned_total,
            },
            pools,
        })
        .ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get::route))
        .with_state(state.clone())
}
