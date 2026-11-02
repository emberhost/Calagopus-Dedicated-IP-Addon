use shared::{State, extensions::{Extension, ExtensionRouteBuilder}};

pub mod models;
pub mod routes;

pub const PACKAGE_NAME: &str = "dev.andyishereboi.dedicatedallocationpool";

#[derive(Default)]
pub struct ExtensionStruct;

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn initialize_router(
        &mut self,
        state: State,
        builder: ExtensionRouteBuilder,
    ) -> ExtensionRouteBuilder {
        builder
            .add_admin_api_router(|routes| {
                routes.nest(
                    "/extensions/dev.andyishereboi.dedicatedallocationpool",
                    routes::admin::router(&state),
                )
            })
            .add_client_server_api_router(|routes| {
                routes.nest("/dedicated-ips", routes::server::router(&state))
            })
    }
}
