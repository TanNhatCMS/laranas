//! FTP side of a remote disk (`remote_disk` owns the cache and the sync queue): plain FTP, or FTPS with
//! explicit TLS. Passive mode only; implicit FTPS (port 990) is not available in OpenDAL.
use std::time::Duration;

use opendal::layers::TimeoutLayer;
use opendal::{ErrorKind, Operator, Writer};

use crate::services::disk_registry::{DiskError, FtpDiskConfig, decrypt_secret};

pub const DEFAULT_PORT: u16 = 21;
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const MAX_TIMEOUT_SECS: u64 = 600;

/// FTP is a line protocol and the client writes values as they are: a line break inside a path or an
/// account name would start a second command.
pub fn is_safe(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

/// `password` is the plain text, checked before it is encrypted.
pub fn validate(host: &str, root: &str, username: Option<&str>, password: Option<&str>) -> Result<(), DiskError> {
    let invalid = |message: &str| Err(DiskError::InvalidConfig(message.to_string()));
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c.is_control() || "/@?#".contains(c)) {
        return invalid("Máy chủ FTP phải là tên máy hoặc địa chỉ IP, không kèm ftp://, tài khoản hay đường dẫn.");
    }
    if ![root, username.unwrap_or_default(), password.unwrap_or_default()]
        .into_iter()
        .all(is_safe)
    {
        return invalid("Đường dẫn, tài khoản và mật khẩu FTP không được chứa ký tự xuống dòng hay ký tự điều khiển.");
    }
    Ok(())
}

pub fn operator(config: &FtpDiskConfig) -> Result<Operator, DiskError> {
    let scheme = if config.tls { "ftps" } else { "ftp" };
    // Without a user OpenDAL sends no login at all, and servers refuse every command.
    let (username, password) = match &config.username {
        Some(username) => {
            let password = config.password_encrypted.as_ref().map(decrypt_secret).transpose()?;
            (username.as_str(), password.unwrap_or_default())
        }
        None => ("anonymous", "anonymous@".to_string()),
    };
    let builder = opendal::services::Ftp::default()
        .endpoint(&format!("{scheme}://{}:{}", config.host, config.port))
        .root(&config.root)
        .user(username)
        .password(&password);
    let timeout = Duration::from_secs(config.timeout_secs);
    Operator::new(builder)
        .map(|operator| operator.layer(TimeoutLayer::new().with_timeout(timeout).with_io_timeout(timeout)))
        .map_err(|err| DiskError::InvalidConfig(format!("Cấu hình FTP không hợp lệ: {err}")))
}

/// Finish an upload. OpenDAL sends the bytes to a temporary file, then renames it over `path`; some
/// servers (IIS) answer 550 when `path` exists. Only then is the old file removed and the rename sent
/// again: the new bytes are already on the server, and in the cache until the sync row is settled.
pub async fn close(operator: &Operator, writer: &mut Writer, path: &str) -> opendal::Result<()> {
    match writer.close().await {
        Err(err) if err.kind() == ErrorKind::NotFound && operator.exists(path).await? => {
            operator.delete(path).await?;
            writer.close().await.map(drop)
        }
        result => result.map(drop),
    }
}
