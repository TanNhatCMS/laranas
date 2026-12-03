use laravel::console::{Console, command};

use crate::console::seed_common;

/// Seed database: mac dinh chi seed base (role `admin` + user admin +
/// folder goc id=1, giong `laranas:seed-admin`, production-safe).
///
/// Voi `--demo`: them 10 folder con (id 2..11) + user1/2/3 — chi dung
/// cho dev. Mat khau demo lay tu env `SEED_DEMO_PASSWORD` (bat buoc khi
/// co `--demo`, khong co mat dinh); mat khau admin tu
/// `SEED_ADMIN_PASSWORD` (bat buoc). Ca hai deu duoc validate TRUOC khi
/// ghi DB. Chay: `laravel laranas:db-seed [--demo]` (sau `laravel migrate`).
#[command("laranas:db-seed")]
async fn db_seed(
    console: &mut Console,
    /// Seed them du lieu demo (10 folder con + user1/2/3). Chi dung cho dev.
    #[arg(long)]
    demo: bool,
) {
    let password = match std::env::var("SEED_ADMIN_PASSWORD") {
        Ok(password) if !password.is_empty() => password,
        _ => {
            console.error("SEED_ADMIN_PASSWORD chua dat (xem .env.example).");
            return;
        }
    };
    // Validate ca 2 mat khau upfront: thieu mat khau demo thi dung truoc
    // khi ghi DB (khong de lai DB nua base nua demo).
    let demo_password = if demo {
        match std::env::var("SEED_DEMO_PASSWORD") {
            Ok(password) if !password.is_empty() => password,
            _ => {
                console.error("SEED_DEMO_PASSWORD chua dat (xem .env.example).");
                return;
            }
        }
    } else {
        String::new()
    };
    let username = std::env::var("SEED_ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());

    match seed_common::seed_base(console, &username, &password).await {
        Ok((admin, root)) => {
            if demo && let Err(error) = seed_common::seed_demo(console, &demo_password, &admin, &root).await {
                console.error(format!("Seed demo that bai: {error}"));
                return;
            }
            if let Err(error) = seed_common::print_summary(console).await {
                console.error(format!("Seed that bai: {error}"));
            }
        }
        Err(error) => {
            console.error(format!("Seed that bai: {error}"));
        }
    }
}
