//! XML của WebDAV: đọc body `PROPFIND`, ghi `d:multistatus`.

use quick_xml::NsReader;
use quick_xml::events::Event;
use quick_xml::name::{LocalName, ResolveResult};

use crate::services::nextcloud::errors::CompatError;

pub const NS_DAV: &str = "DAV:";
pub const NS_OC: &str = "http://owncloud.org/ns";
pub const NS_NC: &str = "http://nextcloud.org/ns";

/// Tên một property: namespace URI + local name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PropName {
    pub ns: String,
    pub name: String,
}

impl PropName {
    pub fn dav(name: &str) -> Self {
        Self {
            ns: NS_DAV.to_string(),
            name: name.to_string(),
        }
    }
}

/// Giá trị một property trong multistatus.
#[derive(Debug, Clone)]
pub enum PropValue {
    Text(String),
    /// `<d:resourcetype><d:collection/></d:resourcetype>`.
    Collection,
    /// Element rỗng, ví dụ `<d:resourcetype/>` của một file.
    Empty,
}

/// Property client xin trong body `PROPFIND`; `None` = `allprop` (không body, hoặc `<d:allprop/>`).
pub type Requested = Option<Vec<PropName>>;

/// Một `<d:response>`: property có (propstat 200) và không có (propstat 404).
#[derive(Debug, Default)]
pub struct DavResponse {
    pub href: String,
    pub found: Vec<(PropName, PropValue)>,
    pub missing: Vec<PropName>,
}

/// Đọc danh sách property của body `PROPFIND`. Body rỗng hoặc `<d:allprop/>` → `None`.
pub fn parse_propfind(body: &[u8]) -> Result<Requested, CompatError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut requested = Vec::new();
    let mut allprop = false;
    let mut depth = 0usize;
    // Độ sâu của element `d:prop` đang mở; `None` khi không nằm trong một `d:prop`.
    let mut prop_depth: Option<usize> = None;
    loop {
        let (ns, event) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|_| CompatError::BadRequest("Body XML không hợp lệ.".to_string()))?;
        match event {
            Event::Start(element) => {
                let (is_dav, name) = element_name(&ns, element.local_name());
                if prop_depth.is_some_and(|at| at + 1 == depth) {
                    requested.push(name);
                } else if is_dav && prop_depth.is_none() {
                    match name.name.as_str() {
                        "prop" => prop_depth = Some(depth),
                        "allprop" | "propname" => allprop = true,
                        _ => {}
                    }
                }
                depth += 1;
            }
            Event::Empty(element) => {
                let (is_dav, name) = element_name(&ns, element.local_name());
                if prop_depth.is_some_and(|at| at + 1 == depth) {
                    requested.push(name);
                } else if is_dav && prop_depth.is_none() && matches!(name.name.as_str(), "allprop" | "propname") {
                    allprop = true;
                }
            }
            Event::End(element) => {
                depth = depth.saturating_sub(1);
                if prop_depth == Some(depth) && element.local_name().as_ref() == "prop" {
                    prop_depth = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if allprop || requested.is_empty() {
        return Ok(None);
    }
    Ok(Some(requested))
}

/// `(nằm trong namespace `DAV:`, tên đầy đủ)` của một element vừa đọc. Tiền tố không khai
/// báo được giữ nguyên làm namespace để property đó vẫn ra đúng trong propstat 404.
fn element_name(ns: &ResolveResult, local: LocalName<'_>) -> (bool, PropName) {
    let uri = match ns {
        ResolveResult::Bound(ns) => ns.as_ref().to_string(),
        ResolveResult::Unbound => String::new(),
        ResolveResult::Unknown(prefix) => prefix.clone(),
    };
    (
        uri == NS_DAV,
        PropName {
            ns: uri,
            name: local.as_ref().to_string(),
        },
    )
}

/// Ghi `d:multistatus`. Response thành công không có `d:status` ở cấp response.
pub fn multistatus(responses: &[DavResponse]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <d:multistatus xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\" xmlns:nc=\"http://nextcloud.org/ns\">\n",
    );
    for response in responses {
        xml.push_str("<d:response>\n<d:href>");
        xml.push_str(&quick_xml::escape::escape(&response.href));
        xml.push_str("</d:href>\n");
        propstat(
            &mut xml,
            200,
            response.found.iter().map(|(name, value)| (name, Some(value))),
        );
        propstat(&mut xml, 404, response.missing.iter().map(|name| (name, None)));
        xml.push_str("</d:response>\n");
    }
    xml.push_str("</d:multistatus>\n");
    xml
}

fn propstat<'a>(xml: &mut String, status: u16, props: impl Iterator<Item = (&'a PropName, Option<&'a PropValue>)>) {
    let mut props = props.peekable();
    if props.peek().is_none() {
        return;
    }
    xml.push_str("<d:propstat>\n<d:prop>\n");
    for (name, value) in props {
        write_prop(xml, name, value);
        xml.push('\n');
    }
    xml.push_str("</d:prop>\n<d:status>HTTP/1.1 ");
    xml.push_str(status_line(status));
    xml.push_str("</d:status>\n</d:propstat>\n");
}

fn write_prop(xml: &mut String, name: &PropName, value: Option<&PropValue>) {
    let (prefix, declare) = match name.ns.as_str() {
        NS_DAV => ("d", ""),
        NS_OC => ("oc", ""),
        NS_NC => ("nc", ""),
        other => ("x", &*format!(" xmlns:x=\"{}\"", quick_xml::escape::escape(other))),
    };
    let tag = quick_xml::escape::escape(&name.name);
    match value {
        Some(PropValue::Text(text)) => xml.push_str(&format!(
            "<{prefix}:{tag}>{}</{prefix}:{tag}>",
            quick_xml::escape::escape(text)
        )),
        Some(PropValue::Collection) => {
            xml.push_str(&format!("<{prefix}:{tag}><d:collection/></{prefix}:{tag}>"));
        }
        Some(PropValue::Empty) | None => xml.push_str(&format!("<{prefix}:{tag}{declare}/>")),
    }
}

fn status_line(status: u16) -> &'static str {
    match status {
        200 => "200 OK",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        409 => "409 Conflict",
        412 => "412 Precondition Failed",
        423 => "423 Locked",
        503 => "503 Service Unavailable",
        507 => "507 Insufficient Storage",
        _ => "200 OK",
    }
}

/// Yêu cầu `PROPPATCH` (`d:propertyupdate`): property muốn đặt kèm giá trị text và
/// property muốn gỡ.
#[derive(Debug, Default)]
pub struct Proppatch {
    pub set: Vec<(PropName, String)>,
    pub remove: Vec<PropName>,
}

/// Đọc body `PROPPATCH`: `d:set`/`d:remove` → `d:prop` → các element property con.
pub fn parse_proppatch(body: &[u8]) -> Result<Proppatch, CompatError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(CompatError::BadRequest("Body PROPPATCH trống.".to_string()));
    }
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut result = Proppatch::default();
    let mut depth = 0usize;
    // Nhánh `d:set`/`d:remove` đang chờ `d:prop` của nó mở ra.
    let mut pending: Option<bool> = None;
    // Độ sâu của `d:prop` đang mở kèm nhánh của nó.
    let mut prop: Option<(usize, bool)> = None;
    loop {
        let (ns, event) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|_| CompatError::BadRequest("Body XML không hợp lệ.".to_string()))?;
        match event {
            Event::Start(element) => {
                let (is_dav, name) = element_name(&ns, element.local_name());
                if let Some((at, is_set)) = prop {
                    if at + 1 == depth {
                        if is_set {
                            result.set.push((name, String::new()));
                        } else {
                            result.remove.push(name);
                        }
                    }
                } else if is_dav && name.name == "prop" && pending.is_some() {
                    prop = Some((depth, pending.take().expect("đang có nhánh chờ")));
                } else if is_dav && name.name == "set" {
                    pending = Some(true);
                } else if is_dav && name.name == "remove" {
                    pending = Some(false);
                }
                depth += 1;
            }
            Event::Empty(element) => {
                let (is_dav, name) = element_name(&ns, element.local_name());
                if let Some((at, is_set)) = prop {
                    if at + 1 == depth {
                        if is_set {
                            result.set.push((name, String::new()));
                        } else {
                            result.remove.push(name);
                        }
                    }
                } else if is_dav && name.name == "prop" && pending.is_some() {
                    prop = Some((depth, pending.take().expect("đang có nhánh chờ")));
                }
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if prop.is_some_and(|(at, _)| at == depth) {
                    prop = None;
                }
            }
            Event::Text(raw) => {
                if let Some((_, true)) = prop {
                    let value = raw.xml10_content().trim().to_string();
                    if !value.is_empty()
                        && let Some((_, slot)) = result.set.last_mut()
                    {
                        slot.push_str(&value);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(result)
}
