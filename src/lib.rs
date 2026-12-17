// Layout cua future `laranas:chunks:backfill` (chuoi async sau qua chunk store)
// vuot gioi han 128 mac dinh khi clippy tinh.
#![recursion_limit = "256"]

mod app;
pub mod config;
/// `pub` de test goi truc tiep `app::console::seed_common::...` duoc.
pub mod console;
pub mod events;
pub mod http;
pub mod jobs;
pub mod listeners;
pub mod models;
pub mod modules;
pub mod notifications;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod services;
pub mod testing;

pub use app::{configure, create};
