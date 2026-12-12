//! Property 2: a valid local disk is always created, an invalid `mount_path` is
//! always rejected without creating a row (Req 1.4, 1.6, 7.7, 7.8).
//!
//! `validate_mount_path` reads `DISKS_MAX_LOCAL_MOUNT_ROOT` from the process
//! env, so this binary holds a single test that sets it once before anything
//! else runs.

use std::path::{Path, PathBuf};

use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig, MAX_LOCAL_MOUNT_ROOT_ENV,
};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Valid,
    Missing,
    File,
    DotDot,
    Outside,
    Symlink,
    Empty,
}

#[derive(Debug, Clone)]
struct Case {
    kind: Kind,
    name: String,
    nested: bool,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        prop_oneof![
            3 => Just(Kind::Valid),
            1 => Just(Kind::Missing),
            1 => Just(Kind::File),
            1 => Just(Kind::DotDot),
            1 => Just(Kind::Outside),
            1 => Just(Kind::Symlink),
            1 => Just(Kind::Empty),
        ],
        "[a-z]{1,8}",
        any::<bool>(),
    )
        .prop_map(|(kind, name, nested)| Case { kind, name, nested })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p02");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p02-test-secret-0123456789abcdef"),
        ])
        .create()
}

fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, link);
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
}

async fn count_disks() -> i64 {
    db::query!("SELECT COUNT(*) FROM storage_disks")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

async fn count_files() -> i64 {
    db::query!("SELECT COUNT(*) FROM files")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

fn input(name: String, path: &Path) -> CreateDiskInput {
    CreateDiskInput {
        name,
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: path.to_string_lossy().into_owned(),
        }),
    }
}

async fn check(case: &Case, index: usize, root: &Path, outside: &Path) {
    let work = root.join(format!("{}-{index}", case.name));
    std::fs::create_dir_all(&work).unwrap();
    let disk_name = format!("disk-{index}-{}", uuid::Uuid::new_v4());

    let (path, expect_ok): (PathBuf, bool) = match case.kind {
        Kind::Valid => {
            let dir = if case.nested {
                work.join("sub").join("deep")
            } else {
                work.clone()
            };
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("existing.txt"), b"x").unwrap();
            (dir, true)
        }
        Kind::Missing => (work.join("missing"), false),
        Kind::File => {
            let file = work.join("f.txt");
            std::fs::write(&file, b"x").unwrap();
            (file, false)
        }
        Kind::DotDot => {
            std::fs::create_dir_all(work.join("a")).unwrap();
            (work.join("a").join("..").join("a"), false)
        }
        Kind::Outside => {
            let dir = outside.join(format!("{}-{index}", case.name));
            std::fs::create_dir_all(&dir).unwrap();
            (dir, false)
        }
        Kind::Symlink => {
            let link = work.join("link");
            if let Err(err) = symlink_dir(outside, &link) {
                eprintln!("SKIP symlink case: {err}");
                return;
            }
            (link, false)
        }
        Kind::Empty => (PathBuf::new(), false),
    };

    let disks_before = count_disks().await;
    let files_before = count_files().await;
    let result = DiskRegistry::create(input(disk_name.clone(), &path)).await;
    let disks_after = count_disks().await;

    if expect_ok {
        let disk = result.unwrap_or_else(|e| panic!("{case:?} {path:?}: {e:?}"));
        assert_eq!(disk.driver, "local", "{case:?}");
        assert_eq!(disks_after, disks_before + 1, "{case:?}");
        assert_eq!(count_files().await, files_before, "no scan of existing files: {case:?}");
        assert!(path.join("existing.txt").exists(), "{case:?}");
    } else {
        let err = result.expect_err(&format!("{case:?} {path:?} must be rejected"));
        assert!(matches!(err, DiskError::InvalidMountPath(_)), "{case:?}: {err:?}");
        assert_eq!(disks_after, disks_before, "no row created: {case:?}");
    }
}

#[test]
fn local_disk_creation_accepts_valid_and_rejects_invalid_mount_paths() {
    let base = std::env::temp_dir()
        .join("laranas-disk-p02")
        .join(uuid::Uuid::new_v4().to_string());
    let root = base.join("root");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    // SAFETY: this binary has a single test and nothing else reads the env concurrently.
    unsafe { std::env::set_var(MAX_LOCAL_MOUNT_ROOT_ENV, &root) };

    let mut runner = TestRunner::new(Config::default());
    let strategy = case_strategy();
    let cases: Vec<Case> = (0..24)
        .map(|_| strategy.new_tree(&mut runner).unwrap().current())
        .collect();

    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (index, case) in cases.iter().enumerate() {
                check(case, index, &root, &outside).await;
            }
        }));
}
