//! File request (Req 14.4, 14.5, 14.7, 14.8): link cong khai chi cho tai len
//! vao dung mot folder. Token 32 byte, chi luu SHA-256 hex (dung lai ham cua
//! Share_Link).
use laravel::db::{self, values};
use laravel::time::Timestamp;

use crate::models::{FileRequest, Folder};
use crate::services::share_links::{ShareLinkService, ShareableKind, generate_token, hash_token};

#[derive(Debug)]
pub enum CreateError {
    ExpiryInPast,
    FolderNotFound,
    Db(laravel::Error),
}

impl From<laravel::Error> for CreateError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

#[derive(Debug)]
pub struct CreatedFileRequest {
    /// Token tho, chi xuat hien mot lan o day.
    pub token: String,
    pub request: FileRequest,
}

/// Ket qua quyet dinh cho mot lan upload (Req 14.7, 14.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadDecision {
    Allow,
    /// HTTP 413.
    OverQuota,
    /// HTTP 410.
    Expired,
}

/// Quota duoc kiem tra TRUOC het han: vuot quota -> 413 du link da het han;
/// 410 chi khi trong quota va het han.
pub fn decide(over_quota: bool, expired: bool) -> UploadDecision {
    if over_quota {
        UploadDecision::OverQuota
    } else if expired {
        UploadDecision::Expired
    } else {
        UploadDecision::Allow
    }
}

/// Het han khi `expires_at <= now`.
pub fn is_expired(expires_at: Option<Timestamp>, now: Timestamp) -> bool {
    expires_at.is_some_and(|expires| expires <= now)
}

pub struct FileRequestService;

impl FileRequestService {
    /// Quyen tao: admin toan cuc hoac admin cua folder (cung quy tac Share_Link).
    pub async fn can_create(user_id: u64, folder_id: u64) -> laravel::Result<bool> {
        ShareLinkService::can_manage(user_id, ShareableKind::Folder, folder_id).await
    }

    pub async fn create(
        created_by: u64,
        folder_id: u64,
        expires_at: Option<Timestamp>,
    ) -> Result<CreatedFileRequest, CreateError> {
        let now: Timestamp = laravel::now().into();
        if expires_at.is_some_and(|expires| expires <= now) {
            return Err(CreateError::ExpiryInPast);
        }
        if Folder::find_alive(folder_id).await?.is_none() {
            return Err(CreateError::FolderNotFound);
        }
        let token = generate_token()?;
        let token_hash = hash_token(&token);
        db::table("file_requests")
            .insert(values! {
                folder_id: folder_id,
                token_hash: token_hash.clone(),
                created_by: created_by,
                expires_at: expires_at,
                created_at: now,
            })
            .await?;
        let request = Self::find_by_token(&token)
            .await?
            .ok_or_else(|| laravel::Error::msg("Không tạo được liên kết yêu cầu tệp."))?;
        Ok(CreatedFileRequest { token, request })
    }

    pub async fn find_by_token(token: &str) -> laravel::Result<Option<FileRequest>> {
        let token_hash = hash_token(token);
        FileRequest::query()
            .filter(FileRequest::token_hash.eq(token_hash.as_str()))
            .first()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_is_checked_before_expiry() {
        assert_eq!(decide(true, true), UploadDecision::OverQuota);
        assert_eq!(decide(true, false), UploadDecision::OverQuota);
        assert_eq!(decide(false, true), UploadDecision::Expired);
        assert_eq!(decide(false, false), UploadDecision::Allow);
    }

    #[test]
    fn expiry_boundary() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let past = Timestamp::from_second(now.as_second() - 1).unwrap();
        let future = Timestamp::from_second(now.as_second() + 1).unwrap();
        assert!(!is_expired(None, now));
        assert!(is_expired(Some(now), now));
        assert!(is_expired(Some(past), now));
        assert!(!is_expired(Some(future), now));
    }
}
