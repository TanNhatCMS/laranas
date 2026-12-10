//! Single-writer gate for the spatie feature (Requirements 9.7, 9.15, 10.11).
//!
//! Scans `src/modules/**` and the files edited by this feature. Nothing there may write
//! directly to the five permission tables or to `activity_log`; writes go through the
//! permission wrapper and `ActivityLogService`. Reads are not violations.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::single_writer::{WriterViolation, find_writer_violations};

/// Files edited by this feature, relative to the crate root.
const FEATURE_FILES: [&str; 10] = [
    "src/http/handlers/auth.rs",
    "src/services/thumbnails.rs",
    "src/app.rs",
    "src/routes/api.rs",
    "src/routes/web.rs",
    "src/routes/areas.rs",
    "src/console/mod.rs",
    "src/http/serialize.rs",
    "src/services/messages.rs",
    "src/testing.rs",
];

/// Fixtures listed in `AGENTS.md` that seed old data (the only exceptions).
const ALLOWED: [&str; 2] = [
    "tests/migration_preservation_prop.rs",
    "tests/permissions_old_schema.rs",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn scanned_files() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    rust_files(&root.join("src/modules"), &mut paths);
    paths.extend(FEATURE_FILES.iter().map(|f| root.join(f)));
    paths.sort();
    paths.dedup();
    let files: Vec<(String, String)> = paths
        .iter()
        .map(|path| {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            let source = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {relative}: {e}"));
            (relative, source)
        })
        .filter(|(relative, _)| !ALLOWED.contains(&relative.as_str()))
        .collect();
    assert!(
        files.len() >= FEATURE_FILES.len(),
        "scan found only {} files",
        files.len()
    );
    files
}

fn violations_of(rule: WriterViolation) -> Vec<String> {
    scanned_files()
        .iter()
        .flat_map(|(relative, source)| {
            find_writer_violations(source)
                .into_iter()
                .filter(move |v| *v == rule)
                .map(move |_| relative.clone())
        })
        .collect()
}

#[test]
fn scanner_flags_writes_and_ignores_reads() {
    let permission_writes = [
        "db::table(\"roles\").insert(values! { name: n }).await?;",
        "db::table(\"model_has_roles\")\n    .filter(col(\"role_id\").eq(1))\n    .delete()\n    .await?;",
        "db::query!(\"INSERT INTO model_has_permissions (a) VALUES (1)\")",
        "\"UPDATE permissions SET name = 'x'\"",
        "\"INSERT OR REPLACE INTO \\\n    roles (id) VALUES (1)\"",
        "\"TRUNCATE TABLE role_has_permissions\"",
        "Role::create(input).await?;",
    ];
    for snippet in permission_writes {
        assert_eq!(
            find_writer_violations(snippet),
            vec![WriterViolation::PermissionTableWrite],
            "{snippet}"
        );
    }
    let activity_writes = [
        "db::query!(\"INSERT INTO activity_log (description) VALUES ('x')\")",
        "\"UPDATE activity_log SET description = 'y'\"",
        "\"DELETE FROM activity_log WHERE id = 1\"",
        "db::table(\"activity_log\").insert(row).await?;",
    ];
    for snippet in activity_writes {
        assert_eq!(
            find_writer_violations(snippet),
            vec![WriterViolation::ActivityLogWrite],
            "{snippet}"
        );
    }
    let clean = [
        "db::table(\"model_has_roles\").filter(col(\"model_id\").eq(1)).get().await?;",
        "db::query!(\"SELECT COUNT(*) FROM model_has_roles WHERE model_id = {id}\")",
        "db::query!(\"SELECT * FROM activity_log WHERE id = 1\")",
        "db::table(\"activity_log\").filter(col(\"id\").eq(1)).get().await?;",
        "ActivityLogService::insert_row(row).await?;",
        "// db::table(\"activity_log\").insert(v)\n/// DELETE FROM roles",
        "\"INSERT INTO users (name) VALUES ('x')\"",
        "FolderRole::create(x)",
    ];
    for snippet in clean {
        assert!(find_writer_violations(snippet).is_empty(), "wrongly flagged: {snippet}");
    }
}

#[test]
fn no_direct_writes_to_permission_tables() {
    let found = violations_of(WriterViolation::PermissionTableWrite);
    assert!(
        found.is_empty(),
        "direct writes to permission tables outside the wrapper:\n{}",
        found.join("\n")
    );
}

#[test]
fn no_raw_writes_to_activity_log() {
    let found = violations_of(WriterViolation::ActivityLogWrite);
    assert!(
        found.is_empty(),
        "raw writes to activity_log outside ActivityLogService:\n{}",
        found.join("\n")
    );
}
