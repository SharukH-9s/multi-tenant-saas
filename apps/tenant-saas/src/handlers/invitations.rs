//! Invitation endpoints.
//!
//! `POST /api/v1/tenants/:tenant_id/invitations` — send an invite (tenant-scoped).
//! `GET  /api/v1/invitations`                    — list the caller's pending invites.
//! `POST /api/v1/invitations/:tenant_id/accept`  — accept a pending invite.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use common_auth::{Permission, TenantRole};
use common_errors::{ApiJson, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::{
        client_ip::RequestAuditMeta,
        extractors::{AuthUser, TenantCtx},
    },
    domain::user::Email,
    services::{
        membership_service,
        rate_limiter::{with_rate_limit_headers, RateLimitClass},
    },
};

const MAX_BODY_BYTES: usize = 32 * 1024;

/// Router mounted at `/tenants/:tenant_id` for the invite sub-resource.
pub fn tenant_invitations_router() -> Router<AppState> {
    Router::new()
        .route("/invitations", post(invite_member))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// Router mounted at `/invitations` for user-scoped invitation actions.
pub fn invitations_router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_invitations))
        .route("/{tenant_id}/accept", post(accept_invitation))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

// ── Request / response types ──────────────────────────────────────────────────

#[derive(Deserialize)]
struct InviteRequest {
    email: String,
    role: String,
}

#[derive(Serialize)]
struct InvitationResponse {
    tenant_id: Uuid,
    tenant_name: String,
    tenant_slug: String,
    role: String,
    invited_by: Option<Uuid>,
    created_at: DateTime<Utc>,
}

// ── Handlers ──────────────────────────────────────────────────────────────────

async fn invite_member(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    RequestAuditMeta(meta): RequestAuditMeta,
    ApiJson(body): ApiJson<InviteRequest>,
) -> Response {
    if let Err(err) = ctx.require(Permission::MembersManage) {
        return err.into_response();
    }

    let rl = match state
        .rate_limiter
        .check_tenant(RateLimitClass::Invite, ctx.tenant_id(), ctx.plan)
        .await
    {
        Ok(info) => info,
        Err(rej) => return rej.into_response(),
    };

    let res: Result<StatusCode, AppError> = async {
        let email = Email::parse(&body.email)?;
        let role = body
            .role
            .parse::<TenantRole>()
            .map_err(|_| AppError::Validation(format!("unknown role '{}'", body.role)))?;

        membership_service::invite_member(&state, &ctx, email.as_str(), role, &meta).await?;
        Ok(StatusCode::ACCEPTED)
    }
    .await;

    with_rate_limit_headers(rl, res)
}

async fn list_invitations(
    State(state): State<AppState>,
    AuthUser(principal): AuthUser,
) -> Result<Json<Vec<InvitationResponse>>, AppError> {
    let rows = membership_service::list_pending_invitations(&state, principal.user_id).await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| InvitationResponse {
                tenant_id: r.tenant_id,
                tenant_name: r.tenant_name,
                tenant_slug: r.tenant_slug,
                role: r.role,
                invited_by: r.invited_by,
                created_at: r.created_at,
            })
            .collect(),
    ))
}

async fn accept_invitation(
    State(state): State<AppState>,
    AuthUser(principal): AuthUser,
    RequestAuditMeta(meta): RequestAuditMeta,
    Path(tenant_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    membership_service::accept_invitation(&state, principal.user_id, tenant_id, &meta).await?;
    Ok(StatusCode::NO_CONTENT)
}
