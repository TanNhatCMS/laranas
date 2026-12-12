use laravel::prelude::*;

use super::handlers;
use super::service::REPORT_PATH;
use crate::http::middleware::BearerSkipsForgery;

/// Unguarded and exempt from CSRF like `login`: browsers send violation reports without a token.
pub fn public(route: &mut Router) {
    route
        .post(REPORT_PATH, handlers::report)
        .without_middleware::<BearerSkipsForgery>();
}
