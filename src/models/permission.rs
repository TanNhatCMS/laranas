use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

#[model]
pub struct Permission {
    pub id: i64,
    pub name: String,
    pub guard_name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(Permission)]
pub struct PermissionFactory;

impl PermissionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Permission> {
        create!(Permission {
            name: fake.unique().word(),
            guard_name: "api".to_string(),
        })
    }
}
