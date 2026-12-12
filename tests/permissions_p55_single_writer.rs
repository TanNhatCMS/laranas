//! Feature: laranas-feature-proposals, Property 55: no SQL outside the wrapper layer writes\n//! directly to the five permission tables (Requirements 21.11, 21.26, 21.27).
//!
//! Static gate: scans `src/` and `tests/` for direct writes (query builder
//! chains and raw SQL) on `roles`, `permissions`, `model_has_roles`,
//! `model_has_permissions` and `role_has_permissions`. Reads (for example the
//! raw read in `roles_with_created_at`) are not violations.
//!
//! Allowed files: the library module, this gate, and the fixture files that
//! simulate an old database (Requirement 21.11).
//!
//! Facade check: every function in `mod.rs` calls exactly one `library::` function.

use std::fs;
use std::path::{Path, PathBuf};

const TABLES: [&str; 5] = [
    "model_has_roles",
    "model_has_permissions",
    "role_has_permissions",
    "roles",
    "permissions",
];

/// Paths relative to the crate root, with `/` separators.
const ALLOWED: [&str; 7] = [
    "src/services/permissions/library.rs",
    "tests/permissions_p55_single_writer.rs",
    // Fixture exceptions that seed old data (Requirement 21.11).
    "tests/migration_preservation_prop.rs",
    "tests/permissions_old_schema.rs",
    // Scanner fixtures: raw-SQL and model-write strings appear only as scanner input.
    "tests/modules_single_writer.rs",
    "tests/modules_single_writer_prop.rs",
    "tests/support/single_writer.rs",
];

const WRITE_METHODS: [&str; 8] = [
    ".insert",
    ".update",
    ".delete",
    ".upsert",
    ".truncate",
    ".increment",
    ".decrement",
    ".force_delete",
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

/// Drops whole-line comments (`//`, `///`, `//!`).
fn without_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_table(word: &str) -> bool {
    let name: String = word
        .trim_start_matches(['"', '`', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    TABLES.contains(&name.as_str())
}

/// Raw SQL writes: `INSERT INTO t`, `REPLACE INTO t`, `DELETE FROM t`,
/// `UPDATE t`, `TRUNCATE [TABLE] t`.
fn raw_sql_writes(source: &str) -> Vec<String> {
    let flat: String = source
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '"' | '`' | '(' | ')' | ',' | ';' | '{' | '}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = flat.split_whitespace().collect();
    let mut found = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let table = |n: usize| words.get(i + n).filter(|w| is_table(w));
        let hit = match *word {
            "insert" if words.get(i + 1) == Some(&"into") => table(2),
            "insert" if words.get(i + 1) == Some(&"or") && words.get(i + 3) == Some(&"into") => table(4),
            "replace" if words.get(i + 1) == Some(&"into") => table(2),
            "delete" if words.get(i + 1) == Some(&"from") => table(2),
            "update" => table(1),
            "truncate" if words.get(i + 1) == Some(&"table") => table(2),
            "truncate" => table(1),
            _ => None,
        };
        if let Some(table) = hit {
            found.push(format!("raw SQL `{word} ... {table}`"));
        }
    }
    found
}

/// Query builder and model writes: a `db::table("t")` or `Role::query()` chain
/// whose statement (up to the next `;`) calls a write method, and `create`
/// calls on the models.
fn builder_writes(source: &str, relative: &str) -> Vec<String> {
    let flat: String = source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let mut starts: Vec<(String, usize)> = Vec::new();
    for table in TABLES {
        let needle = format!("table(\"{table}\")");
        starts.extend(
            flat.match_indices(&needle)
                .map(|(at, _)| (format!("db::table(\"{table}\")"), at)),
        );
    }
    for model in ["role", "permission"] {
        let needle = format!("{model}::query()");
        starts.extend(
            flat.match_indices(&needle)
                .map(|(at, _)| (format!("{model}::query()"), at)),
        );
    }
    let mut found = Vec::new();
    for (label, at) in starts {
        let statement = flat[at..].split(';').next().unwrap_or("");
        if let Some(method) = WRITE_METHODS.iter().find(|m| statement.contains(**m)) {
            found.push(format!("{label} chain calls `{method}`"));
        }
    }
    for needle in [
        "role::create",
        "permission::create",
        "role::factory",
        "permission::factory",
        "rolefactory",
        "permissionfactory",
    ] {
        if flat.contains(needle) && !(needle.ends_with("factory") && is_factory_definition(relative)) {
            found.push(format!("model write `{needle}`"));
        }
    }
    found
}

fn writes(source: &str, relative: &str) -> Vec<String> {
    let code = without_comments(source);
    let mut all = raw_sql_writes(&code);
    all.extend(builder_writes(&code, relative));
    all
}

/// The models only declare their factories; declaring is not writing.
fn is_factory_definition(relative: &str) -> bool {
    matches!(
        relative,
        "src/models/role.rs" | "src/models/permission.rs" | "src/models/mod.rs"
    )
}

fn is_allowed(relative: &str) -> bool {
    ALLOWED.contains(&relative)
}

#[test]
fn scanner_flags_writes_and_ignores_reads() {
    let writes_found = [
        "db::table(\"roles\").insert(values! { name: n }).await?;",
        "db::table(\"model_has_roles\")\n    .filter(col(\"role_id\").eq(1))\n    .delete()\n    .await?;",
        "db::query!(\"INSERT INTO model_has_permissions (a) VALUES (1)\")",
        "db::query!(\"DELETE FROM  model_has_roles\")",
        "\"UPDATE permissions SET name = 'x'\"",
        "\"INSERT OR REPLACE INTO \\\n    roles (id) VALUES (1)\"",
        "\"TRUNCATE TABLE role_has_permissions\"",
        "Role::create(input).await?;",
    ];
    for snippet in writes_found {
        assert!(!writes(snippet, "tests/x.rs").is_empty(), "not flagged: {snippet}");
    }
    let reads = [
        "let pivots: Vec<Row> = db::table(\"model_has_roles\").filter(col(\"model_id\").eq(1)).get().await?;",
        "db::table(\"roles\").filter(col(\"id\").eq(1)).first().await?;\n db::table(\"x\").insert(v).await?;",
        "db::query!(\"SELECT COUNT(*) FROM model_has_roles WHERE model_id = {id}\")",
        "db::query!(\"SELECT r.name FROM model_has_roles m JOIN roles r ON r.id = m.role_id\")",
        "// db::table(\"roles\").insert(v)\n/// DELETE FROM roles",
        "\"INSERT INTO users (name) VALUES ('x')\"",
        "\"DELETE FROM users\"",
    ];
    for snippet in reads {
        assert!(
            writes(snippet, "tests/x.rs").is_empty(),
            "wrongly flagged {:?}: {snippet}",
            writes(snippet, "tests/x.rs")
        );
    }
}

#[test]
fn no_direct_writes_to_permission_tables_outside_the_wrapper_layer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("tests"), &mut files);
    files.sort();
    assert!(files.len() > 20, "scan found only {} files", files.len());

    let mut violations = Vec::new();
    for path in &files {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if is_allowed(&relative) {
            continue;
        }
        let source = fs::read_to_string(path).unwrap_or_default();
        for write in writes(&source, &relative) {
            violations.push(format!("{relative}: {write}"));
        }
    }
    assert!(
        violations.is_empty(),
        "direct writes to permission tables outside the wrapper layer:\n{}",
        violations.join("\n")
    );
}

/// Every facade function in `mod.rs` calls exactly one `library::` function.
#[test]
fn facade_functions_call_the_library_once_each() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/services/permissions/mod.rs")).expect("read mod.rs");
    let code = without_comments(&source);
    let mut checked = 0;
    for body in code.split("pub async fn ").skip(1) {
        let name = body.split('(').next().unwrap_or("");
        assert_eq!(body.matches("library::").count(), 1, "`{name}` must call library once");
        checked += 1;
    }
    assert!(checked >= 10, "only {checked} facade functions checked");
}
