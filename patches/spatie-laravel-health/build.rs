use std::{env, fs, path::Path};

fn guides(path: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(path).expect("read documentation directory") {
        let path = entry.expect("documentation entry").path();
        if path.is_dir() {
            guides(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            files.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=database/migrations");
    println!("cargo:rerun-if-changed=resources");
    println!("cargo:rerun-if-changed=docs");
    println!("cargo:rerun-if-changed=README.md");
    println!("cargo:rerun-if-changed=tests/support/docs.rs");
    let mut files = vec![];
    if Path::new("docs").exists() {
        guides(Path::new("docs"), &mut files);
    }
    files.sort();
    files.push("README.md".into());
    let mut source = String::new();
    for (index, path) in files.iter().enumerate() {
        let markdown = fs::read_to_string(path).expect("read documentation");
        let mut executable = String::new();
        let mut rust = false;
        let mut snippet = String::new();
        for line in markdown.lines() {
            if line == "```rust" {
                rust = true;
                snippet.clear();
                executable.push_str("```rust\n");
                for setup in include_str!("tests/support/docs.rs").lines() {
                    executable.push_str(&format!("# {setup}\n"));
                }
                executable.push_str("# fn main() -> laravel::Result<()> {\n");
                for setup in DOC_SETUP.lines() {
                    executable.push_str(&format!("# {setup}\n"));
                }
                if path == Path::new("docs/basic-usage/testing.md") {
                    for setup in DOC_TESTING.lines() {
                        executable.push_str(&format!("# {setup}\n"));
                    }
                }
            } else {
                if rust && line == "```" {
                    for check in ["YourCustomCheck", "UsedDiskSpaceCheck"] {
                        if snippet.contains(&format!("impl Check for {check}")) {
                            executable.push_str(&format!("# let _ = {check}.run(&context)?;\n"));
                        }
                    }
                    executable.push_str("# Ok(())\n# })))\n# }\n");
                    rust = false;
                }
                if rust {
                    snippet.push_str(line);
                    snippet.push('\n');
                }
                executable.push_str(line);
                executable.push('\n');
            }
        }
        source.push_str(&format!("#[doc = {executable:?}] mod guide_{index} {{}}\n",));
    }
    fs::write(
        Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("guides.rs"),
        source,
    )
    .expect("write doctest modules");
}

const DOC_SETUP: &str = r#"
let runtime = tokio::runtime::Runtime::new()?;
let directory = tempfile::tempdir()?;
let app = laravel::Application::configure().for_testing(directory.path())
    .with_config(|config, _| {
        config.database.default = "sqlite".into();
        config.database.connections.insert("sqlite".into(), laravel::config::database::ConnectionConfig::new("sqlite::memory:"));
    }).create();
runtime.block_on(app.scope(async || tokio::task::block_in_place(|| -> laravel::Result<()> {
let database = std::sync::Arc::new(DocServices);
let redis = std::sync::Arc::new(DocServices);
let supervisor = std::sync::Arc::new(DocServices);
let broadcaster = std::sync::Arc::new(DocServices);
let backups = std::sync::Arc::new(DocServices);
let mailer = std::sync::Arc::new(DocServices);
let some_heavy_service = DocServices;
let cache = std::sync::Arc::new(spatie_health::integration::Cache::new(laravel::cache::manager().default_store()?)?);
let disk = laravel::storage::default_disk()?;
let config = laravel::config();
let context = spatie_health::Context {
    config: &config,
    cache: cache.as_ref(),
    clock: &spatie_health::integration::SystemClock,
};
let request = spatie_health::web::Request::default();
let mut scheduler = laravel::schedule::Schedule::default();
let mut health = spatie_health::Health::new();
let flare_api_token = "example-token";
let flare_project_id = 123;
"#;

const DOC_TESTING: &str = r#"
use spatie_health::Check as _;
health.stores.push(Box::<spatie_health::stores::InMemoryStore>::default());
health.checks([
    spatie_health::checks::DatabaseCheck::new(database.clone()).registered(),
    spatie_health::checks::DatabaseCheck::new(database.clone()).registered().name("Users DB"),
    spatie_health::checks::DatabaseCheck::new(database.clone()).registered().name("Other DB"),
])?;
health.run(&context, spatie_health::RunOptions::default())?;
assert_eq!(spatie_health::web::handle(
    spatie_health::web::Endpoint::Simple,
    &request,
    &spatie_health::web::EndpointOptions::default(),
    &mut health,
    &context,
)?.status, 200);
"#;
