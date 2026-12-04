use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::sync::Arc;

use crate::common::error::AppError;
use crate::common::precision::round_to_two_decimals;
use crate::common::time::today_wib;
use crate::modules::finance::tax::dto::{
    PayTaxRequest, TaxAlertStatus, TaxAnnualMonthRow, TaxAnnualRecapQuery, TaxAnnualRecapResponse,
    TaxAnnualTotals, TaxCurrentPeriodDto, TaxDashboardData, TaxDashboardQuery, TaxReportItem,
    TaxSettingsDto, TaxStatus, TaxpayerType, UpdateTaxSettingsRequest,
};
use crate::modules::finance::tax::repository::{ResolvedTaxSettingsUpdate, TaxRepository};

/// Default batas bebas pajak omzet tahunan WP Orang Pribadi (Rp 500.000.000,00 — UU HPP & PP 55/2022)
pub const DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD: Decimal = Decimal::from_parts(
    (50_000_000_000_u64 & 0xFFFF_FFFF) as u32,
    (50_000_000_000_u64 >> 32) as u32,
    0,
    false,
    2,
);

/// Batas atas validasi NUMERIC(16, 2) = 99.999.999.999.999,99
pub const MAX_TAX_FREE_THRESHOLD: Decimal = Decimal::from_parts(
    (9_999_999_999_999_999_u64 & 0xFFFF_FFFF) as u32,
    (9_999_999_999_999_999_u64 >> 32) as u32,
    0,
    false,
    2,
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxPeriodCalculation {
    pub effective_threshold: Decimal,
    pub ytd_revenue_before_period: Decimal,
    pub ytd_cumulative_revenue: Decimal,
    pub taxable_revenue: Decimal,
    pub estimated_tax_amount: Decimal,
    pub remaining_tax_free_quota: Decimal,
    pub threshold_usage_percent: Decimal,
    pub is_under_threshold_exempt: bool,
}

pub fn calculate_tax_amount(total_revenue: Decimal, rate: Decimal) -> Decimal {
    round_to_two_decimals(total_revenue * rate)
}

/// Menghitung omzet kumulatif YTD, Dasar Pengenaan Pajak (DPP) bulanan dengan algoritma crossover,
/// estimasi pajak terutang, sisa kuota bebas pajak, dan status pembebasan WP Orang Pribadi (UU HPP & PP 55/2022).
pub fn calculate_period_tax(
    ytd_revenue_before_period: Decimal,
    month_revenue: Decimal,
    taxpayer_type: TaxpayerType,
    tax_free_threshold: Decimal,
    tax_rate: Decimal,
) -> TaxPeriodCalculation {
    let r_prev = round_to_two_decimals(ytd_revenue_before_period.max(Decimal::ZERO));
    let r_month = round_to_two_decimals(month_revenue.max(Decimal::ZERO));
    let r_ytd = round_to_two_decimals(r_prev + r_month);

    let effective_threshold = match taxpayer_type {
        TaxpayerType::Individual => round_to_two_decimals(tax_free_threshold.max(Decimal::ZERO)),
        TaxpayerType::Corporate => Decimal::ZERO,
    };

    let q_before = (effective_threshold - r_prev).max(Decimal::ZERO);
    let taxable_revenue = round_to_two_decimals((r_month - q_before).max(Decimal::ZERO));
    let estimated_tax_amount = calculate_tax_amount(taxable_revenue, tax_rate);

    let remaining_tax_free_quota =
        round_to_two_decimals((effective_threshold - r_ytd).max(Decimal::ZERO));

    let hundred = Decimal::from(100);
    let threshold_usage_percent = if effective_threshold > Decimal::ZERO {
        round_to_two_decimals((r_ytd / effective_threshold) * hundred).min(hundred)
    } else {
        round_to_two_decimals(hundred)
    };

    let is_under_threshold_exempt = taxpayer_type == TaxpayerType::Individual
        && effective_threshold > Decimal::ZERO
        && r_ytd <= effective_threshold;

    TaxPeriodCalculation {
        effective_threshold,
        ytd_revenue_before_period: r_prev,
        ytd_cumulative_revenue: r_ytd,
        taxable_revenue,
        estimated_tax_amount,
        remaining_tax_free_quota,
        threshold_usage_percent,
        is_under_threshold_exempt,
    }
}

pub fn calculate_tax_deadline(month: i32, year: i32) -> Result<NaiveDate, AppError> {
    if !(1..=12).contains(&month) {
        return Err(AppError::BadRequest(
            "Bulan periode pajak harus berada di antara 1 dan 12".into(),
        ));
    }
    if !(2000..=2100).contains(&year) {
        return Err(AppError::BadRequest(
            "Tahun periode pajak harus berada di antara 2000 dan 2100".into(),
        ));
    }

    let deadline = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 15)
    } else {
        NaiveDate::from_ymd_opt(year, (month + 1) as u32, 15)
    };

    deadline
        .ok_or_else(|| AppError::Internal("Format tanggal jatuh tempo pajak tidak valid".into()))
}

pub fn evaluate_tax_alert(
    status: TaxStatus,
    taxpayer_type: TaxpayerType,
    is_under_threshold_exempt: bool,
    deadline_date: NaiveDate,
    today: NaiveDate,
) -> (i64, TaxAlertStatus) {
    let days_remaining = (deadline_date - today).num_days();

    let alert_status = match status {
        TaxStatus::Paid => TaxAlertStatus::Paid,
        TaxStatus::Unpaid => {
            if taxpayer_type == TaxpayerType::Individual && is_under_threshold_exempt {
                TaxAlertStatus::Exempt
            } else if days_remaining < 0 {
                TaxAlertStatus::Overdue
            } else if days_remaining <= 7 {
                TaxAlertStatus::WarningH7
            } else {
                TaxAlertStatus::Normal
            }
        }
    };

    (days_remaining, alert_status)
}

/// Nama bulan Bahasa Indonesia untuk rekapitulasi SPT tahunan (1..=12)
pub const MONTH_NAMES_ID: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

/// Menghitung rekapitulasi penuh 12 bulan (Januari..Desember) untuk lampiran SPT Tahunan UMKM
/// secara deterministik berbasis rust_decimal::Decimal dengan menjaga imutabilitas snapshot bulan Paid.
pub fn calculate_annual_tax_recap(
    year: i32,
    settings: &TaxSettingsDto,
    monthly_sales: &[(i32, Decimal, i64)],
    reports: &[TaxReportItem],
) -> TaxAnnualRecapResponse {
    let sales_map: HashMap<i32, (Decimal, i64)> = monthly_sales
        .iter()
        .map(|(m, rev, cnt)| (*m, (*rev, *cnt)))
        .collect();
    let reports_map: HashMap<i32, &TaxReportItem> =
        reports.iter().map(|r| (r.period_month, r)).collect();

    let effective_threshold = match settings.taxpayer_type {
        TaxpayerType::Individual => {
            round_to_two_decimals(settings.tax_free_threshold.max(Decimal::ZERO))
        }
        TaxpayerType::Corporate => Decimal::ZERO,
    };

    let mut running_ytd = Decimal::ZERO;
    let mut months = Vec::with_capacity(12);
    let mut total_sales_count: i64 = 0;
    let mut total_gross_revenue = Decimal::ZERO;
    let mut total_taxable_revenue = Decimal::ZERO;
    let mut total_tax_payable = Decimal::ZERO;
    let mut total_tax_paid = Decimal::ZERO;
    let mut total_tax_unpaid = Decimal::ZERO;

    for (idx, month_name) in MONTH_NAMES_ID.iter().enumerate() {
        let month = (idx + 1) as i32;
        let (live_rev, sales_count) = sales_map.get(&month).copied().unwrap_or((Decimal::ZERO, 0));
        let existing_paid = reports_map
            .get(&month)
            .copied()
            .filter(|r| r.status == TaxStatus::Paid);

        let (
            gross_revenue,
            cumulative_ytd_revenue,
            taxable_revenue,
            tax_amount,
            status,
            is_tax_exempt,
            billing_code,
            payment_date,
        ) = if let Some(rep) = existing_paid {
            let gross = round_to_two_decimals(rep.total_revenue);
            let tax_amt = round_to_two_decimals(rep.tax_amount);
            let calc = calculate_period_tax(
                running_ytd,
                gross,
                settings.taxpayer_type,
                settings.tax_free_threshold,
                rep.tax_rate,
            );
            total_tax_paid = round_to_two_decimals(total_tax_paid + tax_amt);
            (
                gross,
                calc.ytd_cumulative_revenue,
                calc.taxable_revenue,
                tax_amt,
                TaxStatus::Paid,
                false,
                rep.billing_code.clone(),
                rep.payment_date,
            )
        } else {
            let gross = round_to_two_decimals(live_rev);
            let calc = calculate_period_tax(
                running_ytd,
                gross,
                settings.taxpayer_type,
                settings.tax_free_threshold,
                settings.rate,
            );
            total_tax_unpaid = round_to_two_decimals(total_tax_unpaid + calc.estimated_tax_amount);
            (
                gross,
                calc.ytd_cumulative_revenue,
                calc.taxable_revenue,
                calc.estimated_tax_amount,
                TaxStatus::Unpaid,
                calc.is_under_threshold_exempt,
                "".to_string(),
                None,
            )
        };

        running_ytd = cumulative_ytd_revenue;
        total_sales_count += sales_count;
        total_gross_revenue = round_to_two_decimals(total_gross_revenue + gross_revenue);
        total_taxable_revenue = round_to_two_decimals(total_taxable_revenue + taxable_revenue);
        total_tax_payable = round_to_two_decimals(total_tax_payable + tax_amount);

        months.push(TaxAnnualMonthRow {
            month,
            month_name: (*month_name).to_string(),
            realized_sales_count: sales_count,
            gross_revenue,
            cumulative_ytd_revenue,
            taxable_revenue,
            tax_amount,
            status,
            is_tax_exempt,
            billing_code,
            payment_date,
        });
    }

    TaxAnnualRecapResponse {
        year,
        taxpayer_type: settings.taxpayer_type,
        scheme_name: settings.scheme_name.clone(),
        tax_rate: settings.rate,
        tax_rate_percent: settings.rate_percent,
        tax_free_threshold: effective_threshold,
        months,
        totals: TaxAnnualTotals {
            total_sales_count,
            total_gross_revenue,
            total_taxable_revenue,
            total_tax_payable,
            total_tax_paid,
            total_tax_unpaid,
        },
    }
}

#[async_trait]
pub trait TaxService: Send + Sync {
    async fn get_dashboard(&self, query: &TaxDashboardQuery) -> Result<TaxDashboardData, AppError>;
    async fn get_annual_recap(
        &self,
        query: &TaxAnnualRecapQuery,
    ) -> Result<TaxAnnualRecapResponse, AppError>;
    async fn pay_tax(&self, req: PayTaxRequest, actor: &str) -> Result<TaxReportItem, AppError>;
    async fn update_settings(
        &self,
        req: UpdateTaxSettingsRequest,
        actor: &str,
    ) -> Result<TaxSettingsDto, AppError>;
    async fn delete_report(&self, id: &str) -> Result<(), AppError>;
}

pub struct TaxServiceImpl {
    repo: Arc<dyn TaxRepository>,
}

impl TaxServiceImpl {
    pub fn new(repo: Arc<dyn TaxRepository>) -> Self {
        Self { repo }
    }
}

#[async_trait]
impl TaxService for TaxServiceImpl {
    async fn get_dashboard(&self, query: &TaxDashboardQuery) -> Result<TaxDashboardData, AppError> {
        let today = query.date.unwrap_or_else(today_wib);
        let month = query.month.unwrap_or_else(|| today.month() as i32);
        let year = query.year.unwrap_or_else(|| today.year());

        let deadline_date = calculate_tax_deadline(month, year)?;
        let settings = self.repo.get_settings().await?;
        let (realized_revenue, sales_count) = self
            .repo
            .get_realized_revenue_for_period(month, year)
            .await?;
        let ytd_revenue_before_period =
            self.repo.get_ytd_revenue_before_period(month, year).await?;
        let existing_report = self.repo.get_report_by_period(month, year).await?;

        let (
            report_id,
            total_revenue,
            tax_rate,
            tax_rate_percent,
            estimated_tax_amount,
            status,
            payment_date,
            billing_code,
            notes,
            calc,
        ) = match existing_report {
            Some(rep) => {
                // Immutability snapshot: total_revenue, tax_rate, dan tax_amount yang sudah disetor tetap dipertahankan
                let calc = calculate_period_tax(
                    ytd_revenue_before_period,
                    rep.total_revenue,
                    settings.taxpayer_type,
                    settings.tax_free_threshold,
                    rep.tax_rate,
                );
                (
                    Some(rep.id),
                    rep.total_revenue,
                    rep.tax_rate,
                    rep.tax_rate_percent,
                    rep.tax_amount,
                    rep.status,
                    rep.payment_date,
                    rep.billing_code,
                    rep.notes,
                    calc,
                )
            }
            None => {
                let tax_rate = settings.rate;
                let tax_rate_percent = settings.rate_percent;
                let calc = calculate_period_tax(
                    ytd_revenue_before_period,
                    realized_revenue,
                    settings.taxpayer_type,
                    settings.tax_free_threshold,
                    tax_rate,
                );
                (
                    None,
                    realized_revenue,
                    tax_rate,
                    tax_rate_percent,
                    calc.estimated_tax_amount,
                    TaxStatus::Unpaid,
                    None,
                    "".to_string(),
                    "".to_string(),
                    calc,
                )
            }
        };

        let (days_remaining, alert_status) = evaluate_tax_alert(
            status,
            settings.taxpayer_type,
            calc.is_under_threshold_exempt,
            deadline_date,
            today,
        );
        let is_tax_exempt = alert_status == TaxAlertStatus::Exempt;

        let current_period = TaxCurrentPeriodDto {
            report_id,
            period_month: month,
            period_year: year,
            total_revenue,
            realized_sales_count: sales_count,
            tax_rate,
            tax_rate_percent,
            taxpayer_type: settings.taxpayer_type,
            tax_free_threshold: calc.effective_threshold,
            ytd_revenue_before_period: calc.ytd_revenue_before_period,
            ytd_cumulative_revenue: calc.ytd_cumulative_revenue,
            taxable_revenue: calc.taxable_revenue,
            remaining_tax_free_quota: calc.remaining_tax_free_quota,
            threshold_usage_percent: calc.threshold_usage_percent,
            is_tax_exempt,
            estimated_tax_amount,
            status,
            deadline_date,
            days_remaining,
            alert_status,
            payment_date,
            billing_code,
            notes,
        };

        let tax_history = self.repo.get_tax_history().await?;

        Ok(TaxDashboardData {
            settings,
            current_period,
            tax_history,
        })
    }

    async fn get_annual_recap(
        &self,
        query: &TaxAnnualRecapQuery,
    ) -> Result<TaxAnnualRecapResponse, AppError> {
        let year = query.year.unwrap_or_else(|| today_wib().year());
        if !(2000..=2100).contains(&year) {
            return Err(AppError::BadRequest(
                "Tahun periode pajak harus berada di antara 2000 dan 2100".into(),
            ));
        }

        let settings = self.repo.get_settings().await?;
        let monthly_sales = self
            .repo
            .get_monthly_realized_revenue_for_year(year)
            .await?;
        let reports = self.repo.get_reports_for_year(year).await?;

        Ok(calculate_annual_tax_recap(
            year,
            &settings,
            &monthly_sales,
            &reports,
        ))
    }

    async fn pay_tax(&self, req: PayTaxRequest, actor: &str) -> Result<TaxReportItem, AppError> {
        if !(1..=12).contains(&req.period_month) {
            return Err(AppError::BadRequest(
                "Bulan periode pajak harus berada di antara 1 dan 12".into(),
            ));
        }
        if !(2000..=2100).contains(&req.period_year) {
            return Err(AppError::BadRequest(
                "Tahun periode pajak harus berada di antara 2000 dan 2100".into(),
            ));
        }
        if req.billing_code.trim().is_empty() {
            return Err(AppError::BadRequest(
                "Kode billing / NTPN wajib diisi untuk pelunasan pajak".into(),
            ));
        }
        if req.billing_code.trim().len() > 50 {
            return Err(AppError::BadRequest(
                "Kode billing / NTPN maksimal 50 karakter".into(),
            ));
        }
        if let Some(notes) = &req.notes {
            if notes.len() > 500 {
                return Err(AppError::BadRequest(
                    "Catatan pembayaran pajak maksimal 500 karakter".into(),
                ));
            }
        }

        let mut req = req;
        req.billing_code = req.billing_code.trim().to_string();
        if let Some(notes) = req.notes {
            req.notes = Some(notes.trim().to_string());
        }

        let settings = self.repo.get_settings().await?;
        let (realized_revenue, _) = self
            .repo
            .get_realized_revenue_for_period(req.period_month, req.period_year)
            .await?;
        let ytd_revenue_before_period = self
            .repo
            .get_ytd_revenue_before_period(req.period_month, req.period_year)
            .await?;

        let calc = calculate_period_tax(
            ytd_revenue_before_period,
            realized_revenue,
            settings.taxpayer_type,
            settings.tax_free_threshold,
            settings.rate,
        );

        self.repo
            .upsert_payment(
                req,
                realized_revenue,
                settings.rate,
                calc.estimated_tax_amount,
                actor,
            )
            .await
    }

    async fn update_settings(
        &self,
        req: UpdateTaxSettingsRequest,
        actor: &str,
    ) -> Result<TaxSettingsDto, AppError> {
        let scheme = req.scheme_name.trim();
        if scheme.is_empty() {
            return Err(AppError::BadRequest(
                "Nama skema perpajakan wajib diisi".into(),
            ));
        }
        if scheme.len() > 150 {
            return Err(AppError::BadRequest(
                "Nama skema perpajakan maksimal 150 karakter".into(),
            ));
        }

        if req.rate < Decimal::ZERO || req.rate > Decimal::ONE {
            return Err(AppError::BadRequest(
                "Tarif pajak harus berada di antara 0.0000 dan 1.0000 (0% - 100%)".into(),
            ));
        }

        if let Some(desc) = &req.description {
            if desc.len() > 500 {
                return Err(AppError::BadRequest(
                    "Deskripsi pengaturan pajak maksimal 500 karakter".into(),
                ));
            }
        }

        if let Some(val) = req.tax_free_threshold {
            if val < Decimal::ZERO || val > MAX_TAX_FREE_THRESHOLD {
                return Err(AppError::BadRequest(
                    "Batas bebas pajak tahunan harus berada di antara 0.00 dan 99.999.999.999.999,99"
                        .into(),
                ));
            }
        }

        let current = self.repo.get_settings().await?;
        let resolved_type = req.taxpayer_type.unwrap_or(current.taxpayer_type);
        let resolved_threshold = match resolved_type {
            TaxpayerType::Corporate => Decimal::ZERO,
            TaxpayerType::Individual => match req.tax_free_threshold {
                Some(val) => round_to_two_decimals(val),
                None if current.taxpayer_type == TaxpayerType::Corporate => {
                    DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD
                }
                None => current.tax_free_threshold,
            },
        };

        let resolved = ResolvedTaxSettingsUpdate {
            scheme_name: scheme.to_string(),
            rate: req.rate.round_dp(4),
            taxpayer_type: resolved_type,
            tax_free_threshold: resolved_threshold,
            description: req.description.unwrap_or_default().trim().to_string(),
        };

        self.repo.update_settings(resolved, actor).await
    }

    async fn delete_report(&self, id: &str) -> Result<(), AppError> {
        self.repo.delete_report(id).await
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use chrono::Utc;
    use std::str::FromStr;
    use std::sync::Mutex;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn test_ac_1_1_individual_under_threshold_exempt() {
        // Individual, threshold = 500 Jt, R_prev = 0, R_month = 15.000
        let calc = calculate_period_tax(
            d("0.00"),
            d("15000.00"),
            TaxpayerType::Individual,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            d("0.0050"),
        );
        assert_eq!(calc.effective_threshold, d("500000000.00"));
        assert_eq!(calc.ytd_cumulative_revenue, d("15000.00"));
        assert_eq!(calc.taxable_revenue, d("0.00"));
        assert_eq!(calc.estimated_tax_amount, d("0.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("499985000.00"));
        assert_eq!(calc.threshold_usage_percent, d("0.00"));
        assert!(calc.is_under_threshold_exempt);

        // Even past deadline (date > 15th), status remains EXEMPT
        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let overdue_day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Individual,
            calc.is_under_threshold_exempt,
            deadline,
            overdue_day,
        );
        assert_eq!(alert, TaxAlertStatus::Exempt);
    }

    #[test]
    fn test_ac_1_2_individual_crossover_month() {
        // Individual, threshold = 500 Jt, R_prev = 480 Jt, R_month = 50 Jt -> DPP = 30 Jt, Tax = 150.000
        let calc = calculate_period_tax(
            d("480000000.00"),
            d("50000000.00"),
            TaxpayerType::Individual,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            d("0.0050"),
        );
        assert_eq!(calc.ytd_revenue_before_period, d("480000000.00"));
        assert_eq!(calc.ytd_cumulative_revenue, d("530000000.00"));
        assert_eq!(calc.taxable_revenue, d("30000000.00"));
        assert_eq!(calc.estimated_tax_amount, d("150000.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("0.00"));
        assert_eq!(calc.threshold_usage_percent, d("100.00"));
        assert!(!calc.is_under_threshold_exempt);

        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let normal_day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Individual,
            calc.is_under_threshold_exempt,
            deadline,
            normal_day,
        );
        assert_eq!(alert, TaxAlertStatus::Normal);
    }

    #[test]
    fn test_ac_1_3_individual_post_threshold() {
        // Individual, threshold = 500 Jt, R_prev = 530 Jt, R_month = 40 Jt -> DPP = 40 Jt, Tax = 200.000
        let calc = calculate_period_tax(
            d("530000000.00"),
            d("40000000.00"),
            TaxpayerType::Individual,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            d("0.0050"),
        );
        assert_eq!(calc.taxable_revenue, d("40000000.00"));
        assert_eq!(calc.estimated_tax_amount, d("200000.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("0.00"));
        assert_eq!(calc.threshold_usage_percent, d("100.00"));
        assert!(!calc.is_under_threshold_exempt);
    }

    #[test]
    fn test_ac_1_4_corporate_from_first_rupiah() {
        // Corporate, R_month = 15.000 -> DPP = 15.000, Tax = 75.00, alert != EXEMPT
        let calc = calculate_period_tax(
            d("0.00"),
            d("15000.00"),
            TaxpayerType::Corporate,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD, // Ignored for Corporate
            d("0.0050"),
        );
        assert_eq!(calc.effective_threshold, d("0.00"));
        assert_eq!(calc.taxable_revenue, d("15000.00"));
        assert_eq!(calc.estimated_tax_amount, d("75.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("0.00"));
        assert_eq!(calc.threshold_usage_percent, d("100.00"));
        assert!(!calc.is_under_threshold_exempt);

        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let h7_day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Corporate,
            calc.is_under_threshold_exempt,
            deadline,
            h7_day,
        );
        assert_eq!(alert, TaxAlertStatus::WarningH7);
    }

    #[test]
    fn test_edge_1_exact_500m_boundary_is_exempt() {
        // Individual, R_prev = 450 Jt, R_month = 50 Jt -> R_ytd = 500 Jt tepat -> EXEMPT
        let calc = calculate_period_tax(
            d("450000000.00"),
            d("50000000.00"),
            TaxpayerType::Individual,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            d("0.0050"),
        );
        assert_eq!(calc.ytd_cumulative_revenue, d("500000000.00"));
        assert_eq!(calc.taxable_revenue, d("0.00"));
        assert_eq!(calc.estimated_tax_amount, d("0.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("0.00"));
        assert_eq!(calc.threshold_usage_percent, d("100.00"));
        assert!(calc.is_under_threshold_exempt);

        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Individual,
            calc.is_under_threshold_exempt,
            deadline,
            NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
        );
        assert_eq!(alert, TaxAlertStatus::Exempt);
    }

    #[test]
    fn test_edge_2_post_threshold_zero_month_revenue_not_exempt() {
        // Individual, R_prev = 530 Jt, R_month = 0 -> taxable = 0, tax = 0, tapi is_under_threshold_exempt = false
        let calc = calculate_period_tax(
            d("530000000.00"),
            d("0.00"),
            TaxpayerType::Individual,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            d("0.0050"),
        );
        assert_eq!(calc.taxable_revenue, d("0.00"));
        assert_eq!(calc.estimated_tax_amount, d("0.00"));
        assert_eq!(calc.remaining_tax_free_quota, d("0.00"));
        assert_eq!(calc.threshold_usage_percent, d("100.00"));
        assert!(!calc.is_under_threshold_exempt);

        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Individual,
            calc.is_under_threshold_exempt,
            deadline,
            NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(),
        );
        assert_eq!(alert, TaxAlertStatus::Normal);
    }

    #[test]
    fn test_edge_3_paid_priority_over_exempt() {
        // Even if Individual & under threshold, PAID always takes precedence
        let deadline = calculate_tax_deadline(11, 2026).unwrap();
        let overdue_day = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Paid,
            TaxpayerType::Individual,
            true,
            deadline,
            overdue_day,
        );
        assert_eq!(alert, TaxAlertStatus::Paid);
    }

    #[test]
    fn test_tax_simulasi_2_calculation_and_deadline() {
        // Simulasi 2 PRD Phase 2 (Corporate):
        // Revenue = 20,000,000, Rate = 0.0050 (0.5%)
        // Period: Month 12, Year 2026
        // Evaluation date: 2027-01-10 -> Days remaining: 5 -> WARNING_H7
        let rev = d("20000000.00");
        let rate = d("0.0050");
        let tax_amount = calculate_tax_amount(rev, rate);
        assert_eq!(tax_amount, d("100000.00"));

        let deadline = calculate_tax_deadline(12, 2026).expect("Deadline must succeed");
        assert_eq!(deadline, NaiveDate::from_ymd_opt(2027, 1, 15).unwrap());

        let today = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let (days, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Corporate,
            false,
            deadline,
            today,
        );
        assert_eq!(days, 5);
        assert_eq!(alert, TaxAlertStatus::WarningH7);
    }

    #[test]
    fn test_tax_alert_statuses_and_rollover() {
        let deadline = calculate_tax_deadline(5, 2026).expect("May deadline is June 15");
        assert_eq!(deadline, NaiveDate::from_ymd_opt(2026, 6, 15).unwrap());

        // Normal (more than 7 days)
        let day_normal = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let (days, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Corporate,
            false,
            deadline,
            day_normal,
        );
        assert_eq!(days, 14);
        assert_eq!(alert, TaxAlertStatus::Normal);

        // Warning H7 (exactly 7 days)
        let day_h7 = NaiveDate::from_ymd_opt(2026, 6, 8).unwrap();
        let (days, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Corporate,
            false,
            deadline,
            day_h7,
        );
        assert_eq!(days, 7);
        assert_eq!(alert, TaxAlertStatus::WarningH7);

        // Overdue (passed deadline)
        let day_overdue = NaiveDate::from_ymd_opt(2026, 6, 16).unwrap();
        let (days, alert) = evaluate_tax_alert(
            TaxStatus::Unpaid,
            TaxpayerType::Corporate,
            false,
            deadline,
            day_overdue,
        );
        assert_eq!(days, -1);
        assert_eq!(alert, TaxAlertStatus::Overdue);

        // Paid (regardless of date)
        let (_, alert) = evaluate_tax_alert(
            TaxStatus::Paid,
            TaxpayerType::Corporate,
            false,
            deadline,
            day_overdue,
        );
        assert_eq!(alert, TaxAlertStatus::Paid);
    }

    #[test]
    fn test_tax_rate_boundary_and_invalid_period() {
        assert!(calculate_tax_deadline(0, 2026).is_err());
        assert!(calculate_tax_deadline(13, 2026).is_err());
        assert!(calculate_tax_deadline(6, 1999).is_err());
        assert!(calculate_tax_deadline(6, 2101).is_err());
    }

    struct InMemoryTaxRepo {
        settings: Mutex<TaxSettingsDto>,
        month_revenue: Decimal,
        ytd_before: Decimal,
        existing_report: Option<TaxReportItem>,
        last_payment: Mutex<Option<(Decimal, Decimal)>>,
    }

    #[async_trait]
    impl TaxRepository for InMemoryTaxRepo {
        async fn get_settings(&self) -> Result<TaxSettingsDto, AppError> {
            Ok(self.settings.lock().unwrap().clone())
        }

        async fn update_settings(
            &self,
            req: ResolvedTaxSettingsUpdate,
            actor: &str,
        ) -> Result<TaxSettingsDto, AppError> {
            let mut guard = self.settings.lock().unwrap();
            guard.scheme_name = req.scheme_name;
            guard.rate = req.rate;
            guard.rate_percent = round_to_two_decimals(req.rate * Decimal::from(100));
            guard.taxpayer_type = req.taxpayer_type;
            guard.tax_free_threshold = req.tax_free_threshold;
            guard.description = req.description;
            guard.modify_by = actor.to_string();
            Ok(guard.clone())
        }

        async fn get_realized_revenue_for_period(
            &self,
            _month: i32,
            _year: i32,
        ) -> Result<(Decimal, i64), AppError> {
            Ok((self.month_revenue, 5))
        }

        async fn get_ytd_revenue_before_period(
            &self,
            _month: i32,
            _year: i32,
        ) -> Result<Decimal, AppError> {
            Ok(self.ytd_before)
        }

        async fn get_monthly_realized_revenue_for_year(
            &self,
            _year: i32,
        ) -> Result<Vec<(i32, Decimal, i64)>, AppError> {
            Ok(vec![])
        }

        async fn get_reports_for_year(&self, _year: i32) -> Result<Vec<TaxReportItem>, AppError> {
            Ok(vec![])
        }

        async fn get_report_by_period(
            &self,
            _month: i32,
            _year: i32,
        ) -> Result<Option<TaxReportItem>, AppError> {
            Ok(self.existing_report.clone())
        }

        async fn upsert_payment(
            &self,
            req: PayTaxRequest,
            total_revenue: Decimal,
            tax_rate: Decimal,
            tax_amount: Decimal,
            actor: &str,
        ) -> Result<TaxReportItem, AppError> {
            *self.last_payment.lock().unwrap() = Some((total_revenue, tax_amount));
            let now = Utc::now();
            Ok(TaxReportItem {
                id: "tax_mock_1".into(),
                period_month: req.period_month,
                period_year: req.period_year,
                total_revenue,
                tax_rate,
                tax_rate_percent: round_to_two_decimals(tax_rate * Decimal::from(100)),
                tax_amount,
                status: TaxStatus::Paid,
                payment_date: Some(req.payment_date.unwrap_or(now)),
                billing_code: req.billing_code,
                notes: req.notes.unwrap_or_default(),
                created_at: now,
                created_by: actor.into(),
                modify_at: now,
                modify_by: actor.into(),
            })
        }

        async fn get_tax_history(&self) -> Result<Vec<TaxReportItem>, AppError> {
            Ok(vec![])
        }

        async fn delete_report(&self, _id: &str) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_pay_tax_uses_crossover_taxable_revenue() {
        let repo = Arc::new(InMemoryTaxRepo {
            settings: Mutex::new(TaxSettingsDto {
                id: "tax_cfg_default".into(),
                scheme_name: "PPh Final UMKM".into(),
                rate: d("0.0050"),
                rate_percent: d("0.50"),
                taxpayer_type: TaxpayerType::Individual,
                tax_free_threshold: DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
                description: "".into(),
                modify_at: Utc::now(),
                modify_by: "system".into(),
            }),
            month_revenue: d("50000000.00"),
            ytd_before: d("480000000.00"),
            existing_report: None,
            last_payment: Mutex::new(None),
        });

        let svc = TaxServiceImpl::new(repo.clone());
        let report = svc
            .pay_tax(
                PayTaxRequest {
                    period_month: 11,
                    period_year: 2026,
                    payment_date: None,
                    billing_code: "NTPN-1234567890123456".into(),
                    notes: Some("Crossover test".into()),
                },
                "admin",
            )
            .await
            .expect("pay_tax must succeed");

        assert_eq!(report.total_revenue, d("50000000.00"));
        assert_eq!(report.tax_amount, d("150000.00"));
        assert_eq!(
            *repo.last_payment.lock().unwrap(),
            Some((d("50000000.00"), d("150000.00")))
        );
    }

    #[tokio::test]
    async fn test_update_settings_corporate_and_transition_back_to_individual() {
        let repo = Arc::new(InMemoryTaxRepo {
            settings: Mutex::new(TaxSettingsDto {
                id: "tax_cfg_default".into(),
                scheme_name: "PPh Final UMKM".into(),
                rate: d("0.0050"),
                rate_percent: d("0.50"),
                taxpayer_type: TaxpayerType::Individual,
                tax_free_threshold: DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
                description: "".into(),
                modify_at: Utc::now(),
                modify_by: "system".into(),
            }),
            month_revenue: d("0.00"),
            ytd_before: d("0.00"),
            existing_report: None,
            last_payment: Mutex::new(None),
        });

        let svc = TaxServiceImpl::new(repo);

        // 1. Switch to Corporate -> threshold normalized to 0.00 even if client sent 500M
        let corp = svc
            .update_settings(
                UpdateTaxSettingsRequest {
                    scheme_name: "PPh Final UMKM Badan".into(),
                    rate: d("0.0050"),
                    taxpayer_type: Some(TaxpayerType::Corporate),
                    tax_free_threshold: Some(d("500000000.00")),
                    description: Some("CV/PT".into()),
                },
                "admin",
            )
            .await
            .expect("update to corporate must succeed");
        assert_eq!(corp.taxpayer_type, TaxpayerType::Corporate);
        assert_eq!(corp.tax_free_threshold, d("0.00"));

        // 2. Switch back to Individual without specifying threshold -> defaults to 500_000_000.00
        let ind = svc
            .update_settings(
                UpdateTaxSettingsRequest {
                    scheme_name: "PPh Final UMKM OP".into(),
                    rate: d("0.0050"),
                    taxpayer_type: Some(TaxpayerType::Individual),
                    tax_free_threshold: None,
                    description: Some("WP OP".into()),
                },
                "admin",
            )
            .await
            .expect("update back to individual must succeed");
        assert_eq!(ind.taxpayer_type, TaxpayerType::Individual);
        assert_eq!(
            ind.tax_free_threshold,
            DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD
        );

        // 3. Negative threshold rejected with 400
        let err = svc
            .update_settings(
                UpdateTaxSettingsRequest {
                    scheme_name: "Invalid".into(),
                    rate: d("0.0050"),
                    taxpayer_type: Some(TaxpayerType::Individual),
                    tax_free_threshold: Some(d("-1.00")),
                    description: None,
                },
                "admin",
            )
            .await;
        assert!(matches!(err, Err(AppError::BadRequest(_))));
    }

    #[test]
    fn test_annual_recap_individual_12_month_crossover_and_paid_snapshot() {
        let now = Utc::now();
        let settings = TaxSettingsDto {
            id: "tax_cfg_default".into(),
            scheme_name: "PPh Final UMKM (UU HPP & PP 55/2022)".into(),
            rate: d("0.0050"),
            rate_percent: d("0.50"),
            taxpayer_type: TaxpayerType::Individual,
            tax_free_threshold: DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
            description: "".into(),
            modify_at: now,
            modify_by: "system".into(),
        };

        // Jan..Oct = 48.000.000 x 10 = 480.000.000 (all under 500M -> EXEMPT)
        // Nov = 50.000.000 (Paid snapshot: DPP 30.000.000, tax 150.000, NTPN-NOV)
        // Dec = 40.000.000 (Unpaid: DPP 40.000.000, tax 200.000)
        let mut monthly_sales: Vec<(i32, Decimal, i64)> =
            (1..=10).map(|m| (m, d("48000000.00"), 2)).collect();
        monthly_sales.push((11, d("50000000.00"), 3));
        monthly_sales.push((12, d("40000000.00"), 4));

        let reports = vec![TaxReportItem {
            id: "tax_nov".into(),
            period_month: 11,
            period_year: 2026,
            total_revenue: d("50000000.00"),
            tax_rate: d("0.0050"),
            tax_rate_percent: d("0.50"),
            tax_amount: d("150000.00"),
            status: TaxStatus::Paid,
            payment_date: Some(now),
            billing_code: "NTPN-NOV".into(),
            notes: "".into(),
            created_at: now,
            created_by: "admin".into(),
            modify_at: now,
            modify_by: "admin".into(),
        }];

        let recap = calculate_annual_tax_recap(2026, &settings, &monthly_sales, &reports);
        assert_eq!(recap.months.len(), 12);

        // Jan..Oct exempt
        for row in recap.months.iter().take(10) {
            assert!(row.is_tax_exempt);
            assert_eq!(row.taxable_revenue, d("0.00"));
            assert_eq!(row.tax_amount, d("0.00"));
        }

        // Nov crossover + Paid
        let nov = &recap.months[10];
        assert_eq!(nov.month, 11);
        assert_eq!(nov.month_name, "November");
        assert_eq!(nov.cumulative_ytd_revenue, d("530000000.00"));
        assert_eq!(nov.taxable_revenue, d("30000000.00"));
        assert_eq!(nov.tax_amount, d("150000.00"));
        assert_eq!(nov.status, TaxStatus::Paid);
        assert!(!nov.is_tax_exempt);
        assert_eq!(nov.billing_code, "NTPN-NOV");

        // Dec post-threshold Unpaid
        let dec = &recap.months[11];
        assert_eq!(dec.month, 12);
        assert_eq!(dec.cumulative_ytd_revenue, d("570000000.00"));
        assert_eq!(dec.taxable_revenue, d("40000000.00"));
        assert_eq!(dec.tax_amount, d("200000.00"));
        assert_eq!(dec.status, TaxStatus::Unpaid);
        assert!(!dec.is_tax_exempt);

        // Totals & invariants
        assert_eq!(recap.totals.total_sales_count, 27);
        assert_eq!(recap.totals.total_gross_revenue, d("570000000.00"));
        assert_eq!(recap.totals.total_taxable_revenue, d("70000000.00"));
        assert_eq!(recap.totals.total_tax_payable, d("350000.00"));
        assert_eq!(recap.totals.total_tax_paid, d("150000.00"));
        assert_eq!(recap.totals.total_tax_unpaid, d("200000.00"));
        assert_eq!(
            recap.totals.total_tax_payable,
            recap.totals.total_tax_paid + recap.totals.total_tax_unpaid
        );
        assert_eq!(
            recap.months[11].cumulative_ytd_revenue,
            recap.totals.total_gross_revenue
        );
    }

    #[test]
    fn test_annual_recap_corporate_and_empty_year() {
        let now = Utc::now();
        let corp_settings = TaxSettingsDto {
            id: "tax_cfg_default".into(),
            scheme_name: "PPh Final UMKM Badan".into(),
            rate: d("0.0050"),
            rate_percent: d("0.50"),
            taxpayer_type: TaxpayerType::Corporate,
            tax_free_threshold: d("0.00"),
            description: "".into(),
            modify_at: now,
            modify_by: "system".into(),
        };

        // Corporate: Rp 15.000 in January -> taxed immediately Rp 75.00
        let recap = calculate_annual_tax_recap(2026, &corp_settings, &[(1, d("15000.00"), 1)], &[]);
        assert_eq!(recap.tax_free_threshold, d("0.00"));
        assert_eq!(recap.months.len(), 12);
        assert_eq!(recap.months[0].taxable_revenue, d("15000.00"));
        assert_eq!(recap.months[0].tax_amount, d("75.00"));
        assert!(!recap.months[0].is_tax_exempt);
        assert_eq!(recap.totals.total_tax_payable, d("75.00"));

        // Empty year (0 sales) still returns 12 rows with 0.00 totals
        let empty = calculate_annual_tax_recap(2025, &corp_settings, &[], &[]);
        assert_eq!(empty.months.len(), 12);
        assert_eq!(empty.totals.total_sales_count, 0);
        assert_eq!(empty.totals.total_gross_revenue, d("0.00"));
        assert_eq!(empty.totals.total_tax_payable, d("0.00"));
    }

    #[tokio::test]
    async fn test_annual_recap_invalid_year_rejected() {
        let repo = Arc::new(InMemoryTaxRepo {
            settings: Mutex::new(TaxSettingsDto {
                id: "tax_cfg_default".into(),
                scheme_name: "PPh Final UMKM".into(),
                rate: d("0.0050"),
                rate_percent: d("0.50"),
                taxpayer_type: TaxpayerType::Individual,
                tax_free_threshold: DEFAULT_INDIVIDUAL_TAX_FREE_THRESHOLD,
                description: "".into(),
                modify_at: Utc::now(),
                modify_by: "system".into(),
            }),
            month_revenue: d("0.00"),
            ytd_before: d("0.00"),
            existing_report: None,
            last_payment: Mutex::new(None),
        });
        let svc = TaxServiceImpl::new(repo);

        assert!(matches!(
            svc.get_annual_recap(&TaxAnnualRecapQuery { year: Some(1999) })
                .await,
            Err(AppError::BadRequest(_))
        ));
        assert!(matches!(
            svc.get_annual_recap(&TaxAnnualRecapQuery { year: Some(2101) })
                .await,
            Err(AppError::BadRequest(_))
        ));
    }
}
