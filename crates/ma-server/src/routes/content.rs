//! Company-scoped content source setup, cached reads, read-only refreshes, and
//! approval-gated Google Sheets edit proposals with automatic snapshot refresh.
use crate::{
    http::{require_auth_user, require_manage, require_membership, ApiResult},
    services::sheets::{self, Tab},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::{Extensions, HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use ma_core::{new_id, now_iso, AppError, AppResult};
use ma_db::repos::content::{SheetAppendRow, SheetCellChange, SheetProposalRecord, Source};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// Registers the editorial workspace and sheet proposal APIs.
pub fn routes() -> Router<AppState> {
    let root = "/api/companies/{company}/content-sources";
    let proposals = "/api/companies/{company}/content-proposals";
    Router::new()
        .route(root, get(list).post(add))
        .route(&format!("{root}/preview"), post(preview))
        .route(
            &format!("{root}/{{id}}"),
            get(cached).patch(update_settings).delete(remove),
        )
        .route(&format!("{root}/{{id}}/refresh"), post(refresh))
        .route(proposals, get(list_proposals))
        .route(
            &format!("{proposals}/{{proposal_id}}/approve"),
            post(approve_proposal),
        )
        .route(
            &format!("{proposals}/{{proposal_id}}/reject"),
            post(reject_proposal),
        )
        .route(
            &format!("{proposals}/{{proposal_id}}/rollback"),
            post(rollback_proposal),
        )
}

fn authorize(
    state: &AppState,
    company: &str,
    ext: &Extensions,
    headers: &HeaderMap,
    manage: bool,
) -> ApiResult<()> {
    let user = require_auth_user(ext, headers)?;
    let role = require_membership(&state.repos, company, &user, headers)?;
    if manage {
        require_manage(&role, headers)?;
    }
    Ok(())
}
#[derive(Deserialize)]
struct Link {
    url: String,
}
#[derive(Deserialize)]
struct Setup {
    url: String,
    website: String,
    tab: String,
    kind: String,
    mapping: BTreeMap<String, String>,
    #[serde(default)]
    ymyl: bool,
}
#[derive(Deserialize)]
struct PatchSettings {
    ymyl: bool,
}
#[derive(Serialize)]
struct Workbook {
    source: Source,
    tabs: Vec<Tab>,
}

fn mapping_error() -> AppError {
    AppError::validation("Review sheet and column names").with_key("content.mappingError")
}
fn snapshot(s: &Source, tabs: &[Tab]) -> AppResult<String> {
    let main = tabs
        .iter()
        .find(|t| t.name == s.tab)
        .ok_or_else(mapping_error)?;
    if !s.mapping.contains_key("title")
        || s.mapping.iter().any(|(key, value)| {
            !matches!(
                key.as_str(),
                "title"
                    | "id"
                    | "category"
                    | "owner"
                    | "status"
                    | "stage"
                    | "date"
                    | "draft"
                    | "url"
                    | "tags"
                    | "audience"
                    | "keyword"
            ) || value.trim().is_empty()
                || main.headers.iter().filter(|h| *h == value).count() != 1
        })
    {
        return Err(mapping_error());
    }
    serde_json::to_string(tabs).map_err(|_| AppError::internal("Invalid workbook"))
}
async fn list(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<Source>>> {
    authorize(&state, &company, &ext, &headers, false)?;
    Ok(Json(state.repos.content_sources(&company)?))
}
async fn preview(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(link): Json<Link>,
) -> ApiResult<Json<Vec<Tab>>> {
    authorize(&state, &company, &ext, &headers, true)?;
    let id = sheets::sheet_id(&link.url)?;
    Ok(Json(
        sheets::read_for_company(&state.client, &state.repos, &company, &id).await?,
    ))
}
async fn add(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<Setup>,
) -> ApiResult<(StatusCode, Json<Workbook>)> {
    authorize(&state, &company, &ext, &headers, true)?;
    let website = body.website.trim();
    if website.is_empty()
        || website.chars().count() > 120
        || !matches!(body.kind.as_str(), "post" | "page")
    {
        return Err(mapping_error().into());
    }
    let id = sheets::sheet_id(&body.url)?;
    let tabs = sheets::read_for_company(&state.client, &state.repos, &company, &id).await?;
    let source = Source {
        id: new_id(),
        sheet_id: id,
        website: website.into(),
        kind: body.kind,
        tab: body.tab,
        mapping: body.mapping,
        updated: now_iso(),
        ymyl: body.ymyl,
    };
    state
        .repos
        .add_content_source(&company, &source, &snapshot(&source, &tabs)?)?;
    Ok((StatusCode::CREATED, Json(Workbook { source, tabs })))
}
async fn cached(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Workbook>> {
    authorize(&state, &company, &ext, &headers, false)?;
    let (source, data) = state.repos.content_source(&company, &id)?;
    let tabs = serde_json::from_str(&data).map_err(|_| AppError::internal("Invalid snapshot"))?;
    Ok(Json(Workbook { source, tabs }))
}
async fn refresh(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Workbook>> {
    authorize(&state, &company, &ext, &headers, false)?;
    let (mut source, _) = state.repos.content_source(&company, &id)?;
    let tabs = sheets::read_for_company_with_base(
        &state.client,
        &state.repos,
        &company,
        &source.sheet_id,
        state.sheets_api_base.as_deref(),
    )
    .await?;
    let updated = now_iso();
    state
        .repos
        .refresh_content_source(&company, &source, &updated, &snapshot(&source, &tabs)?)?;
    source.updated = updated;
    Ok(Json(Workbook { source, tabs }))
}
async fn update_settings(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PatchSettings>,
) -> ApiResult<Json<Source>> {
    authorize(&state, &company, &ext, &headers, true)?;
    Ok(Json(
        state
            .repos
            .update_content_source_ymyl(&company, &id, body.ymyl)?,
    ))
}
async fn remove(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    authorize(&state, &company, &ext, &headers, true)?;
    state.repos.remove_content_source(&company, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

/* ------------------------------------------- Approval-gated Sheet Edits */

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ListProposalsQuery {
    source_id: Option<String>,
    conversation_id: Option<String>,
    status: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ApproveProposalBody {
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RejectProposalBody {
    note: Option<String>,
}

fn proposal_to_view(p: &SheetProposalRecord, source: Option<&Source>) -> Value {
    let changes: Value = serde_json::from_str(&p.changes_json).unwrap_or(json!([]));
    let result: Option<Value> = p
        .result_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    json!({
        "id": p.id,
        "companyId": p.company_id,
        "sourceId": p.source_id,
        "website": source.map(|s| s.website.as_str()),
        "sheetId": source.map(|s| s.sheet_id.as_str()),
        "conversationId": p.conversation_id,
        "taskId": p.task_id,
        "proposedByRole": p.proposed_by_role,
        "proposedByUserId": p.proposed_by_user_id,
        "operation": p.operation,
        "tabName": p.tab_name,
        "summary": p.summary,
        "reason": p.reason,
        "changes": changes,
        "status": p.status,
        "approvedBy": p.approved_by,
        "approvedAt": p.approved_at,
        "appliedAt": p.applied_at,
        "rejectedBy": p.rejected_by,
        "rejectedAt": p.rejected_at,
        "rejectionNote": p.rejection_note,
        "errorMessage": p.error_message,
        "result": result,
        "createdAt": p.created_at,
        "updatedAt": p.updated_at,
    })
}

async fn list_proposals(
    State(state): State<AppState>,
    Path(company): Path<String>,
    Query(q): Query<ListProposalsQuery>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    authorize(&state, &company, &ext, &headers, false)?;
    let proposals = state.repos.list_sheet_proposals(
        &company,
        q.source_id.as_deref(),
        q.conversation_id.as_deref(),
        q.status.as_deref(),
        q.limit.unwrap_or(50),
    )?;
    let sources_by_id: HashMap<String, Source> = state
        .repos
        .content_sources(&company)?
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    let items: Vec<Value> = proposals
        .iter()
        .map(|p| proposal_to_view(p, sources_by_id.get(&p.source_id)))
        .collect();
    let pending_count = proposals.iter().filter(|p| p.status == "pending").count();
    Ok(Json(json!({
        "items": items,
        "pendingCount": pending_count,
    })))
}

async fn refresh_source_after_write(
    state: &AppState,
    company: &str,
    source: &Source,
) -> AppResult<Workbook> {
    let fresh_tabs = sheets::read_live_for_write(
        &state.client,
        &state.repos,
        company,
        &source.sheet_id,
        state.sheets_api_base.as_deref(),
    )
    .await?;
    let snap = snapshot(source, &fresh_tabs)?;
    let updated = now_iso();
    state
        .repos
        .overwrite_content_source_snapshot(company, &source.id, &updated, &snap)?;
    let mut updated_source = source.clone();
    updated_source.updated = updated;
    Ok(Workbook {
        source: updated_source,
        tabs: fresh_tabs,
    })
}

async fn approve_proposal(
    State(state): State<AppState>,
    Path((company, proposal_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<ApproveProposalBody>>,
) -> ApiResult<Json<Value>> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company, &user, &headers)?;
    require_manage(&role, &headers)?;

    let force = body.map(|b| b.0.force).unwrap_or(false);
    let claimed = state
        .repos
        .claim_sheet_proposal_for_apply(&company, &proposal_id, &user.id)
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;

    let (source, _) = match state.repos.content_source(&company, &claimed.source_id) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = state
                .repos
                .mark_sheet_proposal_failed(&company, &proposal_id, &err.message);
            return Err(crate::http::ApiError::from_headers(err, &headers));
        }
    };

    let api_base = state.sheets_api_base.as_deref();

    let write_res = match claimed.operation.as_str() {
        "update_cells" => {
            let changes: Vec<SheetCellChange> = serde_json::from_str(&claimed.changes_json)
                .map_err(|_| {
                    let _ = state.repos.mark_sheet_proposal_failed(
                        &company,
                        &proposal_id,
                        "Invalid stored cell changes payload.",
                    );
                    crate::http::ApiError::from_headers(
                        AppError::internal("Invalid stored cell changes payload."),
                        &headers,
                    )
                })?;

            // Optimistic concurrency check against live Google Sheet unless `force: true`.
            if !force {
                let live_tabs = match sheets::read_live_for_write(
                    &state.client,
                    &state.repos,
                    &company,
                    &source.sheet_id,
                    api_base,
                )
                .await
                {
                    Ok(tabs) => tabs,
                    Err(err) => {
                        let _ = state.repos.reset_sheet_proposal_to_pending(
                            &company,
                            &proposal_id,
                            Some(&err.message),
                        );
                        return Err(crate::http::ApiError::from_headers(err, &headers));
                    }
                };
                let mut conflicts = Vec::new();
                for c in &changes {
                    let current =
                        sheets::cell_at(&live_tabs, &claimed.tab_name, c.row_number, c.col_index)
                            .unwrap_or_default();
                    if current != c.before_value {
                        conflicts.push(json!({
                            "a1Cell": c.a1_cell,
                            "rowNumber": c.row_number,
                            "column": c.column,
                            "expectedBefore": c.before_value,
                            "liveValue": current,
                            "proposedAfter": c.after_value,
                        }));
                    }
                }
                if !conflicts.is_empty() {
                    let _ = state
                        .repos
                        .reset_sheet_proposal_to_pending(&company, &proposal_id, None);
                    let err = AppError::conflict(
                        "The Google Sheet was modified externally since this proposal was created. Review the conflicting cells or retry with force=true.",
                    )
                    .with_key("content.proposalConflict")
                    .with_details(json!({ "conflicts": conflicts }));
                    return Err(crate::http::ApiError::from_headers(err, &headers));
                }
            }

            let updates: Vec<(String, String)> = changes
                .iter()
                .map(|c| (c.a1_cell.clone(), c.after_value.clone()))
                .collect();
            sheets::write_batch_cells(
                &state.client,
                &state.repos,
                &company,
                &source.sheet_id,
                &updates,
                api_base,
            )
            .await
        }
        "append_row" => {
            let rows: Vec<SheetAppendRow> = serde_json::from_str(&claimed.changes_json)
                .map_err(|_| {
                    let _ = state.repos.mark_sheet_proposal_failed(
                        &company,
                        &proposal_id,
                        "Invalid stored append rows payload.",
                    );
                    crate::http::ApiError::from_headers(
                        AppError::internal("Invalid stored append rows payload."),
                        &headers,
                    )
                })?;
            let ordered: Vec<Vec<String>> = rows.into_iter().map(|r| r.ordered_values).collect();
            sheets::append_tab_rows(
                &state.client,
                &state.repos,
                &company,
                &source.sheet_id,
                &claimed.tab_name,
                &ordered,
                api_base,
            )
            .await
        }
        other => Err(AppError::validation(format!(
            "Unsupported proposal operation '{other}'."
        ))),
    };

    let write_payload = match write_res {
        Ok(val) => val,
        Err(err) => {
            if matches!(
                err.message_key.as_deref(),
                Some("content.writeRequiresOauth" | "content.writeAuthExpired" | "content.writeForbidden")
            ) {
                let _ = state.repos.reset_sheet_proposal_to_pending(
                    &company,
                    &proposal_id,
                    Some(&err.message),
                );
            } else {
                let _ = state
                    .repos
                    .mark_sheet_proposal_failed(&company, &proposal_id, &err.message);
            }
            return Err(crate::http::ApiError::from_headers(err, &headers));
        }
    };

    let (workbook_val, refresh_warning) = match refresh_source_after_write(&state, &company, &source).await {
        Ok(wb) => (serde_json::to_value(wb).ok(), None),
        Err(err) => (None, Some(err.message)),
    };

    let applied = state
        .repos
        .mark_sheet_proposal_applied(
            &company,
            &proposal_id,
            &json!({
                "googleResponse": write_payload,
                "snapshotRefreshed": workbook_val.is_some(),
                "refreshWarning": refresh_warning,
            }),
        )
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;

    let _ = state.repos.accounting.write_audit(
        Some(&company),
        Some(&user.id),
        "content.sheet_proposal.approve",
        Some(&proposal_id),
        Some(json!({
            "sourceId": source.id,
            "tabName": applied.tab_name,
            "operation": applied.operation,
            "force": force,
            "snapshotRefreshed": workbook_val.is_some(),
        })),
    );
    state.events.emit(
        "sheet_proposal.updated",
        &company,
        json!({
            "proposalId": applied.id,
            "sourceId": applied.source_id,
            "conversationId": applied.conversation_id,
            "status": applied.status,
        }),
    );

    Ok(Json(json!({
        "proposal": proposal_to_view(&applied, Some(&source)),
        "workbook": workbook_val,
        "refreshWarning": refresh_warning,
    })))
}

async fn reject_proposal(
    State(state): State<AppState>,
    Path((company, proposal_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<RejectProposalBody>>,
) -> ApiResult<Json<Value>> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company, &user, &headers)?;
    require_manage(&role, &headers)?;
    let note = body
        .and_then(|b| b.0.note)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let rejected = state
        .repos
        .reject_sheet_proposal(&company, &proposal_id, &user.id, note.as_deref())
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;
    let source = state
        .repos
        .content_source(&company, &rejected.source_id)
        .ok()
        .map(|(s, _)| s);

    let _ = state.repos.accounting.write_audit(
        Some(&company),
        Some(&user.id),
        "content.sheet_proposal.reject",
        Some(&proposal_id),
        Some(json!({ "note": note })),
    );
    state.events.emit(
        "sheet_proposal.updated",
        &company,
        json!({
            "proposalId": rejected.id,
            "sourceId": rejected.source_id,
            "conversationId": rejected.conversation_id,
            "status": rejected.status,
        }),
    );

    Ok(Json(json!({
        "proposal": proposal_to_view(&rejected, source.as_ref()),
    })))
}

async fn rollback_proposal(
    State(state): State<AppState>,
    Path((company, proposal_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company, &user, &headers)?;
    require_manage(&role, &headers)?;

    let existing = state
        .repos
        .find_sheet_proposal(&company, &proposal_id)
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            crate::http::ApiError::from_headers(
                AppError::not_found("Sheet edit proposal not found."),
                &headers,
            )
        })?;
    if existing.status != "applied" {
        return Err(crate::http::ApiError::from_headers(
            AppError::conflict("Only applied sheet proposals can be rolled back."),
            &headers,
        ));
    }
    if existing.operation != "update_cells" {
        return Err(crate::http::ApiError::from_headers(
            AppError::conflict("Only cell update proposals support automatic rollback."),
            &headers,
        ));
    }

    let (source, _) = state
        .repos
        .content_source(&company, &existing.source_id)
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;
    let changes: Vec<SheetCellChange> =
        serde_json::from_str(&existing.changes_json).map_err(|_| {
            crate::http::ApiError::from_headers(
                AppError::internal("Invalid stored cell changes payload."),
                &headers,
            )
        })?;
    let revert_updates: Vec<(String, String)> = changes
        .iter()
        .map(|c| (c.a1_cell.clone(), c.before_value.clone()))
        .collect();

    let google_res = sheets::write_batch_cells(
        &state.client,
        &state.repos,
        &company,
        &source.sheet_id,
        &revert_updates,
        state.sheets_api_base.as_deref(),
    )
    .await
    .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;

    let (workbook_val, refresh_warning) =
        match refresh_source_after_write(&state, &company, &source).await {
            Ok(wb) => (serde_json::to_value(wb).ok(), None),
            Err(err) => (None, Some(err.message)),
        };

    let rolled = state
        .repos
        .mark_sheet_proposal_rolled_back(
            &company,
            &proposal_id,
            &json!({
                "rollbackGoogleResponse": google_res,
                "rolledBackBy": user.id,
                "snapshotRefreshed": workbook_val.is_some(),
                "refreshWarning": refresh_warning,
            }),
        )
        .map_err(|e| crate::http::ApiError::from_headers(e, &headers))?;

    let _ = state.repos.accounting.write_audit(
        Some(&company),
        Some(&user.id),
        "content.sheet_proposal.rollback",
        Some(&proposal_id),
        Some(json!({
            "sourceId": source.id,
            "restoredCells": revert_updates.len(),
            "snapshotRefreshed": workbook_val.is_some(),
        })),
    );
    state.events.emit(
        "sheet_proposal.updated",
        &company,
        json!({
            "proposalId": rolled.id,
            "sourceId": rolled.source_id,
            "conversationId": rolled.conversation_id,
            "status": rolled.status,
        }),
    );

    Ok(Json(json!({
        "proposal": proposal_to_view(&rolled, Some(&source)),
        "workbook": workbook_val,
        "refreshWarning": refresh_warning,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_or_ambiguous_headers_must_not_replace_a_good_snapshot() {
        let source = Source {
            id: "local".into(),
            website: "Example".into(),
            sheet_id: "example-sheet".into(),
            tab: "Pages".into(),
            kind: "page".into(),
            updated: now_iso(),
            ymyl: false,
            mapping: [("title".into(), "Name".into())].into(),
        };
        let mut tabs: Vec<Tab> = serde_json::from_str(
            r#"[{"name":"Pages","headers":["Name","ID"],"gid":"0","rows":[]}]"#,
        )
        .unwrap();
        assert!(snapshot(&source, &tabs).is_ok());
        tabs[0].headers.reverse();
        assert!(snapshot(&source, &tabs).is_ok());
        tabs[0].headers[0] = "Name".into();
        assert!(snapshot(&source, &tabs).is_err());
        tabs[0].headers.clear();
        assert!(snapshot(&source, &tabs).is_err());
    }
}
