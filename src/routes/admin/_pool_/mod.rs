use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod delete {
    use axum::{extract::Path, http::StatusCode};
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };

    #[utoipa::path(delete, path = "/", responses(
        (status = OK, body = ()),
        (status = NOT_FOUND, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("pool" = i64, Path, description = "The pool ID"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        Path(pool_id): Path<i64>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.allocations")?;

        let Some(pool) = crate::models::pool_by_id(&state.database, pool_id).await? else {
            return ApiResponse::error("Pool could not be found.")
                .with_status(StatusCode::NOT_FOUND)
                .ok();
        };

        crate::models::delete_pool(&state.database, pool_id).await?;
        crate::models::sync_server_budget(&state.database, pool.server_uuid).await?;

        ApiResponse::new_serialized(serde_json::json!({})).ok()
    }
}

mod patch {
    use axum::{extract::Path, http::StatusCode};
    use serde::Deserialize;
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(Deserialize, ToSchema)]
    pub struct Payload {
        pub enabled: bool,
    }

    #[utoipa::path(patch, path = "/", responses(
        (status = OK, body = ()),
        (status = NOT_FOUND, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("pool" = i64, Path, description = "The pool ID"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        Path(pool_id): Path<i64>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.allocations")?;

        let Some(pool) = crate::models::pool_by_id(&state.database, pool_id).await? else {
            return ApiResponse::error("Pool could not be found.")
                .with_status(StatusCode::NOT_FOUND)
                .ok();
        };

        crate::models::set_pool_enabled(&state.database, pool_id, data.enabled).await?;
        crate::models::sync_server_budget(&state.database, pool.server_uuid).await?;

        ApiResponse::new_serialized(serde_json::json!({})).ok()
    }
}

mod put {
    use axum::{extract::Path, http::StatusCode};
    use serde::Deserialize;
    use sqlx::types::ipnetwork::IpNetwork;
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(Deserialize, ToSchema)]
    pub struct Payload {
        pub ip: String,
        #[serde(default)]
        pub ip_alias: Option<String>,
        #[schema(inline)]
        pub ranges: Vec<crate::models::PortRange>,
        #[serde(default)]
        pub allocation_limit: Option<i32>,
        #[serde(default)]
        pub enabled: Option<bool>,
    }

    #[utoipa::path(put, path = "/", responses(
        (status = OK, body = ()),
        (status = BAD_REQUEST, body = shared::ApiError),
        (status = NOT_FOUND, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("pool" = i64, Path, description = "The pool ID"),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        Path(pool_id): Path<i64>,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.allocations")?;

        let Some(pool) = crate::models::pool_by_id(&state.database, pool_id).await? else {
            return ApiResponse::error("Pool could not be found.")
                .with_status(StatusCode::NOT_FOUND)
                .ok();
        };

        let ip: std::net::IpAddr = match data.ip.parse() {
            Ok(ip @ std::net::IpAddr::V4(_)) => ip,
            Ok(std::net::IpAddr::V6(_)) => {
                return ApiResponse::error(
                    "Only IPv4 addresses are supported for dedicated pools.",
                )
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
            }
            Err(_) => {
                return ApiResponse::error("The dedicated IP is not a valid IP address.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
        };

        let ranges = match crate::models::validate_port_ranges(&data.ranges) {
            Ok(ranges) => ranges,
            Err(err) => {
                return ApiResponse::error(err)
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok()
            }
        };

        let new_ip =
            IpNetwork::new(ip, 32).map_err(|err| anyhow::anyhow!("invalid IP address: {err}"))?;

        let Some(context) = crate::models::server_context(&state.database, pool.server_uuid).await?
        else {
            return ApiResponse::error("The server for this pool no longer exists.")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        };

        let stats =
            crate::models::pool_stats(&state.database, context.node_uuid, pool.server_uuid, &pool)
                .await?;

        let allocation_limit = data.allocation_limit.unwrap_or(0).max(0);

        if allocation_limit > 0 && stats.assigned_to_server > allocation_limit as i64 {
            return ApiResponse::error(format!(
                "Dedicated allocation limit cannot be set below the {} allocation(s) already assigned on this IP.",
                stats.assigned_to_server
            ))
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        if new_ip != pool.ip && stats.assigned_to_server > 0 {
            return ApiResponse::error(
                "Cannot change the dedicated IP while allocations are still assigned. Remove those allocations first.",
            )
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        let assigned_ports = crate::models::assigned_ports(
            &state.database,
            context.node_uuid,
            pool.server_uuid,
            &pool,
        )
        .await?;

        for port in assigned_ports {
            if !ranges.iter().any(|range| range.contains(port)) {
                return ApiResponse::error(format!(
                    "Cannot remove port range coverage: port {port} is currently assigned to this server."
                ))
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
            }
        }

        if crate::models::pool_ip_taken_on_node(
            &state.database,
            pool.server_uuid,
            new_ip,
            Some(pool_id),
        )
        .await?
        {
            return ApiResponse::error(
                "Another server on this node already has a dedicated pool for that IP.",
            )
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        let conflict: Option<i64> = sqlx::query_scalar(
            r#"
            SELECT id FROM dev_andyishereboi_dedicatedallocationpool_pools
            WHERE server_uuid = $1 AND ip = $2 AND id <> $3
            "#,
        )
        .bind(pool.server_uuid)
        .bind(new_ip)
        .bind(pool_id)
        .fetch_optional(state.database.read())
        .await?;

        if conflict.is_some() {
            return ApiResponse::error(
                "This server already has a dedicated pool configured for that IP.",
            )
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        crate::models::update_pool(
            &state.database,
            pool_id,
            new_ip,
            data.ip_alias.as_deref().filter(|v| !v.trim().is_empty()),
            &ranges,
            allocation_limit,
            data.enabled.unwrap_or(pool.enabled),
        )
        .await?;

        crate::models::sync_server_budget(&state.database, pool.server_uuid).await?;

        ApiResponse::new_serialized(serde_json::json!({})).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(put::route))
        .routes(routes!(patch::route))
        .routes(routes!(delete::route))
        .with_state(state.clone())
}
