use async_trait::async_trait;
use std::sync::Arc;
use validator::Validate;

use crate::common::error::AppError;
use crate::modules::masters::company_profile::dto::{
    CompanyProfileResponse, UpdateCompanyProfileRequest,
};
use crate::modules::masters::company_profile::repository::{
    CompanyProfileRepository, ResolvedCompanyProfileUpdate,
};

#[derive(Validate)]
struct EmailFormatCheck {
    #[validate(email)]
    email: String,
}

fn validate_optional_field(
    value: Option<String>,
    max_len: usize,
    label: &str,
) -> Result<String, AppError> {
    let trimmed = value.unwrap_or_default().trim().to_string();
    if trimmed.chars().count() > max_len {
        return Err(AppError::BadRequest(format!(
            "{label} maksimal {max_len} karakter."
        )));
    }
    Ok(trimmed)
}

#[async_trait]
pub trait CompanyProfileService: Send + Sync {
    async fn get_profile(&self) -> Result<CompanyProfileResponse, AppError>;
    async fn update_profile(
        &self,
        req: UpdateCompanyProfileRequest,
        actor: &str,
    ) -> Result<CompanyProfileResponse, AppError>;
}

pub struct CompanyProfileServiceImpl {
    repo: Arc<dyn CompanyProfileRepository>,
}

impl CompanyProfileServiceImpl {
    pub fn new(repo: Arc<dyn CompanyProfileRepository>) -> Self {
        Self { repo }
    }
}

#[async_trait]
impl CompanyProfileService for CompanyProfileServiceImpl {
    async fn get_profile(&self) -> Result<CompanyProfileResponse, AppError> {
        self.repo.get_profile().await
    }

    async fn update_profile(
        &self,
        req: UpdateCompanyProfileRequest,
        actor: &str,
    ) -> Result<CompanyProfileResponse, AppError> {
        let business_name = req.business_name.trim().to_string();
        if business_name.is_empty() || business_name.chars().count() > 150 {
            return Err(AppError::BadRequest(
                "Nama usaha wajib diisi (maksimal 150 karakter).".to_string(),
            ));
        }

        let owner_name = validate_optional_field(req.owner_name, 150, "Nama pemilik")?;
        let tagline = validate_optional_field(req.tagline, 200, "Tagline usaha")?;
        let address = validate_optional_field(req.address, 500, "Alamat usaha")?;
        let phone = validate_optional_field(req.phone, 50, "Nomor telepon / WA")?;
        let email = validate_optional_field(req.email, 100, "Email usaha")?.to_lowercase();
        if !email.is_empty()
            && (EmailFormatCheck {
                email: email.clone(),
            })
            .validate()
            .is_err()
        {
            return Err(AppError::BadRequest(
                "Format alamat email usaha tidak valid.".to_string(),
            ));
        }

        let nib = validate_optional_field(req.nib, 50, "Nomor NIB")?;
        let npwp = validate_optional_field(req.npwp, 50, "Nomor NPWP")?;
        let bank_name = validate_optional_field(req.bank_name, 100, "Nama bank")?;
        let bank_account_number =
            validate_optional_field(req.bank_account_number, 50, "Nomor rekening bank")?;
        let bank_account_holder =
            validate_optional_field(req.bank_account_holder, 150, "Atas nama rekening")?;
        let invoice_footer_note =
            validate_optional_field(req.invoice_footer_note, 500, "Catatan kaki invoice")?;

        let resolved = ResolvedCompanyProfileUpdate {
            business_name,
            owner_name,
            tagline,
            address,
            phone,
            email,
            nib,
            npwp,
            bank_name,
            bank_account_number,
            bank_account_holder,
            invoice_footer_note,
        };

        self.repo.upsert_profile(&resolved, actor).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use std::sync::Mutex;

    struct InMemoryCompanyRepo {
        profile: Mutex<CompanyProfileResponse>,
    }

    impl InMemoryCompanyRepo {
        fn new() -> Self {
            let now = Utc::now();
            Self {
                profile: Mutex::new(CompanyProfileResponse {
                    id: "company_default".into(),
                    business_name: "AgriTech Smart Farm".into(),
                    owner_name: "".into(),
                    tagline: "Precision Aeroponic & Hydroponic Produce".into(),
                    address: "".into(),
                    phone: "".into(),
                    email: "".into(),
                    nib: "".into(),
                    npwp: "".into(),
                    bank_name: "".into(),
                    bank_account_number: "".into(),
                    bank_account_holder: "".into(),
                    invoice_footer_note: "Terima kasih.".into(),
                    created_at: now,
                    created_by: "system".into(),
                    modify_at: now,
                    modify_by: "system".into(),
                }),
            }
        }
    }

    #[async_trait]
    impl CompanyProfileRepository for InMemoryCompanyRepo {
        async fn get_profile(&self) -> Result<CompanyProfileResponse, AppError> {
            Ok(self.profile.lock().unwrap().clone())
        }

        async fn upsert_profile(
            &self,
            input: &ResolvedCompanyProfileUpdate,
            actor: &str,
        ) -> Result<CompanyProfileResponse, AppError> {
            let mut guard = self.profile.lock().unwrap();
            guard.business_name = input.business_name.clone();
            guard.owner_name = input.owner_name.clone();
            guard.tagline = input.tagline.clone();
            guard.address = input.address.clone();
            guard.phone = input.phone.clone();
            guard.email = input.email.clone();
            guard.nib = input.nib.clone();
            guard.npwp = input.npwp.clone();
            guard.bank_name = input.bank_name.clone();
            guard.bank_account_number = input.bank_account_number.clone();
            guard.bank_account_holder = input.bank_account_holder.clone();
            guard.invoice_footer_note = input.invoice_footer_note.clone();
            guard.modify_at = Utc::now();
            guard.modify_by = actor.to_string();
            Ok(guard.clone())
        }
    }

    fn base_req(business_name: &str, email: Option<&str>) -> UpdateCompanyProfileRequest {
        UpdateCompanyProfileRequest {
            business_name: business_name.to_string(),
            owner_name: Some("Ardi Pratama".into()),
            tagline: Some("Smart Aeroponics".into()),
            address: Some("Lembang, Bandung Barat".into()),
            phone: Some("08123456789".into()),
            email: email.map(|e| e.to_string()),
            nib: Some("".into()),
            npwp: Some("".into()),
            bank_name: Some("Bank BCA".into()),
            bank_account_number: Some("1234567890".into()),
            bank_account_holder: Some("Ardi Pratama".into()),
            invoice_footer_note: Some("Terima kasih".into()),
        }
    }

    #[tokio::test]
    async fn test_company_profile_validation_and_optional_email() {
        let repo = Arc::new(InMemoryCompanyRepo::new());
        let service = CompanyProfileServiceImpl::new(repo);

        // 1. Blank / whitespace business_name -> 400
        let err = service.update_profile(base_req("   ", None), "admin").await;
        assert!(matches!(err, Err(AppError::BadRequest(_))));

        // 2. business_name > 150 chars -> 400
        let long_name = "A".repeat(151);
        let err = service
            .update_profile(base_req(&long_name, None), "admin")
            .await;
        assert!(matches!(err, Err(AppError::BadRequest(_))));

        // 3. Optional email Some("") and None both accepted & normalized to ""
        let res_empty = service
            .update_profile(base_req("Kebun Hijau", Some("")), "admin")
            .await
            .expect("empty email string must be accepted");
        assert_eq!(res_empty.email, "");

        let res_none = service
            .update_profile(base_req("Kebun Hijau", None), "admin")
            .await
            .expect("None email must be accepted");
        assert_eq!(res_none.email, "");

        // 4. Invalid non-empty email -> 400
        let err = service
            .update_profile(base_req("Kebun Hijau", Some("invalid-email")), "admin")
            .await;
        assert!(matches!(err, Err(AppError::BadRequest(_))));

        // 5. Valid email with spaces & uppercase -> accepted, trimmed, lowercased
        let res_valid = service
            .update_profile(
                base_req("  Kebun Hijau Nusantara  ", Some("  HI@AgriTech.ID ")),
                "admin",
            )
            .await
            .expect("valid email must be accepted");
        assert_eq!(res_valid.business_name, "Kebun Hijau Nusantara");
        assert_eq!(res_valid.email, "hi@agritech.id");
    }
}
