use laravel::http::middleware::PreventRequestForgery;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;

/// Mien CSRF co dieu kien cho Bearer token (ke-hoach-jwt §2.5).
///
/// Bearer token khong phai credential ambient (trinh duyet khong tu gan
/// `Authorization` cross-origin) nen CSRF khong ap dung cho request co
/// Bearer — nhung `PreventRequestForgery::except([...])` cua framework chi
/// mien theo URI pattern, khong mien theo header. Wrapper nay: co
/// `Authorization: Bearer` -> cho qua thang `next`; khong co -> goi
/// `PreventRequestForgery::handle` nhu cu.
///
/// Rieng `POST /api/v1/auth/login` + `POST /api/v1/auth/refresh` mien han bang
/// `.without_middleware::<BearerSkipsForgery>()` tren dinh nghia route
/// (client chua co token luc bootstrap) — phai nham dung type wrapper
/// nay: `.without_middleware` loai theo `TypeId`, mien tru theo
/// `PreventRequestForgery` (type goc da bi `remove` o `app.rs`) la
/// mien tru chet, wrapper van chay va tra 403 Token_Mismatch_Response
/// (403 kem header `X-CSRF-Error: token-mismatch`) cho login tran
/// (vong test JWT, `.bangiao/ket-qua-test-jwt.md` §1). KHONG mien ca
/// `/api/v1/*`: FE session van goi `/api/v1/*` bang cookie — mien het se mo
/// CSRF cho moi thao tac session (xoa folder/file...).
#[derive(Debug, Clone, Default)]
pub struct BearerSkipsForgery {
    forgery: PreventRequestForgery,
}

impl BearerSkipsForgery {
    #[must_use]
    pub fn new() -> Self {
        Self {
            forgery: PreventRequestForgery::new(),
        }
    }
}

impl Middleware for BearerSkipsForgery {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if request.bearer_token().is_some() {
            return Ok(next.run(request).await);
        }
        self.forgery.handle(request, next).await
    }
}
