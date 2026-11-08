use shared::{
    State,
    extensions::{Extension, ExtensionRouteBuilder},
    models::{
        DeletableModel, ListenerPriority, UpdatableModel,
        server::Server,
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
    async fn initialize(&mut self, state: State) {
        let database = state.database.clone();
        tokio::spawn(async move {
            if let Err(err) = crate::models::sync_all_budgets(&database).await {
                tracing::warn!(%err, "failed to sync dedicated allocation budgets");
            }
        });

        // Deleting a dedicated allocation from the panel's table must remove the
        // node allocation too, otherwise the port stays free on the node and can
        // be handed to another server.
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

        // Deleting a server takes its pools (FK cascade) and its allocations, but
        // the node allocations on those pool IPs would survive as free ports. Purge
        // every port covered by the server's pools.
        Server::register_delete_handler(
            ListenerPriority::Lowest,
            |server, _options, _state, transaction| {
                Box::pin(async move {
                    sqlx::query(
                        r#"
                        DELETE FROM node_allocations na
                        USING dev_andyishereboi_dedicatedallocationpool_pools p
                        WHERE
                            p.server_uuid = $1
                            AND na.ip = p.ip
                            AND EXISTS (
                                SELECT 1
                                FROM jsonb_array_elements(p.port_ranges) AS r
                                WHERE na.port BETWEEN (r ->> 'start')::int AND (r ->> 'end')::int
                            )
                        "#,
                    )
                    .bind(server.uuid)
                    .execute(&mut **transaction)
                    .await?;

                    Ok(())
                })
            },
        );

        // If an administrator (or the API) changes the server's allocation limit,
        // treat the value they typed as the *regular* quota and add the pool
        // budget back on top, so the panel keeps showing regular + dedicated.
        Server::register_update_handler(
            ListenerPriority::Normal,
            |server, _options, _query_builder, _state, transaction| {
                Box::pin(async move {
                    let database_value: Option<i32> = sqlx::query_scalar(
                        "SELECT allocation_limit FROM servers WHERE uuid = $1",
                    )
                    .bind(server.uuid)
                    .fetch_optional(&mut **transaction)
                    .await?;

                    let Some(database_value) = database_value else {
                        return Ok(());
                    };

                    let requested = server.allocation_limit;
                    if requested == database_value {
                        return Ok(());
                    }

                    let reserved: i64 = sqlx::query_scalar(
                        r#"
                        SELECT COALESCE(SUM(allocation_limit), 0)
                        FROM dev_andyishereboi_dedicatedallocationpool_pools
                        WHERE server_uuid = $1 AND enabled = TRUE AND allocation_limit > 0
                        "#,
                    )
                    .bind(server.uuid)
                    .fetch_one(&mut **transaction)
                    .await?;

                    let reserved = i32::try_from(reserved).unwrap_or(i32::MAX);
                    let base = requested.max(0);

                    server.allocation_limit = base.saturating_add(reserved);

                    sqlx::query(
                        r#"
                        INSERT INTO dev_andyishereboi_dedicatedallocationpool_budgets
                            (server_uuid, base_limit, reserved_limit, updated)
                        VALUES ($1, $2, $3, NOW())
                        ON CONFLICT (server_uuid)
                        DO UPDATE SET base_limit = $2, reserved_limit = $3, updated = NOW()
                        "#,
                    )
                    .bind(server.uuid)
                    .bind(base)
                    .bind(reserved)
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
