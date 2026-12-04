use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

/// Mot `jti` JWT da bi thu hoi (logout hoac refresh). Xem
/// `services::jwt` (`blacklist_jti` / `is_blacklisted`).
#[model(table = "jwt_blacklist")]
pub struct JwtBlacklist {
    pub id: u64,
    pub jti: String,
    pub user_id: u64,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(JwtBlacklist)]
pub struct JwtBlacklistFactory;

impl JwtBlacklistFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<JwtBlacklist> {
        create!(JwtBlacklist {
            jti: fake.uuid().to_string(),
            user_id: fake.number(1..1000),
            expires_at: fake.future(14.days()),
        })
    }
}
