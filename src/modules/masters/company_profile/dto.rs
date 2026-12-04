use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow, ToSchema)]
pub struct CompanyProfileResponse {
    pub id: String,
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
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub modify_at: DateTime<Utc>,
    pub modify_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateCompanyProfileRequest {
    pub business_name: String,
    pub owner_name: Option<String>,
    pub tagline: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub nib: Option<String>,
    pub npwp: Option<String>,
    pub bank_name: Option<String>,
    pub bank_account_number: Option<String>,
    pub bank_account_holder: Option<String>,
    pub invoice_footer_note: Option<String>,
}
