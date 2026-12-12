//! Property test for the single-writer scan (Requirements 9.7, 9.15).

mod support;

use proptest::prelude::*;
use support::single_writer::{ACTIVITY_LOG_TABLE, PERMISSION_TABLES, WriterViolation, find_writer_violations};

/// Write forms that apply to any table; `{t}` is replaced by the table name.
const TABLE_WRITES: [&str; 9] = [
    "db::table(\"{t}\").insert(values! { a: 1 }).await?;",
    "db::table(\"{t}\")\n    .filter(col(\"id\").eq(1))\n    .delete()\n    .await?;",
    "db::query!(\"INSERT INTO {t} (a) VALUES (1)\");",
    "\"UPDATE {t} SET a = 1\";",
    "\"DELETE FROM {t} WHERE id = 1\";",
    "\"TRUNCATE TABLE {t}\";",
    "\"INSERT OR REPLACE INTO \\\n    {t} (id) VALUES (1)\";",
    "db::table(\"{t}\").filter(col(\"id\").eq(1)).update(values! { a: 2 }).await?;",
    "\"insert into {t} (a) values (1)\";",
];

/// Model-level permission writes (permission tables only).
const MODEL_WRITES: [&str; 3] = [
    "Role::create(input).await?;",
    "Permission::create(input).await?;",
    "Role::query().filter(col(\"id\").eq(1)).update(values! { a: 1 }).await?;",
];

/// Statements that touch no watched table or only read from one; `{t}` is any watched table.
const READS: [&str; 9] = [
    "db::table(\"{t}\").filter(col(\"id\").eq(1)).get().await?;",
    "db::query!(\"SELECT COUNT(*) FROM {t} WHERE model_id = 1\");",
    "ActivityLogService::insert_row(row).await?;",
    "let total = rows.len();",
    "\"INSERT INTO users (name) VALUES ('x')\";",
    "FolderRole::create(x);",
    "db::table(\"files\").insert(values! { a: 1 }).await?;",
    "db::table(\"{t}\").count().await?;",
    "Role::query().filter(col(\"id\").eq(1)).get().await?;",
];

const COMMENTS: [&str; 3] = [
    "// db::table(\"{t}\").insert(v);",
    "/// DELETE FROM {t} WHERE id = 1;",
    "//! UPDATE {t} SET a = 1;",
];

#[derive(Debug, Clone)]
enum Fragment {
    PermissionWrite(String),
    ActivityWrite(String),
    Neutral(String),
}

impl Fragment {
    fn text(&self) -> &str {
        match self {
            Fragment::PermissionWrite(s) | Fragment::ActivityWrite(s) | Fragment::Neutral(s) => s,
        }
    }
}

fn watched_table() -> impl Strategy<Value = &'static str> {
    let mut all: Vec<&'static str> = PERMISSION_TABLES.to_vec();
    all.push(ACTIVITY_LOG_TABLE);
    prop::sample::select(all)
}

fn fragment() -> impl Strategy<Value = Fragment> {
    let permission_write = prop_oneof![
        (
            prop::sample::select(PERMISSION_TABLES.to_vec()),
            prop::sample::select(TABLE_WRITES.to_vec())
        )
            .prop_map(|(t, w)| Fragment::PermissionWrite(w.replace("{t}", t))),
        prop::sample::select(MODEL_WRITES.to_vec()).prop_map(|w| Fragment::PermissionWrite(w.to_string())),
    ];
    let activity_write = prop::sample::select(TABLE_WRITES.to_vec())
        .prop_map(|w| Fragment::ActivityWrite(w.replace("{t}", ACTIVITY_LOG_TABLE)));
    let read = (watched_table(), prop::sample::select(READS.to_vec()))
        .prop_map(|(t, r)| Fragment::Neutral(r.replace("{t}", t)));
    let comment = (watched_table(), prop::sample::select(COMMENTS.to_vec()))
        .prop_map(|(t, c)| Fragment::Neutral(c.replace("{t}", t)));
    prop_oneof![permission_write, activity_write, read, comment]
}

fn source_of<'a>(fragments: impl IntoIterator<Item = &'a Fragment>) -> String {
    fragments.into_iter().map(Fragment::text).collect::<Vec<_>>().join("\n")
}

fn count(source: &str, kind: WriterViolation) -> usize {
    find_writer_violations(source)
        .into_iter()
        .filter(|v| *v == kind)
        .count()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // Feature: spatie-rust-libs-integration, Property 26: Permission-table writes and activity-log writes are detected independently
    // **Validates: Requirements 9.7, 9.15**
    #[test]
    fn permission_and_activity_writes_are_detected_independently(
        fragments in prop::collection::vec(fragment(), 0..12),
    ) {
        let expected_permission = fragments.iter().filter(|f| matches!(f, Fragment::PermissionWrite(_))).count();
        let expected_activity = fragments.iter().filter(|f| matches!(f, Fragment::ActivityWrite(_))).count();

        let source = source_of(&fragments);
        let permission = count(&source, WriterViolation::PermissionTableWrite);
        let activity = count(&source, WriterViolation::ActivityLogWrite);

        // Reported iff present (and once per write).
        prop_assert_eq!(permission, expected_permission, "source:\n{}", source);
        prop_assert_eq!(activity, expected_activity, "source:\n{}", source);

        // Dropping one kind of write leaves the other kind's result unchanged.
        let without_activity = source_of(fragments.iter().filter(|f| !matches!(f, Fragment::ActivityWrite(_))));
        let without_permission = source_of(fragments.iter().filter(|f| !matches!(f, Fragment::PermissionWrite(_))));
        prop_assert_eq!(count(&without_activity, WriterViolation::PermissionTableWrite), permission);
        prop_assert_eq!(count(&without_activity, WriterViolation::ActivityLogWrite), 0);
        prop_assert_eq!(count(&without_permission, WriterViolation::ActivityLogWrite), activity);
        prop_assert_eq!(count(&without_permission, WriterViolation::PermissionTableWrite), 0);
    }
}
