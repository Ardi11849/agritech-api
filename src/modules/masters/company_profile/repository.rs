use async_trait::async_trait;
use sqlx::PgPool;

use crate::common::error::AppError;
use crate::modules::masters::company_profile::dto::CompanyProfileResponse;

pub const DEFAULT_COMPANY_PROFILE_ID: &str = "company_default";

#[derive(Debug, Clone)]
pub struct ResolvedCompanyProfileUpdate {
    pub business_name: String,
    pub owner_name: String,
    pub tagline: String,
    pub address: String,
    pub phone: String,
    pub email: String,
    pub nib: String,
    pub npwp: String,
    pub bank_name: String,
    pub bank_account_number: String,
    pub bank_account_holder: String,
    pub invoice_footer_note: String,
}

#[async_trait]
pub trait CompanyProfileRepository: Send + Sync {
    async fn get_profile(&self) -> Result<CompanyProfileResponse, AppError>;
    async fn upsert_profile(
        &self,
        input: &ResolvedCompanyProfileUpdate,
        actor: &str,
    ) -> Result<CompanyProfileResponse, AppError>;
}

pub struct PgCompanyProfileRepository {
    pool: PgPool,
}

impl PgCompanyProfileRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl CompanyProfileRepository for PgCompanyProfileRepository {
    async fn get_profile(&self) -> Result<CompanyProfileResponse, AppError> {
        let existing = sqlx::query_as::<_, CompanyProfileResponse>(
            r#"
            SELECT
                id, business_name, owner_name, tagline, address, phone, email,
                nib, npwp, bank_name, bank_account_number, bank_account_holder,
                invoice_footer_note, created_at, created_by, modify_at, modify_by
            FROM company_profiles
            ORDER BY (id = $1) DESC, created_at ASC
            LIMIT 1
            "#,
        )
        .bind(DEFAULT_COMPANY_PROFILE_ID)
        .fetch_optional(&self.pool)
        .await?;

        if let Some(profile) = existing {
            return Ok(profile);
        }

        // Self-healing fallback jika baris default belum ada
        let inserted = sqlx::query_as::<_, CompanyProfileResponse>(
            r#"
            INSERT INTO company_profiles (id, business_name, created_by, modify_by)
            VALUES ($1, 'AgriTech Smart Farm', 'system', 'system')
            ON CONFLICT (id) DO UPDATE SET id = EXCLUDED.id
            RETURNING
                id, business_name, owner_name, tagline, address, phone, email,
                nib, npwp, bank_name, bank_account_number, bank_account_holder,
                invoice_footer_note, created_at, created_by, modify_at, modify_by
            "#,
        )
        .bind(DEFAULT_COMPANY_PROFILE_ID)
        .fetch_one(&self.pool)
        .await?;

        Ok(inserted)
    }

    async fn upsert_profile(
        &self,
        input: &ResolvedCompanyProfileUpdate,
        actor: &str,
    ) -> Result<CompanyProfileResponse, AppError> {
        let updated = sqlx::query_as::<_, CompanyProfileResponse>(
            r#"
            INSERT INTO company_profiles (
                id, business_name, owner_name, tagline, address, phone, email,
                nib, npwp, bank_name, bank_account_number, bank_account_holder,
                invoice_footer_note, created_by, modify_by
            ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12,
                $13, $14, $14
            )
            ON CONFLICT (id) DO UPDATE SET
                business_name = EXCLUDED.business_name,
                owner_name = EXCLUDED.owner_name,
                tagline = EXCLUDED.tagline,
                address = EXCLUDED.address,
                phone = EXCLUDED.phone,
                email = EXCLUDED.email,
                nib = EXCLUDED.nib,
                npwp = EXCLUDED.npwp,
                bank_name = EXCLUDED.bank_name,
                bank_account_number = EXCLUDED.bank_account_number,
                bank_account_holder = EXCLUDED.bank_account_holder,
                invoice_footer_note = EXCLUDED.invoice_footer_note,
                modify_at = CURRENT_TIMESTAMP,
                modify_by = EXCLUDED.modify_by
            RETURNING
                id, business_name, owner_name, tagline, address, phone, email,
                nib, npwp, bank_name, bank_account_number, bank_account_holder,
                invoice_footer_note, created_at, created_by, modify_at, modify_by
            "#,
        )
        .bind(DEFAULT_COMPANY_PROFILE_ID)
        .bind(&input.business_name)
        .bind(&input.owner_name)
        .bind(&input.tagline)
        .bind(&input.address)
        .bind(&input.phone)
        .bind(&input.email)
        .bind(&input.nib)
        .bind(&input.npwp)
        .bind(&input.bank_name)
        .bind(&input.bank_account_number)
        .bind(&input.bank_account_holder)
        .bind(&input.invoice_footer_note)
        .bind(actor)
        .fetch_one(&self.pool)
        .await?;

        Ok(updated)
    }
}
