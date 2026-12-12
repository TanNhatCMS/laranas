//! Pure static scanner behind the single-writer gate (`tests/modules_single_writer.rs`).
//!
//! `find_writer_violations` reports direct writes (raw SQL and query builder chains) to
//! the five permission tables and to `activity_log`. Reads are never reported, and
//! writes through `ActivityLogService` or the permission wrapper are not table writes.

/// The five permission tables owned by the permission wrapper.
pub const PERMISSION_TABLES: [&str; 5] = [
    "model_has_roles",
    "model_has_permissions",
    "role_has_permissions",
    "roles",
    "permissions",
];

/// The activity log table owned by `ActivityLogService`.
pub const ACTIVITY_LOG_TABLE: &str = "activity_log";

/// One violation per detected write, tagged by the rule it breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriterViolation {
    PermissionTableWrite,
    ActivityLogWrite,
}

const WRITE_METHODS: [&str; 8] = [
    ".insert(",
    ".update(",
    ".delete(",
    ".upsert(",
    ".truncate(",
    ".increment(",
    ".decrement(",
    ".force_delete(",
];

/// Scans Rust source text and returns every direct write found.
pub fn find_writer_violations(source: &str) -> Vec<WriterViolation> {
    let code = without_comments(source);
    let mut found = Vec::new();
    for table in raw_sql_write_tables(&code) {
        found.push(classify(&table));
    }
    for table in builder_write_tables(&code) {
        found.push(classify(&table));
    }
    found.extend(model_writes(&code));
    found
}

fn classify(table: &str) -> WriterViolation {
    if table == ACTIVITY_LOG_TABLE {
        WriterViolation::ActivityLogWrite
    } else {
        WriterViolation::PermissionTableWrite
    }
}

fn watched(name: &str) -> bool {
    name == ACTIVITY_LOG_TABLE || PERMISSION_TABLES.contains(&name)
}

/// Drops whole-line comments (`//`, `///`, `//!`).
fn without_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns the watched table name a word starts with, if any.
fn table_of(word: &str) -> Option<String> {
    let name: String = word
        .trim_start_matches(['"', '`', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    watched(&name).then_some(name)
}

/// Raw SQL writes: `INSERT [OR x] INTO t`, `REPLACE INTO t`, `DELETE FROM t`,
/// `UPDATE t`, `TRUNCATE [TABLE] t`.
fn raw_sql_write_tables(source: &str) -> Vec<String> {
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
        let table = |n: usize| words.get(i + n).and_then(|w| table_of(w));
        let hit = match *word {
            "insert" if words.get(i + 1) == Some(&"into") => table(2),
            "insert" if words.get(i + 1) == Some(&"or") && words.get(i + 3) == Some(&"into") => table(4),
            "replace" if words.get(i + 1) == Some(&"into") && (i == 0 || words[i - 1] != "or") => table(2),
            "delete" if words.get(i + 1) == Some(&"from") => table(2),
            "update" => table(1),
            "truncate" if words.get(i + 1) == Some(&"table") => table(2),
            "truncate" => table(1),
            _ => None,
        };
        found.extend(hit);
    }
    found
}

/// `db::table("t")` chains whose statement (up to the next `;`) calls a write method.
fn builder_write_tables(source: &str) -> Vec<String> {
    let flat: String = source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let mut found = Vec::new();
    for table in PERMISSION_TABLES.iter().copied().chain([ACTIVITY_LOG_TABLE]) {
        let needle = format!("table(\"{table}\")");
        for (at, _) in flat.match_indices(&needle) {
            let statement = flat[at..].split(';').next().unwrap_or("");
            if WRITE_METHODS.iter().any(|m| statement.contains(m)) {
                found.push(table.to_string());
            }
        }
    }
    found
}

/// `Role::create`, `Permission::create` and `Role::query()` / `Permission::query()` write chains.
fn model_writes(source: &str) -> Vec<WriterViolation> {
    let flat: String = source
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let boundary = |at: usize| {
        flat[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    };
    let mut found = Vec::new();
    for needle in ["role::create", "permission::create"] {
        for (at, _) in flat.match_indices(needle) {
            if boundary(at) {
                found.push(WriterViolation::PermissionTableWrite);
            }
        }
    }
    for needle in ["role::query()", "permission::query()"] {
        for (at, _) in flat.match_indices(needle) {
            let statement = flat[at..].split(';').next().unwrap_or("");
            if boundary(at) && WRITE_METHODS.iter().any(|m| statement.contains(m)) {
                found.push(WriterViolation::PermissionTableWrite);
            }
        }
    }
    found
}
