use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

/// Mot refresh token da duoc cap (vong 2-token — xem
/// `services::jwt` (`store_refresh_token` / `find_refresh_token_by_jti_hash`
/// / `revoke_refresh_token` / `revoke_refresh_family`).
/// `jti_hash` la SHA-256 hex cua `jti` refresh token — khong luu token
/// tho hay `jti` tho. `revoked_at` NULL = con hieu luc.
#[model(table = "refresh_tokens")]
pub struct RefreshToken {
    pub id: u64,
    pub user_id: u64,
    pub jti_hash: String,
    pub sid: String,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(RefreshToken)]
pub struct RefreshTokenFactory;

impl RefreshTokenFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<RefreshToken> {
        create!(RefreshToken {
            user_id: fake.number(1..1000),
            // Gia 64 ky tu hex (khong phai SHA-256 that — chi dung cho factory).
            jti_hash: format!("{}{}", fake.uuid().simple(), fake.uuid().simple()),
            sid: fake.uuid().to_string(),
            expires_at: fake.future(14.days()),
            revoked_at: None::<Timestamp>,
        })
    }
}
