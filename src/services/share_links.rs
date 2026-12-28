//! Share_Link (Req 6): token ngau nhien 32 byte, chi luu SHA-256 hex cua token
//! (Req 6.9), het han, thu hoi, kiem tra role va co chan download, cung viec
//! fallback quyen file -> folder cha (Req 6.8).
//!
//! `/view/{base64}` signed URL khong thuoc module nay va khong bi thay doi
//! (Req 6.10).
use std::collections::HashMap;

use laravel::db::{self, col, values};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::{File, Folder, ShareLink};
use crate::services::permissions::{self, FolderPermissions};

/// So byte entropy cua token (Req 6.1: toi thieu 32).
pub const TOKEN_BYTES: usize = 32;

pub const ROLE_VIEWER: &str = "viewer";
pub const ROLE_EDITOR: &str = "editor";

/// Link vua bi thu hoi boi `ShareLinkService::revoke_many`.
pub struct RevokedLink {
    pub id: u64,
    pub shareable_type: String,
    pub shareable_id: u64,
}

/// `None` khi muc da bi xoa han, hoac khong nam trong drive nao.
#[derive(Default)]
pub struct LinkPlace {
    pub item_name: Option<String>,
    pub drive_name: Option<String>,
    pub item_trashed: bool,
}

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
        created_by: u64,
        kind: ShareableKind,
        shareable_id: u64,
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
    pub async fn list_active(kind: ShareableKind, shareable_id: u64) -> laravel::Result<Vec<ShareLink>> {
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
    pub async fn has_active(kind: ShareableKind, shareable_id: u64) -> laravel::Result<bool> {
        Ok(!Self::list_active(kind, shareable_id).await?.is_empty())
    }

    pub async fn find(id: u64) -> laravel::Result<Option<ShareLink>> {
        ShareLink::query().filter(ShareLink::id.eq(id)).first().await
    }

    /// Thu hoi (Req 6.5): mot chieu, idempotent (giu `revoked_at` dau tien).
    /// Tra `false` neu id khong ton tai.
    pub async fn revoke(id: u64) -> laravel::Result<bool> {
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

    /// Cap nhat role / ngay het han / chan download cua mot Share_Link (dung cho
    /// OCS `PUT shares/{id}`). `expires_at` giu `Some(None)` de xoa het han;
    /// role va ngay het han moi duoc kiem tra nhu `create`. Tra `None` khi id
    /// khong ton tai.
    pub async fn update(
        id: u64,
        role: Option<&str>,
        expires_at: Option<Option<Timestamp>>,
        block_download: Option<bool>,
    ) -> Result<Option<ShareLink>, CreateError> {
        let Some(link) = Self::find(id).await? else {
            return Ok(None);
        };
        if let Some(role) = role
            && access_for(role, link.block_download).is_none()
        {
            return Err(CreateError::InvalidRole);
        }
        if let Some(Some(expires)) = expires_at
            && expires <= Timestamp::from(laravel::now())
        {
            return Err(CreateError::ExpiryInPast);
        }
        let now: Timestamp = laravel::now().into();
        if let Some(role) = role {
            db::table("share_links")
                .filter(col("id").eq(id))
                .update(values! { role: role.to_string(), updated_at: now })
                .await?;
        }
        if let Some(expires) = expires_at {
            db::table("share_links")
                .filter(col("id").eq(id))
                .update(values! { expires_at: expires, updated_at: now })
                .await?;
        }
        if let Some(block) = block_download {
            db::table("share_links")
                .filter(col("id").eq(id))
                .update(values! { block_download: block, updated_at: now })
                .await?;
        }
        Ok(Self::find(id).await?)
    }

    /// Thu hoi nhieu link trong mot cau lenh; chi tra cac link vua chuyen sang da thu hoi, nen hai
    /// yeu cau dong thoi khong cung bao thu hoi mot link. Trong transaction de mat ket noi thi bao
    /// loi, khong chay lai lan hai roi tra rong.
    pub async fn revoke_many(ids: &[u64]) -> laravel::Result<Vec<RevokedLink>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.to_vec();
        let now: Timestamp = laravel::now().into();
        let rows = db::transaction(async |_tx| {
            db::query!(
                "UPDATE share_links SET revoked_at = {now}, updated_at = {now} \
                 WHERE id IN ({...ids}) AND revoked_at IS NULL \
                 RETURNING id, shareable_type, shareable_id"
            )
            .update_returning_all()
            .await
        })
        .await?;
        rows.iter()
            .map(|row| {
                Ok(RevokedLink {
                    id: row.try_get("id")?,
                    shareable_type: row.try_get("shareable_type")?,
                    shareable_id: row.try_get("shareable_id")?,
                })
            })
            .collect()
    }

    /// Ten muc duoc chia se va drive chua no, theo id link. Mot truy van cho ca trang danh sach.
    pub async fn places(ids: &[u64]) -> laravel::Result<HashMap<u64, LinkPlace>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids = ids.to_vec();
        db::query!(
            "WITH RECURSIVE item AS ( \
               SELECT s.id AS link_id, COALESCE(d.name, f.name) AS name, COALESCE(d.id, f.folder_id) AS folder_id, \
                 COALESCE(d.deleted_at, f.deleted_at) IS NOT NULL AS trashed \
               FROM share_links s \
               LEFT JOIN folders d ON s.shareable_type = 'folder' AND d.id = s.shareable_id \
               LEFT JOIN files f ON s.shareable_type = 'file' AND f.id = s.shareable_id \
               WHERE s.id IN ({...ids})), \
             up(link_id, folder_id) AS ( \
               SELECT link_id, folder_id FROM item \
               UNION SELECT up.link_id, p.folder_id FROM up JOIN folders p ON p.id = up.folder_id) \
             SELECT item.link_id, item.name AS item_name, item.trashed, \
               (SELECT MIN(sd.name) FROM up JOIN shared_drives sd ON sd.root_folder_id = up.folder_id \
                WHERE up.link_id = item.link_id) AS drive_name \
             FROM item"
        )
        .select()
        .await?
        .iter()
        .map(|row| {
            let place = LinkPlace {
                item_name: row.try_get("item_name")?,
                drive_name: row.try_get("drive_name")?,
                item_trashed: row.try_get("trashed")?,
            };
            Ok((row.try_get("link_id")?, place))
        })
        .collect()
    }

    async fn target_alive(kind: ShareableKind, id: u64) -> laravel::Result<bool> {
        Ok(match kind {
            ShareableKind::File => File::find_alive(id).await?.is_some(),
            ShareableKind::Folder => Folder::find_alive(id).await?.is_some(),
        })
    }

    /// Chu so huu hoac admin cua folder (Req 6.7): admin toan cuc, chu file
    /// (voi file), hoac role `Folder.{id}.admin` tren folder (voi file thi la
    /// folder cha).
    pub async fn can_manage(user_id: u64, kind: ShareableKind, shareable_id: u64) -> laravel::Result<bool> {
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
pub async fn file_permissions(user_id: u64, file: &File) -> laravel::Result<FolderPermissions> {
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
