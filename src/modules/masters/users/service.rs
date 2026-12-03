use async_trait::async_trait;
use chrono::Utc;
use std::sync::Arc;
use uuid::Uuid;
use validator::Validate;

use crate::common::error::AppError;
use crate::modules::auth::dto::UserEntity;
use crate::modules::user::dto::{
    ChangePasswordRequest, CreateUserRequest, UpdateProfileRequest, UpdateUserRequest,
    UserItemResponse, UserProfileResponse,
};
use crate::modules::user::repository::UserRepository;

pub fn resolve_updated_password_hash(
    existing_hash: &str,
    new_password: Option<&str>,
) -> Result<String, AppError> {
    match new_password {
        None => Ok(existing_hash.to_string()),
        Some(p) if p.trim().is_empty() => Ok(existing_hash.to_string()),
        Some(p) => {
            let trimmed = p.trim();
            if trimmed.len() < 6 {
                return Err(AppError::BadRequest(
                    "Password must be at least 6 characters".to_string(),
                ));
            }
            bcrypt::hash(trimmed, 12)
                .map_err(|e| AppError::Internal(format!("Failed to hash password: {e}")))
        }
    }
}

fn map_item_to_profile(item: UserItemResponse) -> UserProfileResponse {
    UserProfileResponse {
        user_id: item.id,
        name: item.name,
        email: item.email,
        username: item.username,
        role_id: item.role_id,
        role_name: item.role_name,
        is_active: item.is_active,
        created_at: item.created_at,
        modify_at: item.modify_at,
    }
}

#[async_trait]
pub trait UserService: Send + Sync {
    async fn get_profile(&self, user_id: &str) -> Result<UserProfileResponse, AppError>;
    async fn update_profile(
        &self,
        user_id: &str,
        req: UpdateProfileRequest,
        actor: &str,
    ) -> Result<UserProfileResponse, AppError>;
    async fn change_password(
        &self,
        user_id: &str,
        req: ChangePasswordRequest,
        actor: &str,
    ) -> Result<(), AppError>;
    async fn get_users(&self) -> Result<Vec<UserItemResponse>, AppError>;
    async fn get_user_by_id(&self, id: &str) -> Result<UserItemResponse, AppError>;
    async fn create_user(
        &self,
        req: CreateUserRequest,
        actor: &str,
    ) -> Result<UserItemResponse, AppError>;
    async fn update_user(
        &self,
        id: &str,
        req: UpdateUserRequest,
        actor: &str,
    ) -> Result<UserItemResponse, AppError>;
    async fn delete_user(&self, target_id: &str, actor_id: &str) -> Result<(), AppError>;
}

pub struct UserServiceImpl {
    repo: Arc<dyn UserRepository>,
}

impl UserServiceImpl {
    pub fn new(repo: Arc<dyn UserRepository>) -> Self {
        Self { repo }
    }
}

#[async_trait]
impl UserService for UserServiceImpl {
    async fn get_profile(&self, user_id: &str) -> Result<UserProfileResponse, AppError> {
        let user = self
            .repo
            .find_user_item_by_id(user_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Akun pengguna tidak ditemukan.".to_string()))?;

        Ok(map_item_to_profile(user))
    }

    async fn update_profile(
        &self,
        user_id: &str,
        req: UpdateProfileRequest,
        actor: &str,
    ) -> Result<UserProfileResponse, AppError> {
        let sanitized = UpdateProfileRequest {
            name: req.name.trim().to_string(),
            email: req.email.trim().to_lowercase(),
        };
        sanitized.validate()?;

        if self
            .repo
            .find_by_email_excluding(&sanitized.email, user_id)
            .await?
            .is_some()
        {
            return Err(AppError::Conflict(
                "Alamat email tersebut sudah digunakan oleh akun lain.".to_string(),
            ));
        }

        let updated = self
            .repo
            .update_own_profile(user_id, &sanitized.name, &sanitized.email, actor)
            .await?
            .ok_or_else(|| AppError::NotFound("Akun pengguna tidak ditemukan.".to_string()))?;

        Ok(map_item_to_profile(updated))
    }

    async fn change_password(
        &self,
        user_id: &str,
        req: ChangePasswordRequest,
        actor: &str,
    ) -> Result<(), AppError> {
        req.validate()?;

        let new_pw = req.new_password.trim();
        let confirm_pw = req.confirm_password.trim();
        if new_pw.len() < 6 || new_pw.len() > 128 {
            return Err(AppError::BadRequest(
                "Password baru minimal 6 karakter dan maksimal 128 karakter.".to_string(),
            ));
        }

        if new_pw != confirm_pw {
            return Err(AppError::BadRequest(
                "Konfirmasi password baru tidak cocok.".to_string(),
            ));
        }

        let user = self
            .repo
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Akun pengguna tidak ditemukan.".to_string()))?;

        let current_pw_owned = req.current_password.clone();
        let stored_hash = user.password.clone();
        let is_valid = tokio::task::spawn_blocking(move || {
            bcrypt::verify(&current_pw_owned, &stored_hash).unwrap_or(false)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Gagal memverifikasi password: {e}")))?;

        if !is_valid {
            return Err(AppError::BadRequest(
                "Password saat ini tidak sesuai.".to_string(),
            ));
        }

        if new_pw == req.current_password.trim() {
            return Err(AppError::BadRequest(
                "Password baru tidak boleh sama dengan password saat ini.".to_string(),
            ));
        }

        let new_pw_owned = new_pw.to_string();
        let new_hash = tokio::task::spawn_blocking(move || bcrypt::hash(new_pw_owned, 12))
            .await
            .map_err(|e| AppError::Internal(format!("Gagal mengenkripsi password baru: {e}")))?
            .map_err(|e| AppError::Internal(format!("Gagal mengenkripsi password baru: {e}")))?;

        let updated = self
            .repo
            .update_own_password(user_id, &new_hash, actor)
            .await?;

        if !updated {
            return Err(AppError::NotFound(
                "Akun pengguna tidak ditemukan.".to_string(),
            ));
        }

        Ok(())
    }

    async fn get_users(&self) -> Result<Vec<UserItemResponse>, AppError> {
        self.repo.find_all_users().await
    }

    async fn get_user_by_id(&self, id: &str) -> Result<UserItemResponse, AppError> {
        self.repo
            .find_user_item_by_id(id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("User with ID '{id}' not found")))
    }

    async fn create_user(
        &self,
        mut req: CreateUserRequest,
        actor: &str,
    ) -> Result<UserItemResponse, AppError> {
        req.validate()?;
        req.username = crate::common::validation::validate_username(&req.username)?;

        if !self.repo.role_exists(&req.role_id).await? {
            return Err(AppError::BadRequest(format!(
                "Role with ID '{}' not found",
                req.role_id
            )));
        }

        if self
            .repo
            .find_by_username_or_email_excluding(&req.username, &req.email, None)
            .await?
            .is_some()
        {
            return Err(AppError::Conflict(
                "Username or email is already taken by another account".to_string(),
            ));
        }

        let password_hash = bcrypt::hash(req.password.trim(), 12)
            .map_err(|e| AppError::Internal(format!("Failed to hash password: {e}")))?;

        let now = Utc::now();
        let user_id = format!("usr_{}", Uuid::new_v4());

        let entity = UserEntity {
            id: user_id.clone(),
            name: req.name.clone(),
            email: req.email.clone(),
            username: req.username.clone(),
            password: password_hash,
            role_id: req.role_id.clone(),
            is_active: req.is_active.unwrap_or(true),
            created_at: now,
            created_by: Some(actor.to_string()),
            modify_at: now,
            modify_by: Some(actor.to_string()),
        };

        let created = self.repo.create_user(&entity).await?;
        let role_name = self
            .repo
            .get_role_name(&created.role_id)
            .await?
            .unwrap_or_else(|| "UNKNOWN".to_string());

        Ok(UserItemResponse {
            id: created.id,
            name: created.name,
            email: created.email,
            username: created.username,
            role_id: created.role_id,
            role_name,
            is_active: created.is_active,
            created_at: created.created_at,
            created_by: created.created_by,
            modify_at: created.modify_at,
            modify_by: created.modify_by,
        })
    }

    async fn update_user(
        &self,
        id: &str,
        mut req: UpdateUserRequest,
        actor: &str,
    ) -> Result<UserItemResponse, AppError> {
        req.validate()?;
        req.username = crate::common::validation::validate_username(&req.username)?;

        let existing = self
            .repo
            .find_by_id(id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("User with ID '{id}' not found")))?;

        let is_protected_superadmin = existing.username.trim().eq_ignore_ascii_case("admin")
            || existing.username.trim().eq_ignore_ascii_case("ardi");
        if is_protected_superadmin && req.is_active == Some(false) {
            return Err(AppError::BadRequest(
                "Superadmin account cannot be deactivated".to_string(),
            ));
        }

        if !self.repo.role_exists(&req.role_id).await? {
            return Err(AppError::BadRequest(format!(
                "Role with ID '{}' not found",
                req.role_id
            )));
        }

        if self
            .repo
            .find_by_username_or_email_excluding(&req.username, &req.email, Some(id))
            .await?
            .is_some()
        {
            return Err(AppError::Conflict(
                "Username or email is already taken by another account".to_string(),
            ));
        }

        let password_hash =
            resolve_updated_password_hash(&existing.password, req.password.as_deref())?;

        let now = Utc::now();
        let entity = UserEntity {
            id: id.to_string(),
            name: req.name,
            email: req.email,
            username: req.username,
            password: password_hash,
            role_id: req.role_id,
            is_active: req.is_active.unwrap_or(existing.is_active),
            created_at: existing.created_at,
            created_by: existing.created_by,
            modify_at: now,
            modify_by: Some(actor.to_string()),
        };

        let updated = self.repo.update_user(&entity).await?;
        let role_name = self
            .repo
            .get_role_name(&updated.role_id)
            .await?
            .unwrap_or_else(|| "UNKNOWN".to_string());

        Ok(UserItemResponse {
            id: updated.id,
            name: updated.name,
            email: updated.email,
            username: updated.username,
            role_id: updated.role_id,
            role_name,
            is_active: updated.is_active,
            created_at: updated.created_at,
            created_by: updated.created_by,
            modify_at: updated.modify_at,
            modify_by: updated.modify_by,
        })
    }

    async fn delete_user(&self, target_id: &str, actor_id: &str) -> Result<(), AppError> {
        if target_id == actor_id {
            return Err(AppError::BadRequest(
                "Cannot delete your own active account".to_string(),
            ));
        }

        let target_user =
            self.repo.find_by_id(target_id).await?.ok_or_else(|| {
                AppError::NotFound(format!("User with ID '{target_id}' not found"))
            })?;

        let is_protected_superadmin = target_user.username.trim().eq_ignore_ascii_case("admin")
            || target_user.username.trim().eq_ignore_ascii_case("ardi");
        if is_protected_superadmin {
            return Err(AppError::BadRequest(
                "Superadmin account is protected and cannot be deleted".to_string(),
            ));
        }

        self.repo.delete_user(target_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct InMemoryUserRepo {
        users: Mutex<Vec<UserEntity>>,
    }

    impl InMemoryUserRepo {
        fn new(users: Vec<UserEntity>) -> Self {
            Self {
                users: Mutex::new(users),
            }
        }
    }

    #[async_trait]
    impl UserRepository for InMemoryUserRepo {
        async fn find_by_id(&self, id: &str) -> Result<Option<UserEntity>, AppError> {
            let guard = self.users.lock().unwrap();
            Ok(guard.iter().find(|u| u.id == id).cloned())
        }

        async fn find_all_users(&self) -> Result<Vec<UserItemResponse>, AppError> {
            Ok(vec![])
        }

        async fn find_user_item_by_id(
            &self,
            id: &str,
        ) -> Result<Option<UserItemResponse>, AppError> {
            let guard = self.users.lock().unwrap();
            Ok(guard.iter().find(|u| u.id == id).map(|u| UserItemResponse {
                id: u.id.clone(),
                name: u.name.clone(),
                email: u.email.clone(),
                username: u.username.clone(),
                role_id: u.role_id.clone(),
                role_name: "OPERATOR".to_string(),
                is_active: u.is_active,
                created_at: u.created_at,
                created_by: u.created_by.clone(),
                modify_at: u.modify_at,
                modify_by: u.modify_by.clone(),
            }))
        }

        async fn find_by_username_or_email_excluding(
            &self,
            _u: &str,
            _e: &str,
            _ex: Option<&str>,
        ) -> Result<Option<UserEntity>, AppError> {
            Ok(None)
        }

        async fn find_by_email_excluding(
            &self,
            email: &str,
            exclude_id: &str,
        ) -> Result<Option<UserEntity>, AppError> {
            let guard = self.users.lock().unwrap();
            Ok(guard
                .iter()
                .find(|u| u.id != exclude_id && u.email.eq_ignore_ascii_case(email))
                .cloned())
        }

        async fn update_own_profile(
            &self,
            user_id: &str,
            name: &str,
            email: &str,
            actor: &str,
        ) -> Result<Option<UserItemResponse>, AppError> {
            let mut guard = self.users.lock().unwrap();
            if let Some(u) = guard.iter_mut().find(|u| u.id == user_id) {
                u.name = name.to_string();
                u.email = email.to_string();
                u.modify_at = Utc::now();
                u.modify_by = Some(actor.to_string());
                return Ok(Some(UserItemResponse {
                    id: u.id.clone(),
                    name: u.name.clone(),
                    email: u.email.clone(),
                    username: u.username.clone(),
                    role_id: u.role_id.clone(),
                    role_name: "OPERATOR".to_string(),
                    is_active: u.is_active,
                    created_at: u.created_at,
                    created_by: u.created_by.clone(),
                    modify_at: u.modify_at,
                    modify_by: u.modify_by.clone(),
                }));
            }
            Ok(None)
        }

        async fn update_own_password(
            &self,
            user_id: &str,
            password_hash: &str,
            actor: &str,
        ) -> Result<bool, AppError> {
            let mut guard = self.users.lock().unwrap();
            if let Some(u) = guard.iter_mut().find(|u| u.id == user_id) {
                u.password = password_hash.to_string();
                u.modify_at = Utc::now();
                u.modify_by = Some(actor.to_string());
                return Ok(true);
            }
            Ok(false)
        }

        async fn create_user(&self, _u: &UserEntity) -> Result<UserEntity, AppError> {
            unreachable!()
        }

        async fn update_user(&self, _u: &UserEntity) -> Result<UserEntity, AppError> {
            unreachable!()
        }

        async fn delete_user(&self, _id: &str) -> Result<(), AppError> {
            Ok(())
        }

        async fn role_exists(&self, _role_id: &str) -> Result<bool, AppError> {
            Ok(true)
        }

        async fn get_role_name(&self, _role_id: &str) -> Result<Option<String>, AppError> {
            Ok(Some("ADMINISTRATOR".to_string()))
        }
    }

    #[test]
    fn test_change_password_request_debug_redacts_secrets() {
        let req = ChangePasswordRequest {
            current_password: "OldSecretPassword!".to_string(),
            new_password: "NewSecretPassword!".to_string(),
            confirm_password: "NewSecretPassword!".to_string(),
        };
        let debug_str = format!("{req:?}");
        assert!(!debug_str.contains("OldSecretPassword!"));
        assert!(!debug_str.contains("NewSecretPassword!"));
        assert!(debug_str.contains("[REDACTED]"));
    }

    #[test]
    fn test_conditional_password_update_formula() {
        let old_hash = "$2b$12$oldhashedpasswordvalue1234567890";

        // Kasus 1: None -> keep old hash
        assert_eq!(
            resolve_updated_password_hash(old_hash, None).unwrap(),
            old_hash
        );

        // Kasus 2: Empty string or spaces -> keep old hash
        assert_eq!(
            resolve_updated_password_hash(old_hash, Some("")).unwrap(),
            old_hash
        );
        assert_eq!(
            resolve_updated_password_hash(old_hash, Some("   ")).unwrap(),
            old_hash
        );

        // Kasus 3: Password too short (< 6) -> Bad Request
        assert!(matches!(
            resolve_updated_password_hash(old_hash, Some("12345")),
            Err(AppError::BadRequest(_))
        ));

        // Kasus 4: Password valid (>= 6) -> valid new hash
        let new_hash = resolve_updated_password_hash(old_hash, Some("NewSecretPassword123!"))
            .expect("Hashing valid password should succeed");
        assert_ne!(new_hash, old_hash);
        assert!(bcrypt::verify("NewSecretPassword123!", &new_hash).unwrap());
    }

    #[tokio::test]
    async fn test_self_deletion_and_superadmin_guard() {
        let now = Utc::now();
        let repo = Arc::new(InMemoryUserRepo::new(vec![
            UserEntity {
                id: "admin-user".to_string(),
                name: "Admin".to_string(),
                email: "admin@test.com".to_string(),
                username: "admin".to_string(),
                password: "hash".to_string(),
                role_id: "role-1".to_string(),
                is_active: true,
                created_at: now,
                created_by: None,
                modify_at: now,
                modify_by: None,
            },
            UserEntity {
                id: "user-1".to_string(),
                name: "User 1".to_string(),
                email: "user1@test.com".to_string(),
                username: "user1".to_string(),
                password: "hash".to_string(),
                role_id: "role-1".to_string(),
                is_active: true,
                created_at: now,
                created_by: None,
                modify_at: now,
                modify_by: None,
            },
        ]));
        let service = UserServiceImpl::new(repo);

        // Self deletion must be rejected
        let res_self = service.delete_user("user-1", "user-1").await;
        assert!(
            matches!(res_self, Err(AppError::BadRequest(msg)) if msg.contains("Cannot delete your own"))
        );

        // Superadmin deletion must be rejected even by another admin
        let res_superadmin = service.delete_user("admin-user", "admin-2").await;
        assert!(
            matches!(res_superadmin, Err(AppError::BadRequest(msg)) if msg.contains("Superadmin account is protected"))
        );
    }

    #[tokio::test]
    async fn test_update_profile_validation_and_conflict() {
        let now = Utc::now();
        let repo = Arc::new(InMemoryUserRepo::new(vec![
            UserEntity {
                id: "usr_1".to_string(),
                name: "Operator Satu".to_string(),
                email: "operator1@agritech.id".to_string(),
                username: "operator1".to_string(),
                password: "hash".to_string(),
                role_id: "rol_op".to_string(),
                is_active: true,
                created_at: now,
                created_by: Some("system".to_string()),
                modify_at: now,
                modify_by: Some("system".to_string()),
            },
            UserEntity {
                id: "usr_2".to_string(),
                name: "Operator Dua".to_string(),
                email: "other@agritech.id".to_string(),
                username: "operator2".to_string(),
                password: "hash".to_string(),
                role_id: "rol_op".to_string(),
                is_active: true,
                created_at: now,
                created_by: Some("system".to_string()),
                modify_at: now,
                modify_by: Some("system".to_string()),
            },
        ]));
        let service = UserServiceImpl::new(repo);

        // 1. Blank / whitespace-only name rejected (400)
        let res = service
            .update_profile(
                "usr_1",
                UpdateProfileRequest {
                    name: "   ".to_string(),
                    email: "operator1@agritech.id".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(_))));

        // 2. Invalid email format rejected (400)
        let res = service
            .update_profile(
                "usr_1",
                UpdateProfileRequest {
                    name: "Operator Valid".to_string(),
                    email: "not-an-email".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(_))));

        // 3. Duplicate email of another account (case-insensitive) rejected (409)
        let res = service
            .update_profile(
                "usr_1",
                UpdateProfileRequest {
                    name: "Operator Valid".to_string(),
                    email: "OTHER@AgriTech.id".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::Conflict(_))));

        // 4. Re-saving own email with different casing + trimming name succeeds
        let updated = service
            .update_profile(
                "usr_1",
                UpdateProfileRequest {
                    name: "  Operator Baru  ".to_string(),
                    email: "  OPERATOR1@AgriTech.ID ".to_string(),
                },
                "operator1",
            )
            .await
            .expect("Updating own profile should succeed");
        assert_eq!(updated.name, "Operator Baru");
        assert_eq!(updated.email, "operator1@agritech.id");
        assert_eq!(updated.role_name, "OPERATOR");
    }

    #[tokio::test]
    async fn test_change_password_security_invariants() {
        let now = Utc::now();
        let initial_hash = bcrypt::hash("OldPassword123!", 4).unwrap();
        let repo = Arc::new(InMemoryUserRepo::new(vec![UserEntity {
            id: "usr_1".to_string(),
            name: "Operator Satu".to_string(),
            email: "operator1@agritech.id".to_string(),
            username: "operator1".to_string(),
            password: initial_hash,
            role_id: "rol_op".to_string(),
            is_active: true,
            created_at: now,
            created_by: Some("system".to_string()),
            modify_at: now,
            modify_by: Some("system".to_string()),
        }]));
        let service = UserServiceImpl::new(repo.clone());

        // 1. Mismatched confirm_password -> 400
        let res = service
            .change_password(
                "usr_1",
                ChangePasswordRequest {
                    current_password: "OldPassword123!".to_string(),
                    new_password: "NewPassword456!".to_string(),
                    confirm_password: "DifferentPassword!".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(m)) if m.contains("tidak cocok")));

        // 2. Whitespace-only new_password -> 400
        let res = service
            .change_password(
                "usr_1",
                ChangePasswordRequest {
                    current_password: "OldPassword123!".to_string(),
                    new_password: "      ".to_string(),
                    confirm_password: "      ".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(_))));

        // 3. Wrong current_password -> 400
        let res = service
            .change_password(
                "usr_1",
                ChangePasswordRequest {
                    current_password: "WrongOldPassword!".to_string(),
                    new_password: "NewPassword456!".to_string(),
                    confirm_password: "NewPassword456!".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(m)) if m.contains("tidak sesuai")));

        // 4. Reusing same password -> 400
        let res = service
            .change_password(
                "usr_1",
                ChangePasswordRequest {
                    current_password: "OldPassword123!".to_string(),
                    new_password: "OldPassword123!".to_string(),
                    confirm_password: "OldPassword123!".to_string(),
                },
                "operator1",
            )
            .await;
        assert!(matches!(res, Err(AppError::BadRequest(m)) if m.contains("tidak boleh sama")));

        // 5. Valid change -> new password verifies, old password fails
        service
            .change_password(
                "usr_1",
                ChangePasswordRequest {
                    current_password: "OldPassword123!".to_string(),
                    new_password: "NewPassword456!".to_string(),
                    confirm_password: "NewPassword456!".to_string(),
                },
                "operator1",
            )
            .await
            .expect("Valid password change should succeed");

        let saved_user = repo.find_by_id("usr_1").await.unwrap().unwrap();
        assert!(bcrypt::verify("NewPassword456!", &saved_user.password).unwrap());
        assert!(!bcrypt::verify("OldPassword123!", &saved_user.password).unwrap());
    }
}
