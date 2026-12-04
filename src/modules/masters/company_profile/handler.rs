use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::common::error::AppError;
use crate::common::extractor::AppJson;
use crate::common::response::ApiResponse;
use crate::middleware::auth::AuthUser;
#[allow(unused_imports)]
use crate::modules::masters::company_profile::dto::{
    CompanyProfileResponse, UpdateCompanyProfileRequest,
};
use crate::AppState;

#[utoipa::path(
    get,
    path = "/api/v1/masters/company-profile",
    tag = "Master Data / Company Profile",
    security(("BearerAuth" = [])),
    responses(
        (status = 200, description = "Successfully retrieved company profile (Exempt untuk semua user aktif)", body = ApiResponse<CompanyProfileResponse>),
        (status = 401, description = "Unauthorized", body = ApiResponse<()>)
    )
)]
pub async fn get_company_profile(
    _auth: AuthUser,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, AppError> {
    let profile = state.company_profile_service.get_profile().await?;
    let (status, body) = ApiResponse::success(
        StatusCode::OK,
        "Successfully retrieved company profile",
        profile,
    );
    Ok((status, body))
}

#[utoipa::path(
    put,
    path = "/api/v1/masters/company-profile",
    tag = "Master Data / Company Profile",
    request_body = UpdateCompanyProfileRequest,
    security(("BearerAuth" = [])),
    responses(
        (status = 200, description = "Identitas & rekening usaha berhasil diperbarui", body = ApiResponse<CompanyProfileResponse>),
        (status = 400, description = "Validation error", body = ApiResponse<()>),
        (status = 401, description = "Unauthorized", body = ApiResponse<()>),
        (status = 403, description = "Forbidden", body = ApiResponse<()>)
    )
)]
pub async fn update_company_profile(
    auth: AuthUser,
    State(state): State<AppState>,
    AppJson(payload): AppJson<UpdateCompanyProfileRequest>,
) -> Result<impl IntoResponse, AppError> {
    let profile = state
        .company_profile_service
        .update_profile(payload, &auth.username)
        .await?;
    let (status, body) = ApiResponse::success(
        StatusCode::OK,
        "Identitas & rekening usaha berhasil diperbarui",
        profile,
    );
    Ok((status, body))
}
