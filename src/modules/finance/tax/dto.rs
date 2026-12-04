use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub enum TaxStatus {
    Unpaid,
    Paid,
}

impl fmt::Display for TaxStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaxStatus::Unpaid => write!(f, "Unpaid"),
            TaxStatus::Paid => write!(f, "Paid"),
        }
    }
}

impl FromStr for TaxStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "paid" => Ok(TaxStatus::Paid),
            "unpaid" => Ok(TaxStatus::Unpaid),
            _ => Err(format!("Unknown tax status: {s}")),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub enum TaxpayerType {
    /// WP Orang Pribadi — PTKP Omzet Tahunan (default Rp 500.000.000 — UU HPP & PP 55/2022)
    Individual,
    /// WP Badan Usaha (CV / PT / Koperasi / Firma — tanpa batas Rp 500 Juta)
    Corporate,
}

impl fmt::Display for TaxpayerType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaxpayerType::Individual => write!(f, "Individual"),
            TaxpayerType::Corporate => write!(f, "Corporate"),
        }
    }
}

impl FromStr for TaxpayerType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "individual" => Ok(TaxpayerType::Individual),
            "corporate" => Ok(TaxpayerType::Corporate),
            _ => Err(format!("Unknown taxpayer type: {s}")),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub enum TaxAlertStatus {
    #[serde(rename = "PAID")]
    Paid,
    #[serde(rename = "EXEMPT")]
    Exempt,
    #[serde(rename = "NORMAL")]
    Normal,
    #[serde(rename = "WARNING_H7")]
    WarningH7,
    #[serde(rename = "OVERDUE")]
    Overdue,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TaxSettingsDto {
    pub id: String,
    pub scheme_name: String,
    pub rate: Decimal,
    pub rate_percent: Decimal,
    pub taxpayer_type: TaxpayerType,
    pub tax_free_threshold: Decimal,
    pub description: String,
    pub modify_at: DateTime<Utc>,
    pub modify_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TaxCurrentPeriodDto {
    pub report_id: Option<String>,
    pub period_month: i32,
    pub period_year: i32,
    pub total_revenue: Decimal,
    pub realized_sales_count: i64,
    pub tax_rate: Decimal,
    pub tax_rate_percent: Decimal,
    pub taxpayer_type: TaxpayerType,
    pub tax_free_threshold: Decimal,
    pub ytd_revenue_before_period: Decimal,
    pub ytd_cumulative_revenue: Decimal,
    pub taxable_revenue: Decimal,
    pub remaining_tax_free_quota: Decimal,
    pub threshold_usage_percent: Decimal,
    pub is_tax_exempt: bool,
    pub estimated_tax_amount: Decimal,
    pub status: TaxStatus,
    pub deadline_date: NaiveDate,
    pub days_remaining: i64,
    pub alert_status: TaxAlertStatus,
    pub payment_date: Option<DateTime<Utc>>,
    pub billing_code: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TaxReportItem {
    pub id: String,
    pub period_month: i32,
    pub period_year: i32,
    pub total_revenue: Decimal,
    pub tax_rate: Decimal,
    pub tax_rate_percent: Decimal,
    pub tax_amount: Decimal,
    pub status: TaxStatus,
    pub payment_date: Option<DateTime<Utc>>,
    pub billing_code: String,
    pub notes: String,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub modify_at: DateTime<Utc>,
    pub modify_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TaxDashboardData {
    pub settings: TaxSettingsDto,
    pub current_period: TaxCurrentPeriodDto,
    pub tax_history: Vec<TaxReportItem>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct TaxDashboardQuery {
    pub month: Option<i32>,
    pub year: Option<i32>,
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PayTaxRequest {
    pub period_month: i32,
    pub period_year: i32,
    pub payment_date: Option<DateTime<Utc>>,
    pub billing_code: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateTaxSettingsRequest {
    pub scheme_name: String,
    pub rate: Decimal,
    pub taxpayer_type: Option<TaxpayerType>,
    pub tax_free_threshold: Option<Decimal>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct TaxAnnualRecapQuery {
    /// Tahun pajak (2000..=2100). Default: tahun WIB saat ini.
    pub year: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TaxAnnualMonthRow {
    pub month: i32,
    pub month_name: String,
    pub realized_sales_count: i64,
    pub gross_revenue: Decimal,
    pub cumulative_ytd_revenue: Decimal,
    pub taxable_revenue: Decimal,
    pub tax_amount: Decimal,
    pub status: TaxStatus,
    pub is_tax_exempt: bool,
    pub billing_code: String,
    pub payment_date: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TaxAnnualTotals {
    pub total_sales_count: i64,
    pub total_gross_revenue: Decimal,
    pub total_taxable_revenue: Decimal,
    pub total_tax_payable: Decimal,
    pub total_tax_paid: Decimal,
    pub total_tax_unpaid: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct TaxAnnualRecapResponse {
    pub year: i32,
    pub taxpayer_type: TaxpayerType,
    pub scheme_name: String,
    pub tax_rate: Decimal,
    pub tax_rate_percent: Decimal,
    pub tax_free_threshold: Decimal,
    pub months: Vec<TaxAnnualMonthRow>,
    pub totals: TaxAnnualTotals,
}
