use laravel::event::{Event, listener};
use spatie_missing_page_redirector::events::RouteWasHit;

#[listener]
pub async fn log_redirect(event: Event<RouteWasHit>) {
    tracing::info!(
        missing_url = %event.missing_url,
        route = %event.route,
        "legacy URL redirected"
    );
}
