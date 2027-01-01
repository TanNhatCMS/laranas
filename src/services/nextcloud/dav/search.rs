//! Tìm kiếm `SEARCH /remote.php/dav` (docs/spec-nextcloud-compat.md NC-11): DASL
//! `basicsearch` của client Nextcloud Android (`NcSearchMethod`), scope `/files/{user}`
//! depth infinity, trả 207 multistatus cùng định dạng PROPFIND.
//!
//! Các điều kiện hỗ trợ đúng như spec: `oc:favorite EQ yes`, `d:displayname LIKE %q%`
//! (bỏ dấu tiếng Việt qua `services::accents`), `d:getlastmodified` GT/LT (literal là số
//! epoch mili giây/giây hoặc ISO 8601), `d:getcontenttype LIKE image/%` (OR `video/%`),
//! `d:is-collection`, `oc:fileid EQ` (client dùng cho `FILE_ID_SEARCH`), `d:limit` (tối đa
//! 500) và `d:orderby getlastmodified descending`. Chỉ trả mục user đọc được (cùng quy tắc
//! PROPFIND: folder phải `can_enter`, file nằm trong folder được đi vào).
//!
//! Lưu ý client bind tiền tố `oc` SAI namespace (`http://nextcloud.com/ns` thay vì
//! `http://owncloud.org/ns` — kế hoạch §7 rủi ro 2): parser so theo URI rồi chuẩn hóa về
//! `NS_OC` khi dựng danh sách property.

use std::collections::HashSet;

use laravel::http::{Request, Response};
use laravel::time::Timestamp;
use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::{LocalName, ResolveResult};

use super::HrefBase;
use super::access::Access;
use super::props::{self, Item, Listing};
use super::xml::{self, DavResponse, NS_OC, PropName};
use crate::models::{AppToken, File, Folder, User};
use crate::services::accents;
use crate::services::nextcloud::errors::CompatError;

/// Giới hạn kết quả tối đa của một lần tìm kiếm (spec NC-11).
const SEARCH_LIMIT: usize = 500;

/// Namespace `oc` mà client bind SAI khi dựng body SEARCH.
const WRONG_OC_NS: &str = "http://nextcloud.com/ns";

/// Điểm vào của `SEARCH` — đến từ gốc `/remote.php/dav` hay `/files/…` đều tìm theo scope
/// `/files/{user}` đọc từ body (client luôn gửi scope đó).
pub async fn handle(user: &User, request: &Request) -> laravel::Result<Response> {
    let body = request.content().map_or(&[][..], |bytes| bytes.as_ref());
    let query = parse_search(body)?;
    check_scope(&query, user, request)?;

    let access = Access::load(user).await?;
    let collected = collect_items(&access).await?;
    let listing = Listing::load(access, collected.iter().map(|(item, _)| item)).await?;

    let mut matched: Vec<&(Item, Vec<String>)> = collected
        .iter()
        .filter(|(item, _)| matches(&query.conditions, item, &listing.stars))
        .collect();
    // `d:orderby getlastmodified descending` (mặc định khi client không gửi): mới nhất
    // trước; hòa nhau thì id giảm dần để thứ tự ổn định.
    let by_newest = |a: &(Item, Vec<String>), b: &(Item, Vec<String>)| {
        item_updated_at(&b.0)
            .cmp(&item_updated_at(&a.0))
            .then_with(|| item_id(&b.0).cmp(&item_id(&a.0)))
    };
    let by_oldest = |a: &(Item, Vec<String>), b: &(Item, Vec<String>)| {
        item_updated_at(&a.0)
            .cmp(&item_updated_at(&b.0))
            .then_with(|| item_id(&a.0).cmp(&item_id(&b.0)))
    };
    if query.order_desc {
        matched.sort_by(|a, b| by_newest(a, b));
    } else {
        matched.sort_by(|a, b| by_oldest(a, b));
    }
    matched.truncate(query.limit);

    let base = HrefBase {
        origin: request.origin(),
        login: user.username.clone(),
    };
    let responses = matched
        .iter()
        .map(|(item, path)| {
            let mut response = DavResponse {
                href: base.files(path, !item_is_file(item)),
                ..Default::default()
            };
            listing.fill(&mut response, item, &query.requested);
            response
        })
        .collect::<Vec<_>>();
    Ok(super::files::multistatus_response(xml::multistatus(&responses)))
}

// ----------------------------------------------------------------- điều kiện WHERE

/// Cây điều kiện `d:where` đã parse. Lá không hỗ trợ được tính trung lập (luôn đúng) để
/// một điều kiện lạ từ client không xóa sạch kết quả.
#[derive(Debug)]
enum Where {
    All,
    And(Vec<Where>),
    Or(Vec<Where>),
    IsCollection,
    Favorite(String),
    FileId(String),
    DisplayNameLike(String),
    ContentTypeLike(String),
    ModifiedGt(String),
    ModifiedLt(String),
}

/// Dữ liệu đã parse của một body SEARCH.
struct SearchQuery {
    /// Property client xin trong `d:select` (`None` = allprop).
    requested: xml::Requested,
    /// `d:scope/d:href` client gửi, ví dụ `/files/alice`.
    scope: Option<String>,
    conditions: Where,
    /// `d:orderby getlastmodified descending` (true) — thiếu orderby vẫn xếp mới nhất trước.
    order_desc: bool,
    limit: usize,
}

/// `<d:where>` là container: chứa đúng một điều kiện (client) — nhiều hơn thì gộp `and`.
fn parse_where(node: &Node) -> Where {
    let conditions: Vec<Where> = node.children.iter().map(parse_condition).collect();
    match conditions.len() {
        0 => Where::All,
        1 => conditions.into_iter().next().unwrap_or(Where::All),
        _ => Where::And(conditions),
    }
}

fn parse_condition(node: &Node) -> Where {
    match node.name.as_str() {
        "and" => Where::And(node.children.iter().map(parse_condition).collect()),
        "or" => Where::Or(node.children.iter().map(parse_condition).collect()),
        "is-collection" => Where::IsCollection,
        "eq" | "like" | "gt" | "lt" => {
            let prop = node
                .children
                .iter()
                .find(|child| child.name == "prop")
                .and_then(|prop| prop.children.first());
            let literal = node
                .children
                .iter()
                .find(|child| child.name == "literal")
                .map(|literal| literal.text.trim().to_string())
                .unwrap_or_default();
            match (node.name.as_str(), prop.map(|prop| prop.name.as_str()).unwrap_or("")) {
                (_, "favorite") => Where::Favorite(literal),
                (_, "fileid") => Where::FileId(literal),
                ("like", "displayname") => Where::DisplayNameLike(literal),
                ("like", "getcontenttype") => Where::ContentTypeLike(literal),
                ("gt", "getlastmodified") => Where::ModifiedGt(literal),
                ("lt", "getlastmodified") => Where::ModifiedLt(literal),
                _ => Where::All,
            }
        }
        _ => Where::All,
    }
}

/// Đối chiếu một mục với cây điều kiện.
fn matches(condition: &Where, item: &Item, stars: &HashSet<(String, u64)>) -> bool {
    match condition {
        Where::All => true,
        Where::And(list) => list.iter().all(|condition| matches(condition, item, stars)),
        Where::Or(list) => list.iter().any(|condition| matches(condition, item, stars)),
        Where::IsCollection => !item_is_file(item),
        Where::Favorite(literal) => item_starred(item, stars) == (literal.trim() == "yes"),
        Where::FileId(literal) => item_id(item) == literal.trim(),
        Where::DisplayNameLike(literal) => like_matches(&item_name(item), literal),
        Where::ContentTypeLike(literal) => {
            item_is_file(item) && like_matches(&props::mime_type(&item_name(item)), literal)
        }
        Where::ModifiedGt(literal) => matches_time(item, literal, |at, threshold| at > threshold),
        Where::ModifiedLt(literal) => matches_time(item, literal, |at, threshold| at < threshold),
    }
}

fn matches_time(item: &Item, literal: &str, compare: impl Fn(Timestamp, Timestamp) -> bool) -> bool {
    match (item_updated_at(item), parse_time(literal)) {
        (Some(at), Some(threshold)) => compare(at, threshold),
        _ => false,
    }
}

/// Literal của `d:getlastmodified`: client gửi số epoch (mili giây cho `d:lt`/`d:gt` bọc
/// trong `d:and`, giây hoặc ISO 8601 cho điều kiện chính).
fn parse_time(literal: &str) -> Option<Timestamp> {
    let raw = literal.trim();
    if let Ok(number) = raw.parse::<i64>() {
        // ~1.7e12 là mili giây của thời đại hiện tại; giây thì nhỏ hơn nhiều.
        return if number.abs() > 100_000_000_000 {
            Timestamp::from_millisecond(number).ok()
        } else {
            Timestamp::from_second(number).ok()
        };
    }
    raw.parse::<Timestamp>().ok()
}

/// SQL LIKE với `%` là wildcard bất kỳ; so sau khi bỏ dấu/khoảng trắng/lowercase
/// (`accents::search_key`) để "hoa don" khớp "Hóa đơn".
fn like_matches(value: &str, pattern: &str) -> bool {
    let value = accents::search_key(value);
    let pattern = accents::search_key(pattern);
    if !pattern.contains('%') {
        return value == pattern;
    }
    let anchored_start = !pattern.starts_with('%');
    let anchored_end = !pattern.ends_with('%');
    let parts: Vec<&str> = pattern.split('%').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        return true;
    }
    let mut rest = value.as_str();
    for (index, part) in parts.iter().enumerate() {
        let anchored_head = index == 0 && anchored_start;
        let anchored_tail = index + 1 == parts.len() && anchored_end;
        if anchored_head && anchored_tail {
            return rest == *part;
        }
        if anchored_head {
            let Some(stripped) = rest.strip_prefix(part) else {
                return false;
            };
            rest = stripped;
        } else if anchored_tail {
            if !rest.ends_with(part) {
                return false;
            }
            rest = "";
        } else {
            let Some(position) = rest.find(part) else {
                return false;
            };
            rest = &rest[position + part.len()..];
        }
    }
    true
}

// ----------------------------------------------------------------- thu thập mục

/// Toàn bộ mục user đọc được (depth infinity từ scope `/files/{user}`): folder phải
/// `can_enter`, file nằm trong folder được đi vào, file `link` không hiện — cùng quy tắc
/// PROPFIND. Không cần `paths::resolve` vì tìm kiếm đi từ gốc, không theo path request.
async fn collect_items(access: &Access) -> laravel::Result<Vec<(Item, Vec<String>)>> {
    let mut out = Vec::new();
    if access.is_admin {
        if let Some(home) = Folder::home().await? {
            for child in Folder::children_alive(home.id).await? {
                let path = vec![child.name.clone()];
                walk(access, child, path, &mut out).await?;
            }
        }
    } else {
        for entry in access.root_entries().await? {
            walk(access, entry.folder, vec![entry.name.clone()], &mut out).await?;
        }
        for entry in access.root_files().await? {
            out.push((Item::File(entry.file), vec![entry.name]));
        }
    }
    Ok(out)
}

/// `path` là đường dẫn DAV của chính `folder`. Duyệt một subtree đã biết user đi vào được: đẩy chính folder, rồi con và file trong đó.
async fn walk(
    access: &Access,
    folder: Folder,
    path: Vec<String>,
    out: &mut Vec<(Item, Vec<String>)>,
) -> laravel::Result<()> {
    if !access.can_enter(&folder) {
        return Ok(());
    }
    out.push((Item::Folder(folder.clone()), path.clone()));

    for child in Folder::children_alive(folder.id).await? {
        if access.can_enter(&child) {
            let mut child_path = path.clone();
            child_path.push(child.name.clone());
            Box::pin(walk(access, child, child_path, out)).await?;
        }
    }
    for file in File::alive_in_folder(folder.id).await? {
        // File `link` là lối tắt của web, không hiện trong DAV (như PROPFIND).
        if file.file_type != "link" {
            let mut file_path = path.clone();
            file_path.push(file.name.clone().unwrap_or_default());
            out.push((Item::File(file), file_path));
        }
    }
    Ok(())
}

// ----------------------------------------------------------------- tra cứu trên Item

fn item_is_file(item: &Item) -> bool {
    matches!(item, Item::File(_))
}

fn item_id(item: &Item) -> String {
    match item {
        Item::File(file) => file.id.to_string(),
        Item::Folder(folder) => folder.id.to_string(),
        Item::Root { .. } => String::new(),
    }
}

fn item_name(item: &Item) -> String {
    match item {
        Item::File(file) => file.name.clone().unwrap_or_default(),
        Item::Folder(folder) => folder.name.clone(),
        Item::Root { .. } => String::new(),
    }
}

fn item_updated_at(item: &Item) -> Option<Timestamp> {
    match item {
        Item::File(file) => Some(file.updated_at),
        Item::Folder(folder) => Some(folder.updated_at),
        Item::Root { .. } => None,
    }
}

fn item_starred(item: &Item, stars: &HashSet<(String, u64)>) -> bool {
    match item {
        Item::File(file) => stars.contains(&("file".to_string(), file.id)),
        Item::Folder(folder) => stars.contains(&("folder".to_string(), folder.id)),
        Item::Root { .. } => false,
    }
}

// ----------------------------------------------------------------- scope

/// Scope client gửi luôn là `/files/{user}` của chính nó; tài khoản khác → 403.
fn check_scope(query: &SearchQuery, user: &User, request: &Request) -> laravel::Result<()> {
    let Some(scope_user) = query.scope.as_deref().and_then(|href| href.strip_prefix("/files/")) else {
        return Err(CompatError::BadRequest("Thiếu d:scope/d:href dạng /files/{user}.".to_string()).into());
    };
    let scope_user = scope_user.trim_end_matches('/');
    let issued = request
        .extension::<AppToken>()
        .is_some_and(|token| token.login_name == scope_user);
    if scope_user != user.username && !issued {
        return Err(
            CompatError::Forbidden("Scope tìm kiếm phải nằm dưới files của tài khoản đang gọi.".to_string()).into(),
        );
    }
    Ok(())
}

// ----------------------------------------------------------------- parse DASL

/// Một element XML: namespace URI, tên local, text gộp và các con.
struct Node {
    ns: String,
    name: String,
    text: String,
    children: Vec<Node>,
}

fn resolved_name(ns: &ResolveResult, local: LocalName<'_>) -> (String, String) {
    let uri = match ns {
        ResolveResult::Bound(ns) => ns.as_ref().to_string(),
        ResolveResult::Unbound => String::new(),
        ResolveResult::Unknown(prefix) => prefix.clone(),
    };
    (uri, local.as_ref().to_string())
}

/// Parse body thành DOM nhỏ — đủ để đọc cây `d:where` lồng nhau (and/or) một lượt.
fn parse_dom(body: &[u8]) -> Result<Node, CompatError> {
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<Node> = Vec::new();
    let mut buffer = Vec::new();
    loop {
        let (ns, event) = reader
            .read_resolved_event_into(&mut buffer)
            .map_err(|_| CompatError::BadRequest("Body SEARCH không phải XML hợp lệ.".to_string()))?;
        match event {
            Event::Start(element) => {
                let (ns, name) = resolved_name(&ns, element.local_name());
                stack.push(Node {
                    ns,
                    name,
                    text: String::new(),
                    children: Vec::new(),
                });
            }
            Event::Empty(element) => {
                let (ns, name) = resolved_name(&ns, element.local_name());
                let node = Node {
                    ns,
                    name,
                    text: String::new(),
                    children: Vec::new(),
                };
                if let Some(top) = stack.last_mut() {
                    top.children.push(node);
                }
            }
            Event::Text(text) => {
                let content = quick_xml::escape::unescape(text.xml10_content().as_ref())
                    .map_err(|_| CompatError::BadRequest("Body SEARCH không phải XML hợp lệ.".to_string()))?
                    .into_owned();
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&content);
                }
            }
            Event::End(_) => {
                let node = stack
                    .pop()
                    .ok_or_else(|| CompatError::BadRequest("Body SEARCH không phải XML hợp lệ.".to_string()))?;
                match stack.last_mut() {
                    Some(top) => top.children.push(node),
                    None => return Ok(node),
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Err(CompatError::BadRequest(
        "Body SEARCH không phải XML hợp lệ.".to_string(),
    ))
}

fn child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.children.iter().find(|child| child.name == name)
}

fn text_of<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    child(node, name)
        .map(|child| child.text.trim())
        .filter(|text| !text.is_empty())
}

/// Namespace `oc` client bind sai (`http://nextcloud.com/ns`) → chuẩn hóa về `NS_OC`.
fn normalize_ns(ns: &str) -> String {
    match ns {
        WRONG_OC_NS => NS_OC.to_string(),
        other => other.to_string(),
    }
}

/// Parse body DASL đúng hình dạng `NcSearchMethod` của client: `d:basicsearch` với
/// `d:select/d:prop`, `d:from/d:scope`, `d:where`, `d:orderby`, `d:limit/d:nresults`.
fn parse_search(body: &[u8]) -> Result<SearchQuery, CompatError> {
    let root = parse_dom(body)?;
    if root.name != "searchrequest" {
        return Err(CompatError::BadRequest(
            "Body SEARCH phải là d:searchrequest.".to_string(),
        ));
    }
    let basic = child(&root, "basicsearch")
        .ok_or_else(|| CompatError::BadRequest("Thiếu d:basicsearch trong body SEARCH.".to_string()))?;

    let requested = child(basic, "select")
        .and_then(|select| child(select, "prop"))
        .map(|prop| {
            prop.children
                .iter()
                .map(|node| PropName {
                    ns: normalize_ns(&node.ns),
                    name: node.name.clone(),
                })
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty())
        .map(Some)
        .unwrap_or(None);

    let scope = child(basic, "from")
        .and_then(|from| child(from, "scope"))
        .and_then(|scope| text_of(scope, "href"))
        .map(str::to_string);

    let conditions = match child(basic, "where") {
        Some(where_) => parse_where(where_),
        None => Where::All,
    };

    // `d:orderby/d:order` chỉ hỗ trợ `d:getlastmodified`; descending nếu có `d:descending`.
    let order_desc = child(basic, "orderby")
        .and_then(|orderby| child(orderby, "order"))
        .is_none_or(|order| order.children.iter().any(|child| child.name == "descending"));

    let limit = child(basic, "limit")
        .and_then(|limit| text_of(limit, "nresults"))
        .and_then(|nresults| nresults.parse::<usize>().ok())
        .map_or(SEARCH_LIMIT, |nresults| nresults.min(SEARCH_LIMIT));

    Ok(SearchQuery {
        requested,
        scope,
        conditions,
        order_desc,
        limit,
    })
}
