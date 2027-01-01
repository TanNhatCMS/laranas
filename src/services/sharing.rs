//! Luật chia sẻ thư mục và tệp cho từng người: ai được chia sẻ, đổi được quyền của ai, và ghi nhật ký
//! mỗi lần đổi. Web và lớp Nextcloud cùng đi qua đây; quan hệ nằm ở `services::access_grants`.

use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{File, Folder, User};
use crate::services::access_grants::{self, Inherited, Member, Object, Relation};
use crate::services::activity_log::{
    ACTION_ACCESS_RESTRICTED, ACTION_SHARE_REVOKED, ACTION_SHARED, ActivityLogService,
};
use crate::services::quota::QuotaService;
use crate::services::share_links::ShareableKind;
use crate::services::shared_drives::SharedDriveService;

#[expect(
    clippy::large_enum_variant,
    reason = "Chỉ giữ thoáng qua trong một request, như `dav::paths::Target`"
)]
#[derive(Debug, Clone)]
pub enum Target {
    Folder(Folder),
    File(File),
}

impl Target {
    pub async fn find(kind: ShareableKind, id: u64) -> laravel::Result<Option<Self>> {
        Ok(match kind {
            ShareableKind::Folder => Folder::find_alive(id).await?.map(Self::Folder),
            ShareableKind::File => File::find_alive(id).await?.map(Self::File),
        })
    }

    pub fn object(&self) -> Object {
        match self {
            Self::Folder(folder) => Object::Folder(folder.id),
            Self::File(file) => Object::File(file.id),
        }
    }

    pub fn kind(&self) -> ShareableKind {
        match self {
            Self::Folder(_) => ShareableKind::Folder,
            Self::File(_) => ShareableKind::File,
        }
    }

    pub fn id(&self) -> u64 {
        match self {
            Self::Folder(folder) => folder.id,
            Self::File(file) => file.id,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Folder(folder) => folder.name.clone(),
            Self::File(file) => file.name.clone().unwrap_or_default(),
        }
    }

    pub async fn members(&self) -> laravel::Result<Vec<Member>> {
        match self {
            Self::Folder(folder) => access_grants::folder_members(folder.id).await,
            Self::File(file) => access_grants::file_members(file).await,
        }
    }

    /// Mục nằm trong drive dùng chung, hoặc là thư mục chứa gốc của một drive.
    pub async fn touches_drive(&self) -> laravel::Result<bool> {
        let folder_id = match self {
            Self::Folder(folder) => folder.id,
            Self::File(file) => file.folder_id,
        };
        if QuotaService::drive_for_folder(folder_id).await?.is_some() {
            return Ok(true);
        }
        match self {
            Self::Folder(folder) => SharedDriveService::tree_holds_drive_root(folder.id).await,
            Self::File(_) => Ok(false),
        }
    }
}

/// Lý do một thay đổi bị từ chối.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    OwnAccess,
    NotManager,
    OtherAdmin,
    DriveMembers,
    FileAdmin,
    ExpiryInPast,
    AlreadyInherited { relation: Relation },
    InheritedOnly,
    NotMember,
    NothingToRestrict,
}

impl Denied {
    pub fn status(&self) -> u16 {
        match self {
            Self::NotManager | Self::OtherAdmin | Self::DriveMembers => 403,
            _ => 400,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::OwnAccess => "Không thể đổi quyền của chính mình.".to_string(),
            Self::NotManager => "Bạn không quản lý mục này.".to_string(),
            Self::OtherAdmin => "Chỉ quản trị viên đổi được quyền của một quản trị thư mục.".to_string(),
            Self::DriveMembers => "Thành viên của drive dùng chung do quản trị viên quản lý.".to_string(),
            Self::FileAdmin => "Tệp chỉ chia sẻ được với quyền xem hoặc chỉnh sửa.".to_string(),
            Self::ExpiryInPast => "Thời điểm hết hạn phải ở tương lai.".to_string(),
            Self::AlreadyInherited { relation } => format!(
                "Người này đã có quyền {} kế thừa từ thư mục cha.",
                relation_label(*relation)
            ),
            Self::InheritedOnly => {
                "Quyền này được kế thừa từ thư mục cha. Hãy gỡ ở thư mục cha, hoặc bật giới hạn truy cập cho thư mục này."
                    .to_string()
            }
            Self::NotMember => "Người này chưa được chia sẻ mục này.".to_string(),
            Self::NothingToRestrict => {
                "Thư mục ở cấp cao nhất không kế thừa quyền từ đâu nên không cần giới hạn.".to_string()
            }
        }
    }
}

fn relation_label(relation: Relation) -> &'static str {
    match relation {
        Relation::Viewer => "xem",
        Relation::Editor => "chỉnh sửa",
        Relation::Admin => "quản trị",
    }
}

/// Lỗi hệ thống ở ngoài, từ chối theo luật ở trong.
pub type Checked<T> = laravel::Result<Result<T, Denied>>;

/// Admin toàn cục; admin của thư mục; với tệp thì thêm chủ tệp, khi họ còn vào được tệp.
pub async fn may_share(user: &User, target: &Target) -> laravel::Result<bool> {
    if user.has_role("admin").await? {
        return Ok(true);
    }
    match target {
        Target::Folder(folder) => {
            Ok(access_grants::folder_relation(user.id, folder.id).await? == Some(Relation::Admin))
        }
        Target::File(file) => {
            if access_grants::folder_relation(user.id, file.folder_id).await? == Some(Relation::Admin) {
                return Ok(true);
            }
            Ok(file.user_id == user.id && access_grants::file_relation(user.id, file).await?.is_some())
        }
    }
}

/// Drive dùng chung: người quản lý mà thêm được tài khoản có sẵn thì đặt lại được mật khẩu của tài
/// khoản đó (xem `TeamScope::account_access`), nên thành viên trong drive chỉ admin đổi được.
pub async fn check_assign(actor: &User, target: &Target, member: &User) -> Checked<()> {
    if member.id == actor.id {
        return Ok(Err(Denied::OwnAccess));
    }
    if actor.has_role("admin").await? {
        return Ok(Ok(()));
    }
    if !may_share(actor, target).await? {
        return Ok(Err(Denied::NotManager));
    }
    let held = match target {
        Target::Folder(folder) => access_grants::folder_relation(member.id, folder.id).await?,
        Target::File(file) => access_grants::file_relation(member.id, file).await?,
    };
    // Người tạo thư mục con là admin của nó; không cho họ gỡ chủ thư mục cha ra khỏi đó.
    if held == Some(Relation::Admin) {
        return Ok(Err(Denied::OtherAdmin));
    }
    if target.touches_drive().await? {
        return Ok(Err(Denied::DriveMembers));
    }
    Ok(Ok(()))
}

/// Chia sẻ mục cho `member`, hoặc đổi quan hệ và hạn đang có.
pub async fn grant(
    actor: &User,
    target: &Target,
    member: &User,
    relation: Relation,
    expires_at: Option<Timestamp>,
) -> Checked<()> {
    if let Err(denied) = check_assign(actor, target, member).await? {
        return Ok(Err(denied));
    }
    if matches!(target, Target::File(_)) && relation == Relation::Admin {
        return Ok(Err(Denied::FileAdmin));
    }
    if expires_at.is_some_and(|at| at <= Timestamp::from(laravel::now())) {
        return Ok(Err(Denied::ExpiryInPast));
    }
    let (inherited, direct) = standing(target, member.id).await?;
    if let Some(from) = inherited
        && from.relation >= relation
    {
        return Ok(Err(Denied::AlreadyInherited {
            relation: from.relation,
        }));
    }
    match target {
        Target::Folder(folder) => {
            access_grants::replace(folder.id, member.id, relation, Some(actor.id), expires_at).await?;
        }
        Target::File(file) => {
            access_grants::set(Object::File(file.id), member.id, relation, Some(actor.id), expires_at).await?;
        }
    }
    let properties = json!({
        "user_id": member.id,
        "user_name": member.name,
        "old": direct.map(Relation::as_str),
        "new": relation.as_str(),
        "expires_at": expires_at,
    });
    ActivityLogService::record(
        Some(actor.id),
        ACTION_SHARED,
        target.kind(),
        target.id(),
        Some(properties),
    )
    .await;
    Ok(Ok(()))
}

/// Gỡ quyền cấp thẳng. Với thư mục, gỡ luôn quyền cấp riêng ở mọi mục bên dưới để người đó ra hẳn.
pub async fn revoke(actor: &User, target: &Target, member: &User) -> Checked<()> {
    if let Err(denied) = check_assign(actor, target, member).await? {
        return Ok(Err(denied));
    }
    let (inherited, direct) = standing(target, member.id).await?;
    let Some(direct) = direct else {
        return Ok(Err(if inherited.is_some() {
            Denied::InheritedOnly
        } else {
            Denied::NotMember
        }));
    };
    match target {
        Target::Folder(folder) => access_grants::revoke_tree(folder.id, member.id, None).await?,
        Target::File(file) => access_grants::revoke(Object::File(file.id), member.id).await?,
    }
    let properties = json!({
        "user_id": member.id,
        "user_name": member.name,
        "old": direct.as_str(),
        "new": null,
    });
    ActivityLogService::record(
        Some(actor.id),
        ACTION_SHARE_REVOKED,
        target.kind(),
        target.id(),
        Some(properties),
    )
    .await;
    Ok(Ok(()))
}

/// Bật hoặc tắt "Giới hạn truy cập" của thư mục.
pub async fn restrict(actor: &User, folder: &Folder, restricted: bool) -> Checked<()> {
    if !may_share(actor, &Target::Folder(folder.clone())).await? {
        return Ok(Err(Denied::NotManager));
    }
    if !inherits(folder).await? {
        return Ok(Err(Denied::NothingToRestrict));
    }
    if folder.is_restricted == restricted {
        return Ok(Ok(()));
    }
    access_grants::set_restricted(folder.id, restricted).await?;
    let properties = json!({ "old": folder.is_restricted, "new": restricted });
    ActivityLogService::record_folder(actor, ACTION_ACCESS_RESTRICTED, folder.id, Some(properties)).await;
    Ok(Ok(()))
}

/// Thư mục có cha truyền quyền xuống (Home thì không truyền).
pub async fn inherits(folder: &Folder) -> laravel::Result<bool> {
    Ok(match folder.folder_id {
        Some(parent) => Folder::find_with_trashed(parent)
            .await?
            .is_some_and(|parent| parent.folder_id.is_some()),
        None => false,
    })
}

/// Quyền kế thừa và quan hệ cấp thẳng của một người trên mục.
async fn standing(target: &Target, user_id: u64) -> laravel::Result<(Option<Inherited>, Option<Relation>)> {
    let member = target
        .members()
        .await?
        .into_iter()
        .find(|member| member.user.id == user_id);
    Ok(match member {
        Some(member) => (member.inherited_from, member.direct.map(|grant| grant.relation)),
        None => (None, None),
    })
}
