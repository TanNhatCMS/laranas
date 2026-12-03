use laravel::console::{Console, command};

use crate::console::seed_common;

/// Tao user admin mac dinh + folder goc (id=1, ten `Home`) neu chua co.
///
/// Mat khau lay tu env `SEED_ADMIN_PASSWORD` (bat buoc; xem `.env.example`).
/// Username lay tu `SEED_ADMIN_USERNAME` (mac dinh `admin`).
/// Chay: `laravel laranas:seed-admin` (sau `laravel migrate`).
#[command("laranas:seed-admin")]
async fn seed_admin(console: &mut Console) {
    let password = match std::env::var("SEED_ADMIN_PASSWORD") {
        Ok(password) if !password.is_empty() => password,
        _ => {
            console.error("SEED_ADMIN_PASSWORD chua dat (xem .env.example).");
            return;
        }
    };
    let username = std::env::var("SEED_ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());

    if let Err(error) = seed_common::seed_base(console, &username, &password).await {
        console.error(format!("Seed admin that bai: {error}"));
    }
}
