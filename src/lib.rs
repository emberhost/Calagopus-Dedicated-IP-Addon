use shared::{
    State,
    extensions::{Extension, ExtensionRouteBuilder},
    models::{
        DeletableModel, ListenerPriority,
        server_allocation::ServerAllocation,
    },
};

pub mod models;
pub mod routes;

pub const PACKAGE_NAME: &str = "dev.andyishereboi.dedicatedallocationpool";

#[derive(Default)]
pub struct ExtensionStruct;

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn initialize(&mut self, _state: State) {
        // Panel-side deletion of a server allocation only removes the
        // `server_allocations` link; the node allocation stays behind and can be
        // handed to another server. For ports that belong to a dedicated pool we
        // remove the node allocation as well, so the port is gone from the node.
        ServerAllocation::register_delete_handler(
            ListenerPriority::Normal,
            |allocation, _options, _state, transaction| {
                Box::pin(async move {
                    let server_uuid: Option<uuid::Uuid> = sqlx::query_scalar(
                        "SELECT server_uuid FROM server_allocations WHERE allocation_uuid = $1",
                    )
                    .bind(allocation.uuid)
                    .fetch_optional(&mut **transaction)
                    .await?;

                    let Some(server_uuid) = server_uuid else {
                        return Ok(());
                    };

                    // Never touch the server's primary allocation.
                    let primary: Option<uuid::Uuid> =
                        sqlx::query_scalar("SELECT allocation_uuid FROM servers WHERE uuid = $1")
                            .bind(server_uuid)
                            .fetch_optional(&mut **transaction)
                            .await?;

                    if primary == Some(allocation.uuid) {
                        return Ok(());
                    }

                    let ranges: Option<serde_json::Value> = sqlx::query_scalar(
                        "SELECT port_ranges FROM dev_andyishereboi_dedicatedallocationpool_pools
                         WHERE server_uuid = $1 AND ip = $2",
                    )
                    .bind(server_uuid)
                    .bind(allocation.allocation.ip)
                    .fetch_optional(&mut **transaction)
                    .await?;

                    let Some(ranges) = ranges else {
                        return Ok(());
                    };

                    let ranges: Vec<crate::models::PortRange> =
                        serde_json::from_value(ranges).unwrap_or_default();

                    let port = allocation.allocation.port;
                    if !ranges.iter().any(|range| range.contains(port)) {
                        return Ok(());
                    }

                    sqlx::query("DELETE FROM node_allocations WHERE uuid = $1")
                        .bind(allocation.uuid)
                        .execute(&mut **transaction)
                        .await?;

                    Ok(())
                })
            },
        );
    }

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
