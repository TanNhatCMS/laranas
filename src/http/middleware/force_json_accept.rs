use laravel::http::header;
use laravel::http::{HeaderValue, Middleware, Next};
use laravel::prelude::*;

/// Ep `Accept: application/json` cho route `/api/v1/*` (ke-hoach-body-accept §3).
///
/// API dang ky trong nhom `web` nen `Request::expects_json()` chi dung khi
/// client gui `Accept` JSON; thieu no, `redirect_guest` cua framework bien
/// 401 thanh redirect 302 ve `/login`. Middleware nay chay TRUOC
/// `Authenticate::via` (gan o nhom prefix `/api/v1` ngoai, xem
/// `src/routes/web.rs`) nen loi guard duoc render thanh 401 JSON nhu
/// request co `Accept`.
///
/// Chi set khi `wants_json()` sai — tuc `Accept` thieu, la `*/*`/`*`, hoac
/// type uu tien nhat khong phai JSON (mirror dung dieu kien framework doc
/// o `wants_json()`). Client da gui `Accept` JSON (`application/json`,
/// `application/vnd.api+json`, ...) duoc giu nguyen.
///
/// KHONG hardcode `"/api/v1"` o day: pham vi do vi tri gan o `web.rs` quyet
/// dinh — prefix da doi sang `/api/v1` bang cach doi chuoi o `web.rs` (va test).
#[derive(Debug, Clone, Default)]
pub struct ForceJsonAccept;

impl Middleware for ForceJsonAccept {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        if !request.wants_json() {
            request
                .headers_mut()
                .insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        }
        Ok(next.run(request).await)
    }
}
