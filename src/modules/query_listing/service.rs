use laravel::pagination::Paginator;
use laravel::prelude::*;
use spatie_query_builder::{Error, QueryBuilder, QueryBuilderRequest};

use crate::http::respond;

pub const DEFAULT_PER_PAGE: u64 = 25;
pub const MAX_PER_PAGE: u64 = 100;

/// Malformed query strings surface as the library's own error and map to 400.
pub type ListingError = Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageParams {
    pub per_page: u64,
    pub page: u64,
}

/// Clamps `per_page` to 1..=100 (default 25) and `page` to at least 1; never fails.
pub fn page_params(request: &Request) -> PageParams {
    let query = request.uri().query().unwrap_or_default();
    clamp_from_query(query)
}

pub fn clamp_from_query(query: &str) -> PageParams {
    let parsed = QueryBuilderRequest::from_query(query).ok();
    let read = |key: &str| -> Option<i128> {
        let value = parsed.as_ref()?.data().get(key)?;
        value.as_str()?.trim().parse::<i128>().ok()
    };
    let per_page = match read("per_page") {
        Some(n) => n.clamp(1, MAX_PER_PAGE as i128) as u64,
        None => DEFAULT_PER_PAGE,
    };
    let page = read("page").map_or(1, |n| n.clamp(1, u64::MAX as i128) as u64);
    PageParams { per_page, page }
}

pub fn listing_request(request: &Request) -> Result<QueryBuilderRequest, ListingError> {
    QueryBuilderRequest::from_request(request)
}

/// Client faults become 400; `Framework` and `Json` are server faults and propagate (500).
pub fn into_response(error: Error) -> Result<Response, laravel::Error> {
    match error {
        Error::Framework(error) => Err(error),
        Error::Json(error) => Err(laravel::Error::new(500, error)),
        other => Ok(respond::bad_request(invalid_query_message(&other))),
    }
}

/// Names the category only; the allowlist is never echoed.
fn invalid_query_message(error: &Error) -> &'static str {
    match error {
        Error::NotAllowed { kind, .. } => match *kind {
            "filters" | "filter" => "Tham số lọc (filter) không hợp lệ.",
            "sorts" | "sort" => "Tham số sắp xếp (sort) không hợp lệ.",
            "includes" | "include" => "Tham số include không hợp lệ.",
            "fields" | "field" => "Tham số fields không hợp lệ.",
            _ => "Tham số truy vấn không hợp lệ.",
        },
        Error::InvalidPagination => "Tham số phân trang (paging) không hợp lệ.",
        Error::InvalidFilterOperand(_)
        | Error::ExpectedScalar
        | Error::ExpectedText
        | Error::InvalidDynamicOperator
        | Error::OrderedNullComparison => "Giá trị lọc (filter) không hợp lệ.",
        _ => "Tham số truy vấn không hợp lệ.",
    }
}

pub async fn run<M: laravel::model::Model + 'static>(
    qb: QueryBuilder<M>,
    params: PageParams,
) -> Result<Paginator<M>, Error> {
    qb.paginate(params.per_page, params.page).await
}
