use std::collections::{HashMap, HashSet};

use laravel::db::{self, Transaction};
use laravel::time::Timestamp;

const MODEL_TYPE: &str = "App\\Models\\User";
const VIEWER: u8 = 1;
const EDITOR: u8 = 2;
const ADMIN: u8 = 3;

type Held = HashMap<u64, HashMap<u64, (u8, Option<Timestamp>)>>;

// Folder sharing used to be `Folder.{id}.{role}` roles copied onto every subfolder. Each folder is
// compared with what it would now inherit: equal or weaker roles are dropped, stronger ones become a
// grant, and a folder that somebody of its parent could not enter becomes restricted, so nobody gains
// access. The one exception is by design: an admin of a parent always enters.
// The old rows stay in the permission tables, unread, as a way back.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let mut folders: Held = HashMap::new();
    let mut files: Held = HashMap::new();

    let roles = db::query!(
        tx,
        "SELECT m.model_id AS user_id, r.name AS name, m.created_at AS created_at FROM model_has_roles m \
         JOIN roles r ON r.id = m.role_id JOIN users u ON u.id = m.model_id \
         WHERE m.model_type = {MODEL_TYPE} AND r.guard_name = 'api' AND r.name LIKE 'Folder.%'"
    )
    .select()
    .await?;
    for row in &roles {
        let name: String = row.try_get("name")?;
        let Some((id, level)) = parse(&name, "Folder", |role| match role {
            "viewer" => Some(VIEWER),
            "editor" => Some(EDITOR),
            "admin" => Some(ADMIN),
            _ => None,
        }) else {
            continue;
        };
        hold(
            &mut folders,
            id,
            row.try_get("user_id")?,
            level,
            row.try_get("created_at")?,
        );
    }

    // Single permissions given outside the folder roles. All four still make an editor, never an admin:
    // an admin may also share, which these permissions never allowed.
    let single = db::query!(
        tx,
        "SELECT mp.model_id AS user_id, p.name AS name FROM model_has_permissions mp \
         JOIN permissions p ON p.id = mp.permission_id JOIN users u ON u.id = mp.model_id \
         WHERE mp.model_type = {MODEL_TYPE} AND p.guard_name = 'api' \
           AND (p.name LIKE 'Folder.%' OR p.name LIKE 'File.%') \
         UNION \
         SELECT m.model_id, p.name FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
         JOIN role_has_permissions rp ON rp.role_id = r.id JOIN permissions p ON p.id = rp.permission_id \
         JOIN users u ON u.id = m.model_id \
         WHERE m.model_type = {MODEL_TYPE} AND p.guard_name = 'api' AND r.name NOT LIKE 'Folder.%' \
           AND (p.name LIKE 'Folder.%' OR p.name LIKE 'File.%')"
    )
    .select()
    .await?;
    let mut bits: HashMap<(bool, u64, u64), u8> = HashMap::new();
    for row in &single {
        let name: String = row.try_get("name")?;
        let user_id: u64 = row.try_get("user_id")?;
        for (is_file, prefix) in [(false, "Folder"), (true, "File")] {
            if let Some((id, bit)) = parse(&name, prefix, |permission| match permission {
                "read" => Some(1),
                "create" => Some(2),
                "update" => Some(4),
                _ => None,
            }) {
                *bits.entry((is_file, id, user_id)).or_default() |= bit;
            }
        }
    }
    for ((is_file, id, user_id), bits) in bits {
        let level = match bits {
            7 => EDITOR,
            // A file has nothing to create inside it.
            5 if is_file => EDITOR,
            bits if bits & 1 == 1 => VIEWER,
            _ => continue,
        };
        hold(
            if is_file { &mut files } else { &mut folders },
            id,
            user_id,
            level,
            None,
        );
    }
    if folders.is_empty() && files.is_empty() {
        return Ok(());
    }

    let global_admins: HashSet<u64> = db::query!(
        tx,
        "SELECT m.model_id AS user_id FROM model_has_roles m JOIN roles r ON r.id = m.role_id \
         WHERE m.model_type = {MODEL_TYPE} AND r.guard_name = 'api' AND r.name = 'admin'"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("user_id"))
    .collect::<laravel::Result<_>>()?;

    let mut children: HashMap<Option<u64>, Vec<u64>> = HashMap::new();
    for row in &db::query!(tx, "SELECT id, folder_id FROM folders ORDER BY id")
        .select()
        .await?
    {
        children
            .entry(row.try_get("folder_id")?)
            .or_default()
            .push(row.try_get("id")?);
    }

    // Parents before children; `effective` is what each folder's members end up with.
    let mut effective: HashMap<u64, HashMap<u64, u8>> = HashMap::new();
    let mut restricted = Vec::new();
    let mut grants = Vec::new();
    let mut queue: Vec<(u64, HashMap<u64, u8>)> = children
        .get(&None)
        .into_iter()
        .flatten()
        .map(|id| (*id, HashMap::new()))
        .collect();
    let roots: HashSet<u64> = queue.iter().map(|(id, _)| *id).collect();
    while let Some((id, mut access)) = queue.pop() {
        let held = folders.remove(&id).unwrap_or_default();
        let widened = access.iter().any(|(user_id, level)| {
            *level < ADMIN
                && !global_admins.contains(user_id)
                && held.get(user_id).map_or(0, |(held, _)| *held) < *level
        });
        if widened {
            restricted.push(id);
            access.retain(|_, level| *level == ADMIN);
        }
        for (user_id, (level, created_at)) in held {
            if access.get(&user_id).copied().unwrap_or(0) < level {
                access.insert(user_id, level);
                grants.push((Some(id), None, user_id, level, created_at));
            }
        }
        // The Home folder passes nothing on, as before.
        let inherited = if roots.contains(&id) {
            HashMap::new()
        } else {
            access.clone()
        };
        for child in children.get(&Some(id)).into_iter().flatten() {
            queue.push((*child, inherited.clone()));
        }
        effective.insert(id, access);
    }

    if !files.is_empty() {
        for row in &db::query!(tx, "SELECT id, folder_id FROM files").select().await? {
            let id: u64 = row.try_get("id")?;
            let Some(held) = files.remove(&id) else { continue };
            let folder_id: u64 = row.try_get("folder_id")?;
            for (user_id, (level, created_at)) in held {
                let inherited = effective
                    .get(&folder_id)
                    .and_then(|access| access.get(&user_id))
                    .copied()
                    .unwrap_or(0);
                if inherited < level {
                    grants.push((None, Some(id), user_id, level, created_at));
                }
            }
        }
    }

    let now: Timestamp = laravel::now().into();
    for id in restricted {
        db::query!(tx, "UPDATE folders SET is_restricted = TRUE WHERE id = {id}")
            .update()
            .await?;
    }
    for (folder_id, file_id, user_id, level, created_at) in grants {
        let relation = match level {
            ADMIN => "admin",
            EDITOR => "editor",
            _ => "viewer",
        };
        let created_at = created_at.unwrap_or(now);
        db::query!(
            tx,
            "INSERT INTO access_grants (folder_id, file_id, user_id, relation, created_at, updated_at) \
             VALUES ({folder_id}, {file_id}, {user_id}, {relation}, {created_at}, {now})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// `{prefix}.{id}.{last}` → (id, value of `last`).
fn parse(name: &str, prefix: &str, value: impl Fn(&str) -> Option<u8>) -> Option<(u64, u8)> {
    let mut parts = name.split('.');
    if parts.next()? != prefix {
        return None;
    }
    let id = parts.next()?.parse().ok()?;
    let level = value(parts.next()?)?;
    parts.next().is_none().then_some((id, level))
}

fn hold(held: &mut Held, id: u64, user_id: u64, level: u8, created_at: Option<Timestamp>) {
    let entry = held
        .entry(id)
        .or_default()
        .entry(user_id)
        .or_insert((level, created_at));
    if entry.0 < level {
        *entry = (level, created_at);
    }
}
