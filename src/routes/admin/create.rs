use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod post {
    use axum::http::StatusCode;
    use serde::{Deserialize, Serialize};
    use sqlx::types::ipnetwork::IpNetwork;
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;
    use uuid::Uuid;

    #[derive(Deserialize, ToSchema)]
    pub struct Payload {
        pub server_uuid: Uuid,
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

    #[derive(Serialize, ToSchema)]
    struct Response {
        id: i64,
    }

    #[utoipa::path(post, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = BAD_REQUEST, body = shared::ApiError),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), request_body = inline(Payload))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        shared::Payload(data): shared::Payload<Payload>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.allocations")?;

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

        let allocation_limit = data.allocation_limit.unwrap_or(0).max(0);

        let context = crate::models::server_context(&state.database, data.server_uuid).await?;
        if context.is_none() {
            return ApiResponse::error("The selected server does not exist.")
                .with_status(StatusCode::BAD_REQUEST)
                .ok();
        }

        let ip = IpNetwork::new(ip, 32)
            .map_err(|err| anyhow::anyhow!("invalid IP address: {err}"))?;

        if crate::models::pool_ip_taken_on_node(&state.database, data.server_uuid, ip, None)
            .await?
        {
            return ApiResponse::error(
                "Another server on this node already has a dedicated pool for that IP.",
            )
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        let exists: Option<i64> = sqlx::query_scalar(
            r#"
            SELECT id FROM dev_andyishereboi_dedicatedallocationpool_pools
            WHERE server_uuid = $1 AND ip = $2
            "#,
        )
        .bind(data.server_uuid)
        .bind(ip)
        .fetch_optional(state.database.read())
        .await?;

        if exists.is_some() {
            return ApiResponse::error(
                "This server already has a dedicated pool configured for that IP.",
            )
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
        }

        let id = crate::models::insert_pool(
            &state.database,
            data.server_uuid,
            ip,
            data.ip_alias.as_deref().filter(|v| !v.trim().is_empty()),
            &ranges,
            allocation_limit,
            data.enabled.unwrap_or(true),
        )
        .await?;

        crate::models::sync_server_budget(&state.database, data.server_uuid).await?;

        ApiResponse::new_serialized(Response { id }).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(post::route))
        .with_state(state.clone())
}
