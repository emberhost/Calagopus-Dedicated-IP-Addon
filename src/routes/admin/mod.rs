use super::State;
use utoipa_axum::{router::OpenApiRouter, routes};

mod _pool_;
mod create;
mod list;
mod servers;

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(list::route))
        .routes(routes!(create::route))
        .routes(routes!(servers::route))
        .nest("/{pool}", _pool_::router(state))
        .with_state(state.clone())
}
