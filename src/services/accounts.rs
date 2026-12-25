//! Account changes shared by the admin and the manager handlers.
use laravel::auth::RememberToken;
use laravel::db::{self, col, values};
use laravel::time::Timestamp;

use crate::models::User;
use crate::services::activity_log::{ACTION_USER_LOCKED, ACTION_USER_UNLOCKED, ActivityLogService, SUBJECT_TYPE_USER};
use crate::services::jwt;

pub struct AccountService;

impl AccountService {
    /// Revokes refresh tokens, "remember me" and sessions. Call it inside the transaction of the
    /// change that requires it. An access token already issued stays valid until it expires,
    /// unless the account is locked (`JwtAuth` re-reads the user).
    pub async fn end_sessions(user_id: u64) -> laravel::Result<()> {
        jwt::revoke_all_user_refresh_tokens(user_id).await?;
        db::table("users")
            .filter(col("id").eq(user_id))
            .update(values! { remember_token: None::<RememberToken> })
            .await?;
        db::table("sessions")
            .filter(col("user_id").eq(user_id))
            .delete()
            .await?;
        Ok(())
    }

    /// Locks or unlocks `target` and logs it; does nothing when it already is in that state.
    pub async fn set_locked(actor_id: u64, target: &User, locked: bool) -> laravel::Result<()> {
        if target.is_disabled() == locked {
            return Ok(());
        }
        let user_id = target.id;
        let now: Timestamp = laravel::now().into();
        let disabled_at: Option<Timestamp> = locked.then_some(now);
        db::transaction(async |_tx| {
            db::table("users")
                .filter(col("id").eq(user_id))
                .update(values! { disabled_at: disabled_at, updated_at: now })
                .await?;
            if locked {
                Self::end_sessions(user_id).await?;
            }
            Ok(())
        })
        .await?;
        let action = if locked {
            ACTION_USER_LOCKED
        } else {
            ACTION_USER_UNLOCKED
        };
        ActivityLogService::record_subject(Some(actor_id), action, SUBJECT_TYPE_USER, user_id, None).await;
        Ok(())
    }
}
