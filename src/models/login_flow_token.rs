use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// Một luồng đăng nhập Login Flow v2 của client Nextcloud
/// (docs/spec-nextcloud-compat.md §3.2). Hai token chỉ lưu SHA-256 hex. `status`:
/// `pending` | `granted` | `declined` | `consumed`.
#[model(table = "login_flow_tokens")]
pub struct LoginFlowToken {
    pub id: u64,
    pub poll_token_hash: String,
    pub login_token_hash: String,
    pub client_name: String,
    pub client_ip: Option<String>,
    pub status: String,
    pub user_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(LoginFlowToken)]
pub struct LoginFlowTokenFactory;

impl LoginFlowTokenFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<LoginFlowToken> {
        create!(LoginFlowToken {
            poll_token_hash: format!("{}{}", fake.uuid().simple(), fake.uuid().simple()),
            login_token_hash: format!("{}{}", fake.uuid().simple(), fake.uuid().simple()),
            client_name: "Nextcloud-android/test".to_string(),
            client_ip: None::<String>,
            status: "pending".to_string(),
            user_id: None::<u64>,
        })
    }
}
