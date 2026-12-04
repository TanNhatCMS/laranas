//! Share_Link (Req 6): token ngau nhien 32 byte, chi luu SHA-256 hex cua token
//! (Req 6.9), het han, thu hoi, kiem tra role va co chan download, cung viec
//! fallback quyen file -> folder cha (Req 6.8).
//!
//! `/view/{base64}` signed URL khong thuoc module nay va khong bi thay doi
//! (Req 6.10).
use laravel::db::{self, col, values};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{File, Folder, ShareLink};
use crate::services::permissions::{self, FolderPermissions};

/// So byte entropy cua token (Req 6.1: toi thieu 32).
pub const TOKEN_BYTES: usize = 32;

pub const ROLE_VIEWER: &str = "viewer";
pub const ROLE_EDITOR: &str = "editor";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareableKind {
    File,
    Folder,
}

impl ShareableKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "file" => Some(Self::File),
            "folder" => Some(Self::Folder),
            _ => None,
        }
    }
}

/// Quyen ma mot Share_Link cap. `viewer` chi doc; `editor` them tao + sua
/// (khong xoa). `download` = doc va khong bi co chan download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareAccess {
    pub read: bool,
    pub create: bool,
    pub update: bool,
    pub delete: bool,
    pub download: bool,
}

/// Quyen theo role + co chan download. Role la gia tri la tra ve `None`.
pub fn access_for(role: &str, block_download: bool) -> Option<ShareAccess> {
    let (create, update) = match role {
        ROLE_VIEWER => (false, false),
        ROLE_EDITOR => (true, true),
        _ => return None,
    };
    Some(ShareAccess {
        read: true,
        create,
        update,
        delete: false,
        download: !block_download,
    })
}

/// Token ngau nhien `TOKEN_BYTES` byte, ma hoa base64 URL-safe khong padding.
pub fn generate_token() -> laravel::Result<String> {
    use base64::Engine;
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| laravel::Error::msg("Không tạo được mã chia sẻ."))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// SHA-256 hex (64 ky tu) cua token.
pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Link con hieu luc tai `now`: chua thu hoi va (khong het han hoac
/// `expires_at > now`).
pub fn is_active(expires_at: Option<Timestamp>, revoked_at: Option<Timestamp>, now: Timestamp) -> bool {
    revoked_at.is_none() && expires_at.is_none_or(|expires| expires > now)
}

#[derive(Debug)]
pub enum CreateError {
    /// Role khong phai `viewer` / `editor`.
    InvalidRole,
    /// Het han khong o tuong lai.
    ExpiryInPast,
    /// Dich khong ton tai hoac da vao thung rac.
    TargetNotFound,
    Db(laravel::Error),
}

impl From<laravel::Error> for CreateError {
    fn from(err: laravel::Error) -> Self {
        Self::Db(err)
    }
}

/// Ket qua tao: token tho chi xuat hien o day, mot lan duy nhat (Req 6.9).
#[derive(Debug)]
pub struct CreatedShareLink {
    pub token: String,
    pub link: ShareLink,
}

/// Ket qua giai ma token hop le.
#[derive(Debug)]
pub struct ResolvedShareLink {
    pub link: ShareLink,
    pub kind: ShareableKind,
    pub access: ShareAccess,
}

pub struct ShareLinkService;

impl ShareLinkService {
    /// Tao Share_Link (Req 6.1). Goi sau khi da kiem tra `can_manage`.
    pub async fn create(
        created_by: i64,
        kind: ShareableKind,
        shareable_id: i64,
        role: &str,
        expires_at: Option<Timestamp>,
        block_download: bool,
    ) -> Result<CreatedShareLink, CreateError> {
        if access_for(role, block_download).is_none() {
            return Err(CreateError::InvalidRole);
        }
        let now: Timestamp = laravel::now().into();
        if expires_at.is_some_and(|expires| expires <= now) {
            return Err(CreateError::ExpiryInPast);
        }
        if !Self::target_alive(kind, shareable_id).await? {
            return Err(CreateError::TargetNotFound);
        }
        let token = generate_token()?;
        let token_hash = hash_token(&token);
        db::table("share_links")
            .insert(values! {
                token_hash: token_hash.clone(),
                shareable_type: kind.as_str().to_string(),
                shareable_id: shareable_id,
                role: role.to_string(),
                expires_at: expires_at,
                block_download: block_download,
                created_by: created_by,
                revoked_at: None::<Timestamp>,
                created_at: now,
                updated_at: now,
            })
            .await?;
        let link = ShareLink::query()
            .filter(ShareLink::token_hash.eq(token_hash.as_str()))
            .first()
            .await?
            .ok_or_else(|| laravel::Error::msg("Không tạo được mã chia sẻ."))?;
        Ok(CreatedShareLink { token, link })
    }

    /// Giai ma token: `None` neu khong ton tai, het han, da thu hoi, role la,
    /// hoac dich da bi xoa (Req 6.2, 6.3, 6.5). Moi ly do tra cung ket qua.
    pub async fn resolve(token: &str) -> laravel::Result<Option<ResolvedShareLink>> {
        let token_hash = hash_token(token);
        let Some(link) = ShareLink::query()
            .filter(ShareLink::token_hash.eq(token_hash.as_str()))
            .first()
            .await?
        else {
            return Ok(None);
        };
        let now: Timestamp = laravel::now().into();
        if !is_active(link.expires_at, link.revoked_at, now) {
            return Ok(None);
        }
        let (Some(kind), Some(access)) = (
            ShareableKind::parse(&link.shareable_type),
            access_for(&link.role, link.block_download),
        ) else {
            return Ok(None);
        };
        if !Self::target_alive(kind, link.shareable_id).await? {
            return Ok(None);
        }
        Ok(Some(ResolvedShareLink { link, kind, access }))
    }

    /// Liet ke moi Share_Link con hieu luc cua mot muc (Req 6.6), moi nhat
    /// truoc. Token tho khong con (chi co hash): handler tra `id` + cac
    /// truong con lai.
    pub async fn list_active(kind: ShareableKind, shareable_id: i64) -> laravel::Result<Vec<ShareLink>> {
        let now: Timestamp = laravel::now().into();
        let rows = ShareLink::query()
            .filter(ShareLink::shareable_type.eq(kind.as_str()) & ShareLink::shareable_id.eq(shareable_id))
            .order_by(ShareLink::id)
            .get()
            .await?;
        let mut active: Vec<ShareLink> = rows
            .into_iter()
            .filter(|link| is_active(link.expires_at, link.revoked_at, now))
            .collect();
        active.reverse();
        Ok(active)
    }

    /// Co it nhat mot Share_Link con hieu luc tren muc nay (Req 6.13).
    pub async fn has_active(kind: ShareableKind, shareable_id: i64) -> laravel::Result<bool> {
        Ok(!Self::list_active(kind, shareable_id).await?.is_empty())
    }

    pub async fn find(id: i64) -> laravel::Result<Option<ShareLink>> {
        ShareLink::query().filter(ShareLink::id.eq(id)).first().await
    }

    /// Thu hoi (Req 6.5): mot chieu, idempotent (giu `revoked_at` dau tien).
    /// Tra `false` neu id khong ton tai.
    pub async fn revoke(id: i64) -> laravel::Result<bool> {
        let Some(link) = Self::find(id).await? else {
            return Ok(false);
        };
        if link.revoked_at.is_none() {
            let now: Timestamp = laravel::now().into();
            db::table("share_links")
                .filter(col("id").eq(id) & col("revoked_at").is_null())
                .update(values! { revoked_at: now, updated_at: now })
                .await?;
        }
        Ok(true)
    }

    async fn target_alive(kind: ShareableKind, id: i64) -> laravel::Result<bool> {
        Ok(match kind {
            ShareableKind::File => File::find_alive(id).await?.is_some(),
            ShareableKind::Folder => Folder::find_alive(id).await?.is_some(),
        })
    }

    /// Chu so huu hoac admin cua folder (Req 6.7): admin toan cuc, chu file
    /// (voi file), hoac role `Folder.{id}.admin` tren folder (voi file thi la
    /// folder cha).
    pub async fn can_manage(user_id: i64, kind: ShareableKind, shareable_id: i64) -> laravel::Result<bool> {
        if permissions::has_role(user_id, "admin").await? {
            return Ok(true);
        }
        let folder_id = match kind {
            ShareableKind::Folder => shareable_id,
            ShareableKind::File => {
                let Some(file) = File::find_with_trashed(shareable_id).await? else {
                    return Ok(false);
                };
                if file.user_id == user_id {
                    return Ok(true);
                }
                file.folder_id
            }
        };
        permissions::has_role(user_id, &format!("Folder.{folder_id}.admin")).await
    }
}

/// Quyen hieu luc cua user tren file (Req 6.8): neu user co bat ky quyen
/// cap file (`File.{id}.{create|read|update|delete}`) thi dung bo quyen do;
/// nguoc lai ap quyen role cua folder cha.
pub async fn file_permissions(user_id: i64, file: &File) -> laravel::Result<FolderPermissions> {
    if permissions::has_role(user_id, "admin").await? {
        return Ok(FolderPermissions::all_true());
    }
    let file_level = FolderPermissions {
        create: permissions::has_permission(user_id, &format!("File.{}.create", file.id)).await?,
        read: permissions::has_permission(user_id, &format!("File.{}.read", file.id)).await?,
        update: permissions::has_permission(user_id, &format!("File.{}.update", file.id)).await?,
        delete: permissions::has_permission(user_id, &format!("File.{}.delete", file.id)).await?,
    };
    if file_level.create || file_level.read || file_level.update || file_level.delete {
        return Ok(file_level);
    }
    permissions::folder_permissions(user_id, file.folder_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_32_bytes_and_hash_is_sha256_hex() {
        use base64::Engine;
        let token = generate_token().unwrap();
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&token).unwrap();
        assert_eq!(raw.len(), TOKEN_BYTES);
        assert_ne!(token, generate_token().unwrap());
        let hash = hash_token(&token);
        assert_eq!(hash.len(), 64);
        assert_ne!(hash, token);
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn role_and_download_rules() {
        let v = access_for("viewer", false).unwrap();
        assert!(v.read && !v.update && !v.create && !v.delete && v.download);
        let e = access_for("editor", true).unwrap();
        assert!(e.read && e.update && e.create && !e.download);
        assert!(access_for("admin", false).is_none());
    }

    #[test]
    fn active_requires_not_revoked_and_not_expired() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let past = Timestamp::from_second(now.as_second() - 10).unwrap();
        let future = Timestamp::from_second(now.as_second() + 10).unwrap();
        assert!(is_active(None, None, now));
        assert!(is_active(Some(future), None, now));
        assert!(!is_active(Some(past), None, now));
        assert!(!is_active(None, Some(past), now));
    }
}
