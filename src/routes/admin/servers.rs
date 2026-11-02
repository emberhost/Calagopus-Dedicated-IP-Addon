use shared::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod get {
    use axum::extract::Query;
    use serde::{Deserialize, Serialize};
    use shared::{
        GetState,
        models::user::GetPermissionManager,
        response::{ApiResponse, ApiResponseResult},
    };
    use utoipa::ToSchema;

    #[derive(Deserialize, ToSchema)]
    pub struct Params {
        #[serde(default)]
        search: compact_str::CompactString,
        #[serde(default = "default_page")]
        page: i64,
        #[serde(default = "default_per_page")]
        per_page: i64,
    }

    fn default_page() -> i64 {
        1
    }

    fn default_per_page() -> i64 {
        25
    }

    #[derive(ToSchema, Serialize)]
    struct Response {
        #[schema(inline)]
        servers: Vec<crate::models::ServerOption>,
    }

    #[utoipa::path(get, path = "/", responses(
        (status = OK, body = inline(Response)),
        (status = UNAUTHORIZED, body = shared::ApiError),
    ), params(
        ("search" = Option<String>, Query, description = "Search by name, owner, node or ID"),
    ))]
    pub async fn route(
        state: GetState,
        permissions: GetPermissionManager,
        Query(params): Query<Params>,
    ) -> ApiResponseResult {
        permissions.has_admin_permission("servers.read")?;

        let servers = crate::models::search_servers(
            &state.database,
            &params.search,
            params.page.max(1),
            params.per_page.clamp(1, 100),
        )
        .await?;

        ApiResponse::new_serialized(Response { servers }).ok()
    }
}

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get::route))
        .with_state(state.clone())
}
