use shared::State;
use utoipa_axum::router::OpenApiRouter;

mod _pool_;
mod create;
mod list;
mod servers;

pub fn router(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .nest("/servers", servers::router(state))
        .merge(list::router(state))
        .merge(create::router(state))
        .nest("/{pool}", _pool_::router(state))
        .with_state(state.clone())
}
