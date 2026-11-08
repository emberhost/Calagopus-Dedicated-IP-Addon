use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod get {
    use serde::Serialize;
    use shared::{
        GetState,
        models::{server::GetServer, user::GetPermissionManager},
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(ToSchema, Serialize)]
    struct ResponsePool {
        id: i64,
        ip: String,
        ip_alias: Option<String>,
        #[schema(inline)]
        port_ranges: Vec<crate::models::PortRange>,
        allocation_limit: i32,
        enabled: bool,
        #[schema(inline)]
        stats: crate::models::PoolStats,
    }

    #[derive(ToSchema, Serialize)]
    struct ResponseAllocation {
        uuid: uuid::Uuid,
        ip: String,
        ip_alias: Option<String>,
        port: i32,
        notes: Option<String>,
        is_primary: bool,
        created: chrono::DateTime<chrono::Utc>,
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        pools: Vec<ResponsePool>,
        #[schema(inline)]
        allocations: Vec<ResponseAllocation>,
        primary_allocation_uuid: Option<uuid::Uuid>,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("server" = uuid::Uuid, Path, description = "The server ID"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
    ) -> ApiResponseResult {
        permissions.has_server_permission("allocations.read")?;

        let pools = crate::models::enabled_pools_for_server(&state.database, server.uuid).await?;
        let context = crate::models::server_context(&state.database, server.uuid)
            .await?
            .ok_or_else(|| anyhow::anyhow!("server not found"))?;

        let rows = sqlx::query(
            r#"
            SELECT na.uuid, na.ip, na.ip_alias, na.port, sa.notes, sa.created
            FROM server_allocations sa
            JOIN node_allocations na ON na.uuid = sa.allocation_uuid
            WHERE sa.server_uuid = $1
            ORDER BY na.port ASC
            "#,
        )
        .bind(server.uuid)
        .fetch_all(state.database.read())
        .await?;

        let mut allocations = Vec::new();
        for row in rows {
            use sqlx::Row as _;

            let ip: sqlx::types::ipnetwork::IpNetwork = row.try_get("ip")?;
            let port: i32 = row.try_get("port")?;

            let in_pool = pools
                .iter()
                .any(|pool| pool.ip == ip && pool.contains_port(port));

            if !in_pool {
                continue;
            }

            let allocation_uuid: uuid::Uuid = row.try_get("uuid")?;
            let created: chrono::NaiveDateTime = row.try_get("created")?;

            allocations.push(ResponseAllocation {
                uuid: allocation_uuid,
                ip: ip.ip().to_string(),
                ip_alias: row.try_get("ip_alias")?,
                port,
                notes: row.try_get("notes")?,
                is_primary: context.primary_allocation_uuid == Some(allocation_uuid),
                created: created.and_utc(),
            });
        }

        let mut response = Vec::with_capacity(pools.len());
        for pool in pools {
            let stats =
                crate::models::pool_stats(&state.database, context.node_uuid, server.uuid, &pool)
                    .await?;

            response.push(ResponsePool {
                id: pool.id,
                ip: pool.ip.ip().to_string(),
                ip_alias: pool.ip_alias,
                port_ranges: pool.port_ranges,
                allocation_limit: pool.allocation_limit,
                enabled: pool.enabled,
                stats,
            });
        }

        ApiResponse::new_serialized(Response {
            pools: response,
            allocations,
            primary_allocation_uuid: context.primary_allocation_uuid,
        })
        .ok()
    }
}

mod post {
    use axum::http::StatusCode;
    use serde::{Deserialize, Serialize};
    use shared::{
        GetState,
        models::{
            server::{GetServer, GetServerActivityLogger},
            user::GetPermissionManager,
        },
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(Deserialize, ToSchema)]
    pub struct Payload {
        pub pool_id: i64,
        pub port: i32,
    }

    #[derive(Serialize, ToSchema)]
    struct Response {
        allocation_uuid: uuid::Uuid,
        ip: String,
        port: i32,
    }

    #[utoipa::path(post, path = "/allocations", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("server" = uuid::Uuid, Path, description = "The server ID"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        permissions.has_server_permission("allocations.create")?;

        let Some(pool) =
            crate::models::enabled_pool_for_server(&state.database, server.uuid, data.pool_id)
                .await?
        else {
            return ApiResponse::error("This dedicated pool is not available for this server.")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        };

        let Some(context) = crate::models::server_context(&state.database, server.uuid).await?
        else {
            return ApiResponse::error("server not found")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        };

        // Serialise assignments on this pool so the limit cannot be bypassed by
        // two simultaneous requests (mirrors the panel's own allocation lock).
        let _lock = state
            .cache
            .lock(
                format!("dedicatedips::{}::{}", server.uuid, pool.id),
                Some(30),
                Some(5000),
            )
            .await?;

        let allocation_uuid = match crate::models::allocate_port(
            &state.database,
            server.uuid,
            &context,
            &pool,
            data.port,
        )
        .await
        {
            Ok(uuid) => uuid,
            Err(crate::models::AllocateError::PoolMissing) => {
                return ApiResponse::error("This dedicated pool is not available for this server.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            Err(crate::models::AllocateError::PortOutOfRange) => {
                return ApiResponse::error("The port must be within your allowed ranges.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            Err(crate::models::AllocateError::LimitReached(limit)) => {
                return ApiResponse::error(format!(
                    "Cannot assign additional dedicated allocations: limit of {limit} has been reached for this IP."
                ))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
            }
            Err(crate::models::AllocateError::NoPortsAvailable) => {
                return ApiResponse::error("No ports are available.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            Err(crate::models::AllocateError::PortTakenByOther) => {
                return ApiResponse::error("That port is already assigned to another server.")
                    .with_status(StatusCode::CONFLICT)
                    .ok();
            }
            Err(crate::models::AllocateError::PortAlreadyOnServer) => {
                return ApiResponse::error("This server already has an allocation on that port.")
                    .with_status(StatusCode::CONFLICT)
                    .ok();
            }
            Err(crate::models::AllocateError::Database(err)) => return Err(err.into()),
            Err(crate::models::AllocateError::Internal(err)) => {
                return Err(anyhow::anyhow!(err).into());
            }
        };

        activity_logger
            .log(
                "server:allocation.create",
                serde_json::json!({
                    "ip": pool.ip.ip().to_string(),
                    "ip_alias": pool.ip_alias,
                    "port": data.port,
                }),
            )
            .await;

        ApiResponse::new_serialized(Response {
            allocation_uuid,
            ip: pool.ip.ip().to_string(),
            port: data.port,
        })
        .ok()
    }
}

mod delete {
    use axum::{extract::Path, http::StatusCode};
    use shared::{
        GetState,
        models::{
            server::{GetServer, GetServerActivityLogger},
            user::GetPermissionManager,
        },
        response::{ApiResponse, ApiResponseResult},
    };

    #[utoipa::path(delete, path = "/allocations/{allocation}", responses(
        (status = OK, body = ()),
        (status = BAD_REQUEST, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("server" = uuid::Uuid, Path, description = "The server ID"),
        ("allocation" = uuid::Uuid, Path, description = "The allocation ID"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        server: GetServer,
        activity_logger: GetServerActivityLogger,
        Path((_server_uuid, allocation_uuid)): Path<(uuid::Uuid, uuid::Uuid)>,
    ) -> ApiResponseResult {
        permissions.has_server_permission("allocations.delete")?;

        match crate::models::delete_dedicated_allocation(&state, server.uuid, allocation_uuid).await
        {
            Ok(()) => {}
            Err(crate::models::DeleteError::NotFound) => {
                return ApiResponse::error("This allocation does not belong to this server.")
                    .with_status(StatusCode::NOT_FOUND)
                    .ok();
            }
            Err(crate::models::DeleteError::PrimaryAllocation) => {
                return ApiResponse::error("You cannot delete the primary allocation for this server.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            Err(crate::models::DeleteError::NotInPool) => {
                return ApiResponse::error("This allocation is not part of a dedicated IP pool.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            Err(crate::models::DeleteError::Database(err)) => return Err(err.into()),
            Err(crate::models::DeleteError::Internal(err)) => {
                return Err(anyhow::anyhow!(err).into());
            }
        }

        activity_logger
            .log(
                "server:allocation.delete",
                serde_json::json!({ "allocation_uuid": allocation_uuid }),
            )
            .await;

        ApiResponse::new_serialized(serde_json::json!({})).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get::route))
        .routes(routes!(post::route))
        .routes(routes!(delete::route))
        .with_state(state.clone())
}
