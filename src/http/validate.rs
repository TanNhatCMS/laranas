use laravel::prelude::*;
use serde_json::Value;

/// Body JSON cua request; tra `Null` khi khong co body hoac body khong phai
/// JSON (cac endpoint POST khong body nhu `trash`, `my-folder`).
pub async fn body(request: &Request) -> Value {
    request.parse::<Value>().unwrap_or(Value::Null)
}

pub fn as_str<'a>(body: &'a Value, field: &str) -> Option<&'a str> {
    body.get(field)?.as_str()
}

pub fn as_i64(body: &Value, field: &str) -> Option<i64> {
    body.get(field)?.as_i64()
}

pub fn as_u64(body: &Value, field: &str) -> Option<u64> {
    body.get(field)?.as_u64()
}

pub fn as_bool(body: &Value, field: &str) -> Option<bool> {
    body.get(field)?.as_bool()
}

/// Chuoi CSV hoac mang JSON -> chuoi CSV (vd field `permission`/`role`).
pub fn as_csv(body: &Value, field: &str) -> Option<String> {
    match body.get(field)? {
        Value::String(s) => Some(s.clone()),
        Value::Array(items) => Some(items.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(",")),
        _ => None,
    }
}

/// Ten nguoi: 3-50 ky tu, chi chu cai (unicode) va khoang trang
/// (regex goc `/^[\pL\s]+$/u`).
pub fn check_name(name: &str) -> Result<(), String> {
    let len = name.chars().count();
    if name.is_empty() {
        return Err("Trường Họ và tên là bắt buộc.".to_string());
    }
    if len < 3 {
        return Err("Họ và tên phải có ít nhất 3 ký tự.".to_string());
    }
    if len > 50 {
        return Err("Họ và tên không được vượt quá 50 ký tự.".to_string());
    }
    if !name.chars().all(|c| c.is_alphabetic() || c.is_whitespace()) {
        return Err("Họ và tên không đúng định dạng.".to_string());
    }
    Ok(())
}

/// Username: 4-32 ky tu `[a-zA-Z0-9_.]` (regex goc).
pub fn check_username(username: &str) -> Result<(), String> {
    let len = username.chars().count();
    if username.is_empty() {
        return Err("Trường Tài khoản là bắt buộc.".to_string());
    }
    if len < 4 {
        return Err("Tài khoản phải có ít nhất 4 ký tự.".to_string());
    }
    if len > 32 {
        return Err("Tài khoản không được vượt quá 32 ký tự.".to_string());
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Err("Tài khoản không đúng định dạng.".to_string());
    }
    Ok(())
}

/// Mat khau: 4-64 ky tu.
pub fn check_password(password: &str) -> Result<(), String> {
    let len = password.chars().count();
    if password.is_empty() {
        return Err("Trường Mật khẩu là bắt buộc.".to_string());
    }
    if len < 4 {
        return Err("Mật khẩu phải có ít nhất 4 ký tự.".to_string());
    }
    if len > 64 {
        return Err("Mật khẩu không được vượt quá 64 ký tự.".to_string());
    }
    Ok(())
}

/// Moi phan tu CSV phai thuoc danh sach cho phep (rule
/// `CommaSeparatedArray` goc).
pub fn check_csv_values(csv: &str, allowed: &[&str], attribute: &str) -> Result<(), String> {
    for value in csv.split(',').map(str::trim) {
        if !allowed.contains(&value) {
            return Err(format!("{attribute} đã chọn không hợp lệ."));
        }
    }
    Ok(())
}

/// URL hop le (http/https) — thay `filter_var($path, FILTER_VALIDATE_URL)`.
pub fn is_valid_url(path: &str) -> bool {
    (path.starts_with("http://") || path.starts_with("https://"))
        && path.len() > 10
        && !path.contains(char::is_whitespace)
}
