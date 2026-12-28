use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

/// Một app password của client Nextcloud (docs/spec-nextcloud-compat.md §3.1).
/// `token_hash` là SHA-256 hex của app password — không lưu giá trị thô.
/// `revoked_at` NULL = còn hiệu lực.
#[model(table = "app_tokens")]
pub struct AppToken {
    pub id: u64,
    pub user_id: u64,
    pub token_hash: String,
    pub login_name: String,
    pub name: String,
    pub last_used_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl AppToken {
    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }
}

#[factory(AppToken)]
pub struct AppTokenFactory;

impl AppTokenFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<AppToken> {
        create!(AppToken {
            token_hash: format!("{}{}", fake.uuid().simple(), fake.uuid().simple()),
            login_name: format!("user{}", fake.unique().number(1..1_000_000)),
            name: "Nextcloud-android/test".to_string(),
            last_used_at: None::<Timestamp>,
            revoked_at: None::<Timestamp>,
            user: User::factory(),
        })
    }

    /// Stores the SHA-256 of `password`, so a test can send it as Basic auth.
    pub fn with_password(self, password: &str) -> Self {
        let hash = crate::services::nextcloud::sha256_hex(password);
        self.state(move |token, _| token.token_hash(hash.as_str()))
    }
}
