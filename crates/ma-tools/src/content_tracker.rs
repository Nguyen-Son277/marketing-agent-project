//! Read-only inspection and 7-step SEO SOP auditing for company-scoped editorial trackers.
//!
//! Reads cached Google Sheets snapshots stored in `content_sources` (enforcing strict
//! `company_id` tenancy) so agents can review workbook health, check keyword cannibalization,
//! inspect individual posts across related tabs, and triage backlink lists without mutating
//! external spreadsheets.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use ma_core::{truncate_str, AppError, AppResult};
use ma_db::repos::content::{
    CreateSheetProposalInput, SheetAppendRow, SheetCellChange, Source,
};
use ma_db::Repos;

use crate::registry::{ToolContext, ToolOutput};

const MAX_ROWS_PER_PAGE: usize = 50;
const MAX_OUTPUT_CHARS: usize = 12_000;
const MAX_PROPOSED_CELLS: usize = 25;
const MAX_PROPOSED_APPEND_ROWS: usize = 10;
const MAX_CELL_VALUE_CHARS: usize = 4_000;

static YEAR_SUFFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[-/])20\d{2}(?:$|[-/])").unwrap());
static ISO_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{1,2}-\d{1,2}(?:[ T]|$)").unwrap());
static SLASH_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{1,2}[./-]\d{1,2}[./-]\d{4}(?:\s|$)").unwrap());
static URL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s)\]]+").unwrap());

/// Cached row representation deserialized from `content_sources.snapshot`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRow {
    pub number: u32,
    pub cells: Vec<String>,
}

/// Cached worksheet tab deserialized from `content_sources.snapshot`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotTab {
    pub name: String,
    pub gid: Option<String>,
    pub headers: Vec<String>,
    pub rows: Vec<SnapshotRow>,
}

/// Structured finding returned by workbook and per-entry SEO SOP audits.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerFinding {
    pub severity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_number: Option<u32>,
}

/// Executes the built-in `content_tracker_read` tool strictly within `company_id`.
pub fn execute_content_tracker_read(
    repos: &Repos,
    company_id: &str,
    args: &Value,
) -> AppResult<ToolOutput> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("list");

    match action {
        "list" => action_list(repos, company_id),
        "tabs" => action_tabs(repos, company_id, args),
        "entry" => action_entry(repos, company_id, args),
        "audit" => action_audit(repos, company_id, args),
        other => Err(AppError::validation(format!(
            "Unsupported content_tracker_read action '{other}'. Use 'list', 'tabs', 'entry', or 'audit'."
        ))),
    }
}

/// Converts a 0-based column index into Google Sheets A1 column letters (`0 -> A`, `25 -> Z`, `26 -> AA`).
pub fn col_index_to_a1(mut col_index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push((b'A' + (col_index % 26) as u8) as char);
        if col_index < 26 {
            break;
        }
        col_index = (col_index / 26) - 1;
    }
    letters.into_iter().rev().collect()
}

/// Escapes a worksheet tab name for Google Sheets A1 notation (`'Tab''s Name'`).
pub fn quote_sheet_tab(tab_name: &str) -> String {
    let escaped = tab_name.replace('\'', "''");
    format!("'{escaped}'")
}

/// Builds a Google Sheets A1 cell coordinate (`'Blog Master'!C12`) from tab, 0-based column, and 1-based row.
pub fn format_a1_cell(tab_name: &str, col_index: usize, row_number: u32) -> String {
    format!(
        "{}!{}{}",
        quote_sheet_tab(tab_name),
        col_index_to_a1(col_index),
        row_number
    )
}

/// Resolves a column selector (either exact/folded header name OR canonical `source.mapping` key)
/// into `(col_index, actual_header_name)`.
fn resolve_column_index(
    source: &Source,
    tab: &SnapshotTab,
    raw_column: &str,
) -> AppResult<(usize, String)> {
    let requested = raw_column.trim();
    if requested.is_empty() {
        return Err(AppError::validation("Column name must not be empty."));
    }
    let folded_req = fold_text(requested);

    // 1. Exact header match first.
    if let Some((idx, header)) = tab
        .headers
        .iter()
        .enumerate()
        .find(|(_, h)| h.trim() == requested)
    {
        return Ok((idx, header.clone()));
    }
    // 2. Canonical mapping key (e.g. `status`, `keyword`, `title`, `url`, `owner`) on the primary tab.
    if tab.name == source.tab {
        if let Some(mapped_header) = source
            .mapping
            .iter()
            .find(|(k, _)| fold_text(k) == folded_req)
            .map(|(_, v)| v.as_str())
        {
            if let Some((idx, header)) = tab
                .headers
                .iter()
                .enumerate()
                .find(|(_, h)| h.trim() == mapped_header.trim())
            {
                return Ok((idx, header.clone()));
            }
        }
    }
    // 3. Case- and diacritic-folded header match.
    let folded_matches: Vec<(usize, &String)> = tab
        .headers
        .iter()
        .enumerate()
        .filter(|(_, h)| !h.trim().is_empty() && fold_text(h) == folded_req)
        .collect();
    if folded_matches.len() == 1 {
        let (idx, header) = folded_matches[0];
        return Ok((idx, header.clone()));
    }

    let valid_headers: Vec<&str> = tab
        .headers
        .iter()
        .map(String::as_str)
        .filter(|h| !h.trim().is_empty())
        .collect();
    Err(AppError::validation(format!(
        "Column '{}' was not found in tab '{}'. Available headers: {}.",
        requested,
        tab.name,
        valid_headers.join(", ")
    )))
}

/// Resolves a row by explicit `rowNumber` (>= 2) or by `postId` matched against the `id` column.
fn resolve_target_row<'a>(
    source: &Source,
    tab: &'a SnapshotTab,
    row_number: Option<u32>,
    post_id: Option<&str>,
) -> AppResult<(u32, Option<String>, Option<&'a SnapshotRow>)> {
    if let Some(rn) = row_number {
        if rn < 2 {
            return Err(AppError::validation(
                "Row 1 is the header row and cannot be overwritten. Use rowNumber >= 2.",
            ));
        }
        let existing = tab.rows.iter().find(|r| r.number == rn);
        let id_col = source
            .mapping
            .get("id")
            .and_then(|h| tab.headers.iter().position(|th| th.trim() == h.trim()))
            .or_else(|| {
                tab.headers
                    .iter()
                    .position(|th| matches!(fold_text(th).as_str(), "post id" | "id"))
            });
        let found_post_id = existing
            .and_then(|r| id_col.and_then(|c| r.cells.get(c)))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        return Ok((rn, found_post_id, existing));
    }

    if let Some(pid) = post_id.map(str::trim).filter(|s| !s.is_empty()) {
        let id_col = source
            .mapping
            .get("id")
            .and_then(|h| tab.headers.iter().position(|th| th.trim() == h.trim()))
            .or_else(|| {
                tab.headers
                    .iter()
                    .position(|th| matches!(fold_text(th).as_str(), "post id" | "id"))
            })
            .ok_or_else(|| {
                AppError::validation(format!(
                    "Tab '{}' has no Post ID column mapped; provide an explicit 'rowNumber' (>= 2).",
                    tab.name
                ))
            })?;
        let needle = fold_text(pid);
        let matches: Vec<&SnapshotRow> = tab
            .rows
            .iter()
            .filter(|r| {
                r.cells
                    .get(id_col)
                    .map(|v| fold_text(v) == needle)
                    .unwrap_or(false)
            })
            .collect();
        if matches.is_empty() {
            return Err(AppError::not_found(format!(
                "No row with Post ID '{}' found in tab '{}'.",
                pid, tab.name
            )));
        }
        if matches.len() > 1 {
            let nums: Vec<String> = matches.iter().map(|r| r.number.to_string()).collect();
            return Err(AppError::validation(format!(
                "Post ID '{}' matched multiple rows ({}) in tab '{}'. Specify 'rowNumber' explicitly.",
                pid,
                nums.join(", "),
                tab.name
            )));
        }
        let row = matches[0];
        if row.number < 2 {
            return Err(AppError::validation(
                "Matched row is row 1 (header row) and cannot be overwritten.",
            ));
        }
        return Ok((row.number, Some(pid.to_string()), Some(row)));
    }

    Err(AppError::validation(
        "Each cell update requires either 'rowNumber' (>= 2) or 'postId'.",
    ))
}

/// Creates a tenant-scoped, approval-gated Google Sheet edit proposal (`pending`) without mutating
/// the live Google Sheet until an owner/admin approves it.
pub fn execute_content_tracker_propose_edit(
    repos: &Repos,
    ctx: &ToolContext,
    args: &Value,
) -> AppResult<ToolOutput> {
    let (source, tabs) = resolve_source(repos, &ctx.company_id, args)?;
    let requested_tab = args
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(source.tab.as_str());
    let tab = tabs
        .iter()
        .find(|t| t.name == requested_tab || fold_text(&t.name) == fold_text(requested_tab))
        .ok_or_else(|| {
            let tab_names: Vec<&str> = tabs.iter().map(|t| t.name.as_str()).collect();
            AppError::validation(format!(
                "Tab '{}' not found in '{}'. Available tabs: {}.",
                requested_tab,
                source.website,
                tab_names.join(", ")
            ))
        })?;
    if tab.headers.is_empty() {
        return Err(AppError::validation(format!(
            "Tab '{}' has no header row and cannot be edited safely.",
            tab.name
        )));
    }

    let operation = args
        .get("operation")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::validation(
                "Missing 'operation'. Use 'update_cells' or 'append_row'.",
            )
        })?;
    let summary = args
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Missing required 'summary' describing this edit."))?;
    let summary = truncate_str(summary, 240);
    let reason = args
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let reason = truncate_str(reason, 1_500);

    let (changes_json, preview_lines, change_count) = match operation {
        "update_cells" => {
            let updates = args
                .get("updates")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    AppError::validation(
                        "Operation 'update_cells' requires a non-empty 'updates' array.",
                    )
                })?;
            if updates.is_empty() {
                return Err(AppError::validation("'updates' must contain at least 1 cell change."));
            }
            if updates.len() > MAX_PROPOSED_CELLS {
                return Err(AppError::validation(format!(
                    "At most {MAX_PROPOSED_CELLS} cell updates are allowed per proposal (got {}). Split into smaller proposals.",
                    updates.len()
                )));
            }

            let mut changes: Vec<SheetCellChange> = Vec::with_capacity(updates.len());
            let mut seen_cells: BTreeSet<String> = BTreeSet::new();
            let mut lines: Vec<String> = Vec::with_capacity(updates.len());
            for (idx, item) in updates.iter().enumerate() {
                let row_number = item
                    .get("rowNumber")
                    .and_then(Value::as_u64)
                    .map(|n| u32::try_from(n).unwrap_or(0));
                let post_id = item.get("postId").and_then(Value::as_str);
                let column_raw = item
                    .get("column")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        AppError::validation(format!("updates[{idx}] is missing 'column'."))
                    })?;
                let value_raw = item
                    .get("value")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        AppError::validation(format!(
                            "updates[{idx}] is missing string 'value'."
                        ))
                    })?;
                if value_raw.chars().count() > MAX_CELL_VALUE_CHARS {
                    return Err(AppError::validation(format!(
                        "updates[{idx}] value exceeds {MAX_CELL_VALUE_CHARS} characters."
                    )));
                }
                let (col_index, header_name) = resolve_column_index(&source, tab, column_raw)?;
                let (resolved_row_num, resolved_post_id, existing_row) =
                    resolve_target_row(&source, tab, row_number, post_id)?;
                let a1_cell = format_a1_cell(&tab.name, col_index, resolved_row_num);
                if !seen_cells.insert(a1_cell.clone()) {
                    return Err(AppError::validation(format!(
                        "Duplicate cell target '{a1_cell}' inside the same proposal."
                    )));
                }
                let before_value = existing_row
                    .and_then(|r| r.cells.get(col_index))
                    .cloned()
                    .unwrap_or_default();
                if before_value == value_raw {
                    return Err(AppError::validation(format!(
                        "Cell {a1_cell} ('{header_name}') already equals the proposed value."
                    )));
                }
                lines.push(format!(
                    "- {a1_cell} ({header_name}): \"{}\" -> \"{}\"",
                    truncate_str(&before_value, 80),
                    truncate_str(value_raw, 80),
                ));
                changes.push(SheetCellChange {
                    row_number: resolved_row_num,
                    post_id: resolved_post_id,
                    column: header_name,
                    col_index,
                    a1_cell,
                    before_value,
                    after_value: value_raw.to_string(),
                });
            }
            let json_str = serde_json::to_string(&changes)
                .map_err(|_| AppError::internal("Failed to serialize cell changes."))?;
            (json_str, lines, changes.len())
        }
        "append_row" => {
            let rows_raw = args
                .get("rows")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    AppError::validation(
                        "Operation 'append_row' requires a non-empty 'rows' array of column->value objects.",
                    )
                })?;
            if rows_raw.is_empty() {
                return Err(AppError::validation("'rows' must contain at least 1 row."));
            }
            if rows_raw.len() > MAX_PROPOSED_APPEND_ROWS {
                return Err(AppError::validation(format!(
                    "At most {MAX_PROPOSED_APPEND_ROWS} rows can be appended per proposal (got {}).",
                    rows_raw.len()
                )));
            }

            let mut append_rows: Vec<SheetAppendRow> = Vec::with_capacity(rows_raw.len());
            let mut lines: Vec<String> = Vec::with_capacity(rows_raw.len());
            for (idx, row_val) in rows_raw.iter().enumerate() {
                let obj = row_val.as_object().ok_or_else(|| {
                    AppError::validation(format!(
                        "rows[{idx}] must be an object mapping column names to string values."
                    ))
                })?;
                if obj.is_empty() {
                    return Err(AppError::validation(format!(
                        "rows[{idx}] must include at least one column value."
                    )));
                }
                let mut ordered = vec![String::new(); tab.headers.len()];
                let mut by_col: BTreeMap<String, String> = BTreeMap::new();
                for (k, v) in obj {
                    let text = match v {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        Value::Null => String::new(),
                        _ => {
                            return Err(AppError::validation(format!(
                                "rows[{idx}].{k} must be a string, number, or boolean."
                            )));
                        }
                    };
                    if text.chars().count() > MAX_CELL_VALUE_CHARS {
                        return Err(AppError::validation(format!(
                            "rows[{idx}].{k} exceeds {MAX_CELL_VALUE_CHARS} characters."
                        )));
                    }
                    let (col_index, header_name) = resolve_column_index(&source, tab, k)?;
                    ordered[col_index] = text.clone();
                    by_col.insert(header_name, text);
                }
                let preview = by_col
                    .iter()
                    .take(4)
                    .map(|(k, v)| format!("{k}: {}", truncate_str(v, 50)))
                    .collect::<Vec<_>>()
                    .join(" | ");
                lines.push(format!("- New row #{}: {preview}", idx + 1));
                append_rows.push(SheetAppendRow {
                    values_by_column: by_col,
                    ordered_values: ordered,
                });
            }
            let json_str = serde_json::to_string(&append_rows)
                .map_err(|_| AppError::internal("Failed to serialize appended rows."))?;
            (json_str, lines, append_rows.len())
        }
        other => {
            return Err(AppError::validation(format!(
                "Unsupported operation '{other}'. Use 'update_cells' or 'append_row'."
            )));
        }
    };

    let proposal = repos.create_sheet_proposal(CreateSheetProposalInput {
        company_id: ctx.company_id.clone(),
        source_id: source.id.clone(),
        conversation_id: ctx.conversation_id.clone(),
        task_id: ctx.task_id.clone(),
        proposed_by_role: ctx.agent.role.clone(),
        proposed_by_user_id: ctx.actor_user_id.clone(),
        operation: operation.to_string(),
        tab_name: tab.name.clone(),
        summary: summary.clone(),
        reason: reason.clone(),
        changes_json,
    })?;

    let _ = repos.notifications.observe_sheet_proposal_pending(
        &ctx.company_id,
        &proposal.id,
        &source.website,
        &tab.name,
        &summary,
        &ctx.agent.role,
    );

    let oauth_connected = repos
        .accounting
        .find_integration_by_kind(&ctx.company_id, "google-sheets")
        .ok()
        .flatten()
        .is_some();

    let mut content_lines = vec![
        format!(
            "Created pending Google Sheet edit proposal `{}` ({operation}, {change_count} item(s)) on {} -> tab '{}'.",
            proposal.id, source.website, tab.name
        ),
        format!("Summary: {summary}"),
        String::new(),
        "Proposed diff (NOT YET written to Google Sheets — awaiting owner/admin approval):".to_string(),
    ];
    content_lines.extend(preview_lines);
    if !oauth_connected {
        content_lines.push(String::new());
        content_lines.push(
            "Note: This company has not connected Google Sheets OAuth yet. The owner/admin must connect Google Sheets in Settings -> Integrations before approving the write.".to_string(),
        );
    }
    content_lines.push(String::new());
    content_lines.push(
        "Tell the user they can review the Before -> After diff and click 'Approve & Write to Google Sheet' directly in this Chat or in SEO Content Plan (/noi-dung). Once approved, the snapshot refreshes automatically.".to_string(),
    );

    Ok(ToolOutput {
        content: content_lines.join("\n"),
        is_error: false,
        data: Some(json!({
            "proposalId": proposal.id,
            "sourceId": source.id,
            "website": source.website,
            "tabName": tab.name,
            "operation": operation,
            "status": proposal.status,
            "changeCount": change_count,
            "oauthConnected": oauth_connected,
        })),
    })
}

fn action_list(repos: &Repos, company_id: &str) -> AppResult<ToolOutput> {
    let sources = repos.content_sources(company_id)?;
    if sources.is_empty() {
        return Ok(ToolOutput {
            content: "No Google Sheets editorial trackers are connected for this company yet. Ask an owner/admin to connect one in Website content."
                .to_string(),
            is_error: false,
            data: Some(json!([])),
        });
    }
    let mut lines = vec![format!("Connected editorial trackers ({}):", sources.len())];
    let mut items = Vec::with_capacity(sources.len());
    for s in &sources {
        let mode = if s.ymyl { "YMYL/Legal ON" } else { "Standard" };
        lines.push(format!(
            "- [{}] {} ({}, tab: '{}', mode: {}, updated: {})",
            s.id, s.website, s.kind, s.tab, mode, s.updated
        ));
        items.push(json!({
            "id": s.id,
            "website": s.website,
            "kind": s.kind,
            "tab": s.tab,
            "ymyl": s.ymyl,
            "updated": s.updated,
        }));
    }
    Ok(ToolOutput {
        content: lines.join("\n"),
        is_error: false,
        data: Some(Value::Array(items)),
    })
}

fn resolve_source(
    repos: &Repos,
    company_id: &str,
    args: &Value,
) -> AppResult<(Source, Vec<SnapshotTab>)> {
    let source_id = args
        .get("sourceId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let website = args
        .get("website")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let id = if let Some(sid) = source_id {
        sid.to_string()
    } else {
        let all = repos.content_sources(company_id)?;
        if all.is_empty() {
            return Err(AppError::not_found(
                "No content trackers are connected for this company.",
            ));
        }
        if let Some(site) = website {
            let needle = fold_text(site);
            all.into_iter()
                .find(|s| fold_text(&s.website) == needle)
                .map(|s| s.id)
                .ok_or_else(|| {
                    AppError::not_found(format!(
                        "No connected content tracker matches website '{site}'."
                    ))
                })?
        } else if all.len() == 1 {
            all[0].id.clone()
        } else {
            let choices: Vec<String> = all
                .iter()
                .map(|s| format!("{} ({})", s.id, s.website))
                .collect();
            return Err(AppError::validation(format!(
                "Multiple content trackers exist. Specify 'sourceId' or 'website'. Available: {}",
                choices.join(", ")
            )));
        }
    };

    let (source, raw_snapshot) = repos.content_source(company_id, &id)?;
    let tabs: Vec<SnapshotTab> = serde_json::from_str(&raw_snapshot)
        .map_err(|_| AppError::internal("Invalid cached content source snapshot."))?;
    Ok((source, tabs))
}

fn action_tabs(repos: &Repos, company_id: &str, args: &Value) -> AppResult<ToolOutput> {
    let (source, tabs) = resolve_source(repos, company_id, args)?;
    let tab_filter = args
        .get("tab")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(target_name) = tab_filter {
        let tab = find_tab(&tabs, target_name).ok_or_else(|| {
            AppError::not_found(format!(
                "Tab '{target_name}' not found in tracker '{}'.",
                source.website
            ))
        })?;
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .map(fold_text)
            .filter(|q| !q.is_empty());
        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(25)
            .clamp(1, MAX_ROWS_PER_PAGE as u64) as usize;

        let matched: Vec<&SnapshotRow> = tab
            .rows
            .iter()
            .filter(|row| {
                query
                    .as_ref()
                    .map(|q| fold_text(&row.cells.join(" ")).contains(q))
                    .unwrap_or(true)
            })
            .collect();
        let total = matched.len();
        let slice: Vec<&SnapshotRow> = matched.into_iter().skip(offset).take(limit).collect();

        let mut lines = vec![format!(
            "Tracker '{}' | Tab '{}' | {} matching rows (showing {}..{})",
            source.website,
            tab.name,
            total,
            offset + usize::from(!slice.is_empty()),
            offset + slice.len()
        )];
        lines.push(format!("Headers: {}", tab.headers.join(" | ")));
        for row in &slice {
            let pairs: Vec<String> = tab
                .headers
                .iter()
                .enumerate()
                .filter_map(|(i, h)| {
                    let v = row.cells.get(i).map(|s| s.trim()).unwrap_or("");
                    if h.trim().is_empty() || v.is_empty() {
                        None
                    } else {
                        Some(format!("{h}: {}", truncate_str(v, 180)))
                    }
                })
                .collect();
            lines.push(format!("Row #{}: {}", row.number, pairs.join(" ; ")));
        }

        return Ok(ToolOutput {
            content: truncate_str(&lines.join("\n"), MAX_OUTPUT_CHARS),
            is_error: false,
            data: Some(json!({
                "sourceId": source.id,
                "website": source.website,
                "ymyl": source.ymyl,
                "tab": tab.name,
                "headers": tab.headers,
                "totalRows": total,
                "offset": offset,
                "rows": slice,
            })),
        });
    }

    let mut lines = vec![format!(
        "Tracker '{}' ({}, main tab: '{}', ymyl: {}, {} tabs):",
        source.website,
        source.kind,
        source.tab,
        source.ymyl,
        tabs.len()
    )];
    let summary: Vec<Value> = tabs
        .iter()
        .map(|t| {
            lines.push(format!(
                "- '{}' ({} rows): {}",
                t.name,
                t.rows.len(),
                t.headers
                    .iter()
                    .filter(|h| !h.trim().is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            json!({
                "name": t.name,
                "rowCount": t.rows.len(),
                "headers": t.headers,
            })
        })
        .collect();

    Ok(ToolOutput {
        content: truncate_str(&lines.join("\n"), MAX_OUTPUT_CHARS),
        is_error: false,
        data: Some(json!({
            "sourceId": source.id,
            "website": source.website,
            "ymyl": source.ymyl,
            "tabs": summary,
        })),
    })
}

fn action_entry(repos: &Repos, company_id: &str, args: &Value) -> AppResult<ToolOutput> {
    let (source, tabs) = resolve_source(repos, company_id, args)?;
    let post_id = args
        .get("postId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::validation("Missing required parameter 'postId' for action 'entry'.")
        })?;

    let main_tab = tabs
        .iter()
        .find(|t| t.name == source.tab)
        .ok_or_else(|| AppError::internal("Mapped main tab missing from snapshot."))?;

    let id_col = mapped_col(main_tab, &source, "id")
        .or_else(|| find_header(main_tab, &["post id", "page id", "id"]));
    let main_row = main_tab
        .rows
        .iter()
        .find(|row| {
            id_col
                .and_then(|idx| row.cells.get(idx))
                .map(|v| v.trim().eq_ignore_ascii_case(post_id))
                .unwrap_or(false)
        })
        .ok_or_else(|| {
            AppError::not_found(format!(
                "Entry '{post_id}' was not found in tab '{}'.",
                main_tab.name
            ))
        })?;

    let kw_counts = keyword_frequency(&source, &tabs);
    let (ocpra_role, ocpra_source) = detect_ocpra_role(&source, main_tab, main_row, &tabs);
    let findings = audit_single_entry(&source, main_tab, main_row, &tabs, &kw_counts);

    let mut related_json = serde_json::Map::new();
    let mut lines = vec![format!(
        "Entry '{}' in '{}' (ymyl: {}, ocpra: {}):",
        post_id,
        source.website,
        source.ymyl,
        ocpra_role
            .map(|r| format!("{r} ({})", ocpra_source.unwrap_or("inferred")))
            .unwrap_or_else(|| "unset".into())
    )];
    lines.push(format!(
        "[{}] Row #{}: {}",
        main_tab.name,
        main_row.number,
        format_row_kv(main_tab, main_row)
    ));

    for tab in &tabs {
        if tab.name == main_tab.name {
            continue;
        }
        let rows = related_rows(&source, main_tab, main_row, tab);
        if !rows.is_empty() {
            lines.push(format!("\n[{}] ({} matching rows):", tab.name, rows.len()));
            for r in &rows {
                lines.push(format!("  Row #{}: {}", r.number, format_row_kv(tab, r)));
            }
            related_json.insert(
                tab.name.clone(),
                Value::Array(rows.iter().map(|r| row_to_json(tab, r)).collect()),
            );
        }
    }

    lines.push(format!("\nSEO SOP Audit ({} findings):", findings.len()));
    for f in &findings {
        lines.push(format!(
            "- [{}][step {}] {}: {}",
            f.severity.to_uppercase(),
            f.step.map(|s| s.to_string()).unwrap_or_else(|| "0".into()),
            f.code,
            f.message
        ));
    }

    Ok(ToolOutput {
        content: truncate_str(&lines.join("\n"), MAX_OUTPUT_CHARS),
        is_error: false,
        data: Some(json!({
            "sourceId": source.id,
            "website": source.website,
            "ymyl": source.ymyl,
            "postId": post_id,
            "ocpraRole": ocpra_role,
            "ocpraSource": ocpra_source,
            "main": row_to_json(main_tab, main_row),
            "related": Value::Object(related_json),
            "findings": findings,
        })),
    })
}

fn action_audit(repos: &Repos, company_id: &str, args: &Value) -> AppResult<ToolOutput> {
    let (source, tabs) = resolve_source(repos, company_id, args)?;
    let main_tab = tabs
        .iter()
        .find(|t| t.name == source.tab)
        .ok_or_else(|| AppError::internal("Mapped main tab missing from snapshot."))?;

    let workbook_findings = audit_workbook(&source, &tabs);
    let kw_counts = keyword_frequency(&source, &tabs);
    let backlink_summary = tabs
        .iter()
        .find(|t| fold_text(&t.name) == "backlink checklist")
        .map(analyze_backlinks);

    let mut entry_reports = Vec::new();
    for row in &main_tab.rows {
        let title = read_mapped(main_tab, &source, row, "title");
        let id = read_mapped(main_tab, &source, row, "id");
        let url = read_mapped(main_tab, &source, row, "url");
        if title.is_empty() && id.is_empty() && url.is_empty() {
            continue;
        }
        let findings = audit_single_entry(&source, main_tab, row, &tabs, &kw_counts);
        let (ocpra_role, ocpra_source) = detect_ocpra_role(&source, main_tab, row, &tabs);
        let blockers = findings.iter().filter(|f| f.severity == "blocker").count();
        let warnings = findings.iter().filter(|f| f.severity == "warning").count();
        entry_reports.push(json!({
            "postId": id,
            "title": title,
            "rowNumber": row.number,
            "ocpraRole": ocpra_role,
            "ocpraSource": ocpra_source,
            "blockers": blockers,
            "warnings": warnings,
            "findings": findings,
        }));
    }

    let mut lines = vec![format!(
        "SEO SOP Audit for '{}' (main tab: '{}', ymyl: {}, {} entries):",
        source.website,
        source.tab,
        source.ymyl,
        entry_reports.len()
    )];
    lines.push(format!(
        "\nWorkbook Health ({} findings):",
        workbook_findings.len()
    ));
    for f in &workbook_findings {
        lines.push(format!(
            "- [{}] {}: {}",
            f.severity.to_uppercase(),
            f.code,
            f.message
        ));
    }

    lines.push("\nPer-Entry SEO Gate Summary:".to_string());
    for report in entry_reports.iter().take(20) {
        let pid = report["postId"].as_str().unwrap_or("");
        let title = report["title"].as_str().unwrap_or("");
        let blockers = report["blockers"].as_u64().unwrap_or(0);
        let warnings = report["warnings"].as_u64().unwrap_or(0);
        lines.push(format!(
            "- {} | {} -> {} blockers, {} warnings",
            if pid.is_empty() { "(no ID)" } else { pid },
            truncate_str(title, 64),
            blockers,
            warnings
        ));
        if let Some(arr) = report["findings"].as_array() {
            for f in arr.iter().filter(|x| x["severity"] == "blocker").take(5) {
                lines.push(format!(
                    "    * BLOCKER [step {}]: {}",
                    f["step"].as_u64().unwrap_or(0),
                    f["message"].as_str().unwrap_or("")
                ));
            }
        }
    }
    if entry_reports.len() > 20 {
        lines.push(format!(
            "... ({} additional entries omitted from text summary; inspect individually via action='entry')",
            entry_reports.len() - 20
        ));
    }

    if let Some(ref bl) = backlink_summary {
        lines.push(format!(
            "\nBacklink Checklist Triage: {} total | {} needs verification | {} truncated URLs | {} off-vertical | {} high/medium priority | {} linked to Post ID",
            bl["total"],
            bl["needsVerification"],
            bl["truncatedUrls"],
            bl["offVertical"],
            bl["highOrMediumPriority"],
            bl["linkedPost"],
        ));
    }

    Ok(ToolOutput {
        content: truncate_str(&lines.join("\n"), MAX_OUTPUT_CHARS),
        is_error: false,
        data: Some(json!({
            "sourceId": source.id,
            "website": source.website,
            "ymyl": source.ymyl,
            "workbookFindings": workbook_findings,
            "entries": entry_reports,
            "backlinks": backlink_summary,
        })),
    })
}

fn audit_workbook(source: &Source, tabs: &[SnapshotTab]) -> Vec<TrackerFinding> {
    let mut findings = Vec::new();

    // 1. Authors tab empty (Phase 0 E-E-A-T foundation).
    if let Some(authors) = find_tab(tabs, "authors") {
        let populated = authors
            .rows
            .iter()
            .filter(|r| r.cells.iter().any(|c| !c.trim().is_empty()))
            .count();
        if populated == 0 {
            findings.push(TrackerFinding {
                severity: if source.ymyl { "blocker" } else { "warning" }.to_string(),
                step: None,
                code: "missing_authors".to_string(),
                message: "Authors tab has 0 contributor profiles; add Author and Reviewer records for E-E-A-T."
                    .to_string(),
                tab: Some(authors.name.clone()),
                row_number: None,
            });
        }
    }

    // 2. Leading/trailing whitespace in tab names.
    let messy_tabs: Vec<String> = tabs
        .iter()
        .filter(|t| t.name != t.name.trim())
        .map(|t| format!("'{}'", t.name))
        .collect();
    if !messy_tabs.is_empty() {
        findings.push(TrackerFinding {
            severity: "warning".to_string(),
            step: None,
            code: "tab_whitespace".to_string(),
            message: format!(
                "Tab names contain leading/trailing whitespace: {}. Trim them in Google Sheets.",
                messy_tabs.join(", ")
            ),
            tab: None,
            row_number: None,
        });
    }

    // 3. Date format mismatch across tabs.
    let mut has_iso = false;
    let mut has_slash = false;
    for tab in tabs {
        for (idx, header) in tab.headers.iter().enumerate() {
            let h = fold_text(header);
            if !h.contains("ngay") && !h.contains("date") {
                continue;
            }
            for row in &tab.rows {
                let v = row.cells.get(idx).map(|s| s.trim()).unwrap_or("");
                if ISO_DATE_RE.is_match(v) {
                    has_iso = true;
                } else if SLASH_DATE_RE.is_match(v) {
                    has_slash = true;
                }
            }
        }
    }
    if has_iso && has_slash {
        findings.push(TrackerFinding {
            severity: "warning".to_string(),
            step: None,
            code: "date_format_mismatch".to_string(),
            message: "Mixed date formats detected across tabs (ISO YYYY-MM-DD and DD/MM/YYYY text). Standardize all date columns to YYYY-MM-DD."
                .to_string(),
            tab: None,
            row_number: None,
        });
    }

    // 4. Missing GSC SEO columns on Performance tab.
    if let Some(perf) = find_tab(tabs, "performance") {
        let headers: Vec<String> = perf.headers.iter().map(|h| fold_text(h)).collect();
        let mut missing = Vec::new();
        if !headers.iter().any(|h| h.contains("impression")) {
            missing.push("Impressions");
        }
        if !headers
            .iter()
            .any(|h| h.contains("position") || h.contains("vi tri"))
        {
            missing.push("Avg. Position");
        }
        if !headers.iter().any(|h| h.contains("index")) {
            missing.push("Indexed?");
        }
        if !missing.is_empty() {
            findings.push(TrackerFinding {
                severity: "warning".to_string(),
                step: Some(7),
                code: "missing_gsc_columns".to_string(),
                message: format!(
                    "Performance tab is missing GSC tracking columns: {}.",
                    missing.join(", ")
                ),
                tab: Some(perf.name.clone()),
                row_number: None,
            });
        }
    }

    // 5. Keyword cannibalization across distinct Post IDs.
    let kw_map = keyword_frequency(source, tabs);
    let duplicates: Vec<String> = kw_map
        .iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(kw, ids)| {
            format!(
                "'{kw}' ({})",
                ids.iter().cloned().collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
    if !duplicates.is_empty() {
        findings.push(TrackerFinding {
            severity: "blocker".to_string(),
            step: Some(1),
            code: "keyword_cannibalization".to_string(),
            message: format!(
                "Duplicate primary keywords detected across posts: {}.",
                duplicates.join("; ")
            ),
            tab: find_tab(tabs, "seo & keywords").map(|t| t.name.clone()),
            row_number: None,
        });
    }

    // 6. Backlink checklist backlog & truncated URLs.
    if let Some(bl_tab) = find_tab(tabs, "backlink checklist") {
        let summary = analyze_backlinks(bl_tab);
        let truncated = summary["truncatedUrls"].as_u64().unwrap_or(0);
        let unverified = summary["needsVerification"].as_u64().unwrap_or(0);
        if truncated > 0 {
            findings.push(TrackerFinding {
                severity: "warning".to_string(),
                step: None,
                code: "backlink_truncated_urls".to_string(),
                message: format!(
                    "Backlink Checklist contains {truncated} suspiciously truncated URLs and {unverified} unverified rows requiring triage."
                ),
                tab: Some(bl_tab.name.clone()),
                row_number: None,
            });
        }
    }

    findings
}

fn audit_single_entry(
    source: &Source,
    main_tab: &SnapshotTab,
    row: &SnapshotRow,
    tabs: &[SnapshotTab],
    kw_counts: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<TrackerFinding> {
    let mut findings = Vec::new();
    let post_id = read_mapped(main_tab, source, row, "id");
    let working_title = read_mapped(main_tab, source, row, "title");
    let category = read_mapped(main_tab, source, row, "category");
    let (ocpra_role, _) = detect_ocpra_role(source, main_tab, row, tabs);
    let tags = read_mapped(main_tab, source, row, "tags");
    let audience = read_mapped(main_tab, source, row, "audience");
    let owner = read_mapped(main_tab, source, row, "owner");
    let stage = read_mapped(main_tab, source, row, "stage");
    let status = read_mapped(main_tab, source, row, "status");
    let pub_url = read_mapped(main_tab, source, row, "url");
    let notes = read_by_aliases(main_tab, row, &["ghi chu", "notes", "note"]);
    let status_norm = fold_text(&format!("{stage} {status}"));
    let is_published = !status_norm.contains("chua dang")
        && !status_norm.contains("chua xuat ban")
        && (status_norm.contains("da dang")
            || status_norm.contains("da xuat ban")
            || status_norm.contains("published")
            || !pub_url.is_empty());
    let past_research = status_norm.contains("brief")
        || status_norm.contains("viet")
        || status_norm.contains("duyet")
        || status_norm.contains("review")
        || status_norm.contains("san sang")
        || is_published;

    // Step 1 & 3: SEO & Keywords
    let seo_tab = find_tab(tabs, "seo & keywords");
    let seo_row = seo_tab.and_then(|t| related_rows(source, main_tab, row, t).into_iter().next());
    let primary_kw = seo_tab
        .zip(seo_row)
        .map(|(t, r)| read_by_aliases(t, r, &["tu khoa chinh", "primary keyword", "focus keyword"]))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| read_mapped(main_tab, source, row, "keyword"));

    if primary_kw.is_empty() {
        findings.push(TrackerFinding {
            severity: "blocker".into(),
            step: Some(1),
            code: "missing_primary_keyword".into(),
            message: "Primary keyword is empty; fill 'Từ khóa chính' in SEO & Keywords.".into(),
            tab: seo_tab.map(|t| t.name.clone()),
            row_number: seo_row.map(|r| r.number),
        });
    } else if let Some(ids) = kw_counts.get(&fold_text(&primary_kw)) {
        if ids.len() > 1 {
            findings.push(TrackerFinding {
                severity: "blocker".into(),
                step: Some(1),
                code: "keyword_cannibalization".into(),
                message: format!(
                    "Primary keyword '{primary_kw}' conflicts with other posts ({}).",
                    ids.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
                tab: seo_tab.map(|t| t.name.clone()),
                row_number: seo_row.map(|r| r.number),
            });
        }
    }

    if let (Some(t), Some(r)) = (seo_tab, seo_row) {
        let serp_val = fold_text(&read_by_aliases(
            t,
            r,
            &["serp da kiem tra?", "serp da kiem tra", "serp checked"],
        ));
        let serp_ok = matches!(
            serp_val.as_str(),
            "da kiem" | "da kiem tra" | "yes" | "true" | "co" | "ok" | "done"
        );
        if !serp_ok {
            findings.push(TrackerFinding {
                severity: if past_research { "blocker" } else { "warning" }.into(),
                step: Some(1),
                code: "serp_not_checked".into(),
                message: "SERP has not been verified yet; complete Top 10 US SERP check before approving brief."
                    .into(),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        }

        let title_tag = read_by_aliases(t, r, &["title tag", "seo title"]);
        let title_len = title_tag.chars().count();
        if title_tag.is_empty() {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "missing_title_tag".into(),
                message: "Title tag is empty (target 50-60 characters).".into(),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        } else {
            if !(35..=65).contains(&title_len) {
                findings.push(TrackerFinding {
                    severity: "warning".into(),
                    step: Some(3),
                    code: "title_tag_length".into(),
                    message: format!(
                        "Title tag length is {title_len} chars (recommended 50-60 chars)."
                    ),
                    tab: Some(t.name.clone()),
                    row_number: Some(r.number),
                });
            }
            if titles_diverge(&working_title, &title_tag) {
                findings.push(TrackerFinding {
                    severity: "warning".into(),
                    step: Some(3),
                    code: "title_intent_mismatch".into(),
                    message: "Title tag diverges from the working title/H1; align Title, Meta, and H1 to one search intent."
                        .into(),
                    tab: Some(t.name.clone()),
                    row_number: Some(r.number),
                });
            }
        }

        let meta = read_by_aliases(t, r, &["meta description"]);
        let meta_len = meta.chars().count();
        if meta.is_empty() {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "missing_meta_description".into(),
                message: "Meta description is empty (target 140-155 characters).".into(),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        } else if !(110..=165).contains(&meta_len) {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "meta_description_length".into(),
                message: format!(
                    "Meta description length is {meta_len} chars (recommended 140-155 chars)."
                ),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        }

        let slug = read_by_aliases(t, r, &["slug", "url slug"]);
        if slug.is_empty() {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "missing_slug".into(),
                message: "Slug is empty; define a concise kebab-case slug (3-6 words, no year)."
                    .into(),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        } else if YEAR_SUFFIX_RE.is_match(&slug) || slug.contains(' ') {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "slug_format".into(),
                message: format!(
                    "Slug '{slug}' should use lowercase kebab-case without hardcoded year segments."
                ),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        }

        let volume_note = fold_text(&read_by_aliases(
            t,
            r,
            &["nguon/ghi chu so lieu", "nguon so lieu", "metrics note"],
        ));
        if volume_note.is_empty() || volume_note.contains("chua co so lieu") {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(3),
                code: "missing_keyword_metrics".into(),
                message: "Keyword volume/KD evidence is missing in 'Nguồn/ghi chú số liệu'.".into(),
                tab: Some(t.name.clone()),
                row_number: Some(r.number),
            });
        }
    } else if seo_tab.is_some() {
        findings.push(TrackerFinding {
            severity: "blocker".into(),
            step: Some(3),
            code: "missing_seo_row".into(),
            message: format!("No linked row found in SEO & Keywords for Post ID '{post_id}'."),
            tab: seo_tab.map(|t| t.name.clone()),
            row_number: None,
        });
    }

    // Step 2: Blog Master taxonomy hygiene
    if category.is_empty() || audience.is_empty() || tags.is_empty() {
        findings.push(TrackerFinding {
            severity: "warning".into(),
            step: Some(2),
            code: "incomplete_taxonomy".into(),
            message: "Ensure Category (1), Tags (2-3), and primary Audience Persona (1) are populated in Blog Master."
                .into(),
            tab: Some(main_tab.name.clone()),
            row_number: Some(row.number),
        });
    }

    // Step 4: Content Briefs + CTA/OCPRA alignment
    if let Some(cb_tab) = find_tab(tabs, "content briefs") {
        if let Some(cb_row) = related_rows(source, main_tab, row, cb_tab)
            .into_iter()
            .next()
        {
            let approved_by = read_by_aliases(
                cb_tab,
                cb_row,
                &["brief duoc duyet boi", "brief approved by"],
            );
            let is_writing = status_norm.contains("dang viet") || status_norm.contains("writing");
            if is_writing && approved_by.is_empty() {
                findings.push(TrackerFinding {
                    severity: "blocker".into(),
                    step: Some(4),
                    code: "brief_unapproved".into(),
                    message: "Drafting started without 'Brief được duyệt bởi' confirmation.".into(),
                    tab: Some(cb_tab.name.clone()),
                    row_number: Some(cb_row.number),
                });
            }
            let cta = read_by_aliases(cb_tab, cb_row, &["cta"]);
            if let Some(role) = ocpra_role {
                if cta_mismatches_ocpra(role, &cta) {
                    findings.push(TrackerFinding {
                        severity: "warning".into(),
                        step: Some(4),
                        code: "cta_ocpra_mismatch".into(),
                        message: format!(
                            "CTA does not match OCPRA role '{role}'; match the next step to the reader's decision state."
                        ),
                        tab: Some(cb_tab.name.clone()),
                        row_number: Some(cb_row.number),
                    });
                }
            }
        } else if past_research {
            findings.push(TrackerFinding {
                severity: "warning".into(),
                step: Some(4),
                code: "missing_content_brief".into(),
                message: format!("No Content Briefs row linked for '{post_id}'."),
                tab: Some(cb_tab.name.clone()),
                row_number: None,
            });
        }
    }

    // Step 5: Review & Approvals + YMYL E-E-A-T checks
    if source.ymyl {
        let authors_tab = find_tab(tabs, "authors");
        let author_count = authors_tab
            .map(|t| {
                t.rows
                    .iter()
                    .filter(|r| r.cells.iter().any(|c| !c.trim().is_empty()))
                    .count()
            })
            .unwrap_or(0);
        let byline_pending =
            fold_text(&notes).contains("byline chua chot") || owner.is_empty() || author_count == 0;
        if byline_pending {
            findings.push(TrackerFinding {
                severity: "blocker".into(),
                step: Some(5),
                code: "ymyl_missing_author".into(),
                message: "YMYL mode requires a verified Author/Reviewer profile in Authors and finalized byline."
                    .into(),
                tab: authors_tab.map(|t| t.name.clone()),
                row_number: Some(row.number),
            });
        }

        if let Some(rev_tab) = find_tab(tabs, "review & approvals") {
            let reviews = related_rows(source, main_tab, row, rev_tab);
            let has_legal_approved = reviews.iter().any(|r| {
                let kind = fold_text(&read_by_aliases(rev_tab, r, &["loai duyet", "review type"]));
                let res = fold_text(&read_by_aliases(rev_tab, r, &["ket qua", "result"]));
                (kind.contains("phap ly") || kind.contains("legal"))
                    && (res.contains("da duyet") || res.contains("approved"))
            });
            let ready_or_live = status_norm.contains("san sang") || is_published;
            if ready_or_live && !has_legal_approved {
                findings.push(TrackerFinding {
                    severity: "blocker".into(),
                    step: Some(5),
                    code: "ymyl_missing_legal_approval".into(),
                    message: "YMYL mode requires an approved Legal Review entry in Review & Approvals before publishing."
                        .into(),
                    tab: Some(rev_tab.name.clone()),
                    row_number: None,
                });
            }
        }
    }

    // Step 6 & 7: Publishing & Performance checks for published posts
    if is_published {
        if let Some(pub_tab) = find_tab(tabs, "publishing & distribution") {
            if related_rows(source, main_tab, row, pub_tab).is_empty() {
                findings.push(TrackerFinding {
                    severity: "warning".into(),
                    step: Some(6),
                    code: "missing_distribution_row".into(),
                    message: "Published article has no distribution/UTM record in Publishing & Distribution."
                        .into(),
                    tab: Some(pub_tab.name.clone()),
                    row_number: None,
                });
            }
        }
        if let Some(perf_tab) = find_tab(tabs, "performance") {
            if related_rows(source, main_tab, row, perf_tab).is_empty() {
                findings.push(TrackerFinding {
                    severity: "warning".into(),
                    step: Some(7),
                    code: "missing_performance_row".into(),
                    message:
                        "Published article has no 14/30/90-day measurement record in Performance."
                            .into(),
                    tab: Some(perf_tab.name.clone()),
                    row_number: None,
                });
            }
        }
    }

    findings
}

fn analyze_backlinks(tab: &SnapshotTab) -> Value {
    let priority_col = find_header(tab, &["uu tien", "priority"]);
    let type_col = find_header(tab, &["loai co hoi", "opportunity type", "category"]);
    let url_col = find_header(tab, &["huong dan chinh thuc", "official guide", "url"]);
    let post_col = find_header(tab, &["post id (neu co)", "post id"]);
    let status_col = find_header(tab, &["trang thai", "status"]);

    let mut total = 0u64;
    let mut needs_verification = 0u64;
    let mut truncated_urls = 0u64;
    let mut off_vertical = 0u64;
    let mut high_or_medium = 0u64;
    let mut linked_post = 0u64;
    let mut truncated_samples = Vec::new();

    for row in &tab.rows {
        if !row.cells.iter().any(|c| !c.trim().is_empty()) {
            continue;
        }
        total += 1;
        let status = status_col
            .and_then(|i| row.cells.get(i))
            .map(|s| fold_text(s))
            .unwrap_or_default();
        let prio = priority_col
            .and_then(|i| row.cells.get(i))
            .map(|s| fold_text(s))
            .unwrap_or_default();
        let kind = type_col
            .and_then(|i| row.cells.get(i))
            .map(|s| fold_text(s))
            .unwrap_or_default();
        let guide = url_col
            .and_then(|i| row.cells.get(i))
            .map(|s| s.trim())
            .unwrap_or("");
        let post = post_col
            .and_then(|i| row.cells.get(i))
            .map(|s| s.trim())
            .unwrap_or("");

        if status.contains("can xac minh") || prio.contains("chua xep hang") {
            needs_verification += 1;
        }
        if matches!(prio.as_str(), "cao" | "vua" | "high" | "medium") {
            high_or_medium += 1;
        }
        if matches!(kind.as_str(), "design" | "developer tools" | "jobs") {
            off_vertical += 1;
        }
        if !post.is_empty() {
            linked_post += 1;
        }
        if is_suspiciously_truncated_url(guide) {
            truncated_urls += 1;
            if truncated_samples.len() < 10 {
                truncated_samples.push(json!({
                    "rowNumber": row.number,
                    "code": row.cells.first().cloned().unwrap_or_default(),
                    "website": row.cells.get(1).cloned().unwrap_or_default(),
                    "url": guide,
                }));
            }
        }
    }

    json!({
        "total": total,
        "needsVerification": needs_verification,
        "truncatedUrls": truncated_urls,
        "offVertical": off_vertical,
        "highOrMediumPriority": high_or_medium,
        "linkedPost": linked_post,
        "truncatedSamples": truncated_samples,
    })
}

fn parse_ocpra_value(raw: &str) -> Option<&'static str> {
    let trimmed = fold_text(raw);
    if trimmed.is_empty() {
        return None;
    }
    let first = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or("");
    match first {
        "o" | "orient" => Some("O"),
        "c" | "choose" => Some("C"),
        "p" | "prove" => Some("P"),
        "r" | "rate" => Some("R"),
        "a" | "act" => Some("A"),
        _ => {
            if trimmed.contains("dinh huong") || trimmed.contains("orient") {
                Some("O")
            } else if trimmed.contains("lua chon") || trimmed.contains("choose") {
                Some("C")
            } else if trimmed.contains("kiem chung") || trimmed.contains("prove") {
                Some("P")
            } else if trimmed.contains("chi phi") || trimmed.contains("rate") {
                Some("R")
            } else if trimmed.contains("hanh dong") || trimmed.contains("act") {
                Some("A")
            } else {
                None
            }
        }
    }
}

fn detect_ocpra_role(
    source: &Source,
    main_tab: &SnapshotTab,
    main_row: &SnapshotRow,
    tabs: &[SnapshotTab],
) -> (Option<&'static str>, Option<&'static str>) {
    let ocpra_aliases = &[
        "ocpra",
        "decision state",
        "trang thai quyet dinh",
        "vai tro ocpra",
        "dln role",
    ];
    let seo_tab = find_tab(tabs, "seo & keywords");
    let seo_row = seo_tab.and_then(|t| {
        related_rows(source, main_tab, main_row, t)
            .into_iter()
            .next()
    });
    let cb_tab = find_tab(tabs, "content briefs");
    let cb_row = cb_tab.and_then(|t| {
        related_rows(source, main_tab, main_row, t)
            .into_iter()
            .next()
    });

    for explicit in [
        seo_tab
            .zip(seo_row)
            .map(|(t, r)| read_by_aliases(t, r, ocpra_aliases)),
        Some(read_by_aliases(main_tab, main_row, ocpra_aliases)),
        cb_tab
            .zip(cb_row)
            .map(|(t, r)| read_by_aliases(t, r, ocpra_aliases)),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(role) = parse_ocpra_value(&explicit) {
            return (Some(role), Some("explicit"));
        }
    }

    let intent = seo_tab
        .zip(seo_row)
        .map(|(t, r)| read_by_aliases(t, r, &["search intent", "intent"]))
        .unwrap_or_default();
    let kind = read_by_aliases(main_tab, main_row, &["loai bai", "content type"]);
    let category = read_mapped(main_tab, source, main_row, "category");
    let title = read_mapped(main_tab, source, main_row, "title");
    let signal = fold_text(&format!("{intent} {kind} {category} {title}"));

    if signal.contains("transactional")
        || signal.contains("request a quote")
        || signal.contains("bao gia")
        || signal.contains("buy now")
        || signal.contains("dat mua")
    {
        (Some("A"), Some("inferred"))
    } else if signal.contains("pricing")
        || signal.contains("cost")
        || signal.contains("chi phi")
        || signal.contains("bang gia")
    {
        (Some("R"), Some("inferred"))
    } else if signal.contains("case study")
        || signal.contains("benchmark")
        || signal.contains("thong so")
        || signal.contains("specification")
        || signal.contains("kiem chung")
    {
        (Some("P"), Some("inferred"))
    } else if signal.contains("commercial")
        || signal.contains("compare")
        || signal.contains("comparison")
        || signal.contains("so sanh")
        || signal.contains(" vs ")
        || signal.contains("alternatives")
    {
        (Some("C"), Some("inferred"))
    } else if !signal.is_empty()
        && (signal.contains("informational")
            || signal.contains("huong dan")
            || signal.contains("guide")
            || signal.contains("how to")
            || signal.contains("faq")
            || signal.contains("explainer")
            || signal.contains("before you act")
            || signal.contains("inside"))
    {
        (Some("O"), Some("inferred"))
    } else {
        (None, None)
    }
}

fn cta_mismatches_ocpra(role: &str, cta: &str) -> bool {
    let text = fold_text(cta);
    match role {
        "O" => {
            if text.is_empty() {
                return false;
            }
            let hard_sell = [
                "buy now",
                "request a quote",
                "get a quote",
                "mua ngay",
                "dat mua ngay",
                "bao gia ngay",
            ]
            .iter()
            .any(|p| text.contains(p));
            let soft_bridge = [
                "compare",
                "guide",
                "checklist",
                "learn",
                "so sanh",
                "tim hieu",
                "start with",
                "xem them",
                "read",
            ]
            .iter()
            .any(|p| text.contains(p));
            hard_sell && !soft_bridge
        }
        "A" => text.is_empty(),
        _ => false,
    }
}

fn content_tokens(text: &str) -> BTreeSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "your", "how", "what", "why", "from", "into", "that", "this",
        "step", "guide", "cac", "cho", "cua", "voi", "nhu", "khi", "trong", "mot",
    ];
    fold_text(text)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| tok.len() >= 3 && !STOP.contains(tok))
        .map(str::to_string)
        .collect()
}

fn titles_diverge(working: &str, title_tag: &str) -> bool {
    let a = content_tokens(working);
    let b = content_tokens(title_tag);
    if a.len() < 3 || b.len() < 3 {
        return false;
    }
    a.is_disjoint(&b)
}

fn is_suspiciously_truncated_url(raw: &str) -> bool {
    let Some(m) = URL_RE.find(raw) else {
        return false;
    };
    let url = m.as_str();
    let len = url.len();
    if !(38..=47).contains(&len) {
        return false;
    }
    let clean_endings = [
        "/", ".html", ".htm", ".php", ".com", ".io", ".net", ".org", ".co", ".ai",
    ];
    !clean_endings.iter().any(|suffix| url.ends_with(suffix))
}

fn keyword_frequency(source: &Source, tabs: &[SnapshotTab]) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let target_tab =
        find_tab(tabs, "seo & keywords").or_else(|| tabs.iter().find(|t| t.name == source.tab));
    let Some(tab) = target_tab else {
        return map;
    };
    let id_col = find_header(tab, &["post id", "page id", "id"]);
    let kw_col = find_header(tab, &["tu khoa chinh", "primary keyword", "focus keyword"]);
    let Some(kw_idx) = kw_col else {
        return map;
    };
    for row in &tab.rows {
        let kw = row
            .cells
            .get(kw_idx)
            .map(|s| fold_text(s))
            .unwrap_or_default();
        if kw.is_empty() {
            continue;
        }
        let id = id_col
            .and_then(|i| row.cells.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("row#{}", row.number));
        map.entry(kw).or_default().insert(id);
    }
    map
}

fn related_rows<'a>(
    source: &Source,
    main_tab: &SnapshotTab,
    main_row: &SnapshotRow,
    tab: &'a SnapshotTab,
) -> Vec<&'a SnapshotRow> {
    let name = fold_text(&tab.name);
    let lookup_val = match name.as_str() {
        "categories" => read_mapped(main_tab, source, main_row, "category"),
        "tag" | "tags" => read_mapped(main_tab, source, main_row, "tags"),
        "audience personas" => read_mapped(main_tab, source, main_row, "audience"),
        "authors" => read_mapped(main_tab, source, main_row, "owner"),
        _ => String::new(),
    };
    if !lookup_val.is_empty() {
        let keys: BTreeSet<String> = lookup_val
            .split([',', ';', '|', '\n'])
            .map(fold_text)
            .filter(|s| !s.is_empty())
            .collect();
        return tab
            .rows
            .iter()
            .filter(|r| r.cells.iter().take(2).any(|c| keys.contains(&fold_text(c))))
            .collect();
    }
    let post_id = read_mapped(main_tab, source, main_row, "id");
    if post_id.is_empty() {
        return Vec::new();
    }
    let id_col = tab.headers.iter().position(|h| {
        let n = fold_text(h);
        n == "post id" || n == "page id" || n.starts_with("post id ") || n.starts_with("page id ")
    });
    match id_col {
        Some(idx) => tab
            .rows
            .iter()
            .filter(|r| {
                r.cells
                    .get(idx)
                    .map(|v| v.trim().eq_ignore_ascii_case(&post_id))
                    .unwrap_or(false)
            })
            .collect(),
        None => Vec::new(),
    }
}

fn find_tab<'a>(tabs: &'a [SnapshotTab], name: &str) -> Option<&'a SnapshotTab> {
    let needle = fold_text(name);
    tabs.iter().find(|t| fold_text(&t.name) == needle)
}

fn find_header(tab: &SnapshotTab, aliases: &[&str]) -> Option<usize> {
    for alias in aliases {
        let needle = fold_text(alias);
        if let Some(pos) = tab.headers.iter().position(|h| fold_text(h) == needle) {
            return Some(pos);
        }
    }
    None
}

fn mapped_col(tab: &SnapshotTab, source: &Source, field: &str) -> Option<usize> {
    let header = source.mapping.get(field)?;
    tab.headers.iter().position(|h| h == header)
}

fn read_mapped(tab: &SnapshotTab, source: &Source, row: &SnapshotRow, field: &str) -> String {
    mapped_col(tab, source, field)
        .and_then(|idx| row.cells.get(idx))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn read_by_aliases(tab: &SnapshotTab, row: &SnapshotRow, aliases: &[&str]) -> String {
    find_header(tab, aliases)
        .and_then(|idx| row.cells.get(idx))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn format_row_kv(tab: &SnapshotTab, row: &SnapshotRow) -> String {
    tab.headers
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let v = row.cells.get(i).map(|s| s.trim()).unwrap_or("");
            if h.trim().is_empty() || v.is_empty() {
                None
            } else {
                Some(format!("{h}: {}", truncate_str(v, 220)))
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn row_to_json(tab: &SnapshotTab, row: &SnapshotRow) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("rowNumber".into(), json!(row.number));
    for (i, h) in tab.headers.iter().enumerate() {
        let key = h.trim();
        let val = row.cells.get(i).map(|s| s.trim()).unwrap_or("");
        if !key.is_empty() && !val.is_empty() {
            map.insert(key.to_string(), json!(val));
        }
    }
    Value::Object(map)
}

/// Folds Vietnamese diacritics and normalizes whitespace/case for reliable header matching.
pub fn fold_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        let mapped = match ch {
            'đ' | 'Đ' => 'd',
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            c if c.is_whitespace() => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
                continue;
            }
            c => c.to_ascii_lowercase(),
        };
        out.push(mapped);
        prev_space = false;
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ma_core::now_iso;
    use ma_db::repos::auth::CreateUserInput;

    fn sample_snapshot() -> String {
        json!([
            {
                "name": "Blog Master",
                "gid": "0",
                "headers": ["Post ID", "Tiêu đề", "Tags", "Category", "Đối tượng đọc", "Từ khóa chính", "Giai đoạn", "Người phụ trách", "Ngày dự kiến đăng", "Trạng thái", "URL bài đã đăng", "Ghi chú"],
                "rows": [
                    {
                        "number": 2,
                        "cells": ["LIA-BLOG-004", "How to Use LIA Module A", "Module A", "Inside LIA", "P01", "how to use LIA Module A", "Lên brief", "Son", "2026-12-15", "Chưa viết - brief chờ duyệt", "", "Byline chưa chốt"]
                    },
                    {
                        "number": 3,
                        "cells": ["LIA-BLOG-005", "Duplicate KW Post", "Module A", "Inside LIA", "P01", "how to use LIA Module A", "Lên brief", "Son", "2026-12-20", "Kế hoạch", "", ""]
                    }
                ]
            },
            {
                "name": "SEO & Keywords",
                "gid": "1",
                "headers": ["Post ID", "Từ khóa chính", "SERP đã kiểm tra?", "Title tag", "Meta description", "Slug", "Nguồn/ghi chú số liệu"],
                "rows": [
                    {
                        "number": 2,
                        "cells": ["LIA-BLOG-004", "how to use LIA Module A", "Chưa", "How to Use LIA Module A: A Step-by-Step Guide and FAQ", "Learn how to describe your situation in LIA Module A, review the response, and ask follow-up questions. Includes a first-message example and FAQ.", "/blog/how-to-use-lia-module-a", "Chưa có số liệu volume"]
                    },
                    {
                        "number": 3,
                        "cells": ["LIA-BLOG-005", "how to use LIA Module A", "Đã kiểm", "Short", "Short meta", "/blog/guide-2026", "Vol: 100"]
                    }
                ]
            },
            {
                "name": "Review & Approvals",
                "gid": "2",
                "headers": ["Post ID", "Loại duyệt", "Ngày gửi duyệt", "Kết quả"],
                "rows": [
                    { "number": 2, "cells": ["LIA-BLOG-004", "Duyệt brief", "10/12/2026", "Chờ duyệt"] }
                ]
            },
            {
                "name": " Publishing & Distribution",
                "gid": "3",
                "headers": ["Post ID", "Website URL"],
                "rows": []
            },
            {
                "name": "Performance",
                "gid": "4",
                "headers": ["Post ID", "Organic sessions"],
                "rows": []
            },
            {
                "name": "Authors",
                "gid": "5",
                "headers": ["Contributor ID", "Tên hiển thị"],
                "rows": []
            },
            {
                "name": "Backlink Checklist",
                "gid": "6",
                "headers": ["Mã việc", "Website", "Ưu tiên", "Loại cơ hội", "Hướng dẫn chính thức", "Post ID (nếu có)", "Trạng thái"],
                "rows": [
                    { "number": 2, "cells": ["BL-03", "LinkedIn", "Cao", "Phân phối bài blog", "https://business.linkedin.com/advertise/linkedin-pages", "LIA-BLOG-004", "Chờ bài xuất bản"] },
                    { "number": 3, "cells": ["BL-14", "Active Search Results", "Chưa xếp hạng", "Design", "https://www.activesearchresults.com/addw", "", "Cần xác minh"] }
                ]
            }
        ])
        .to_string()
    }

    fn setup_repos() -> (Repos, String, String, String) {
        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").unwrap();
        let user = repos
            .auth
            .create_user(CreateUserInput {
                email: "seo@example.test".into(),
                name: "SEO Lead".into(),
                password: "password-123".into(),
                approval_status: "approved".into(),
                is_admin: false,
                account_type: "user".into(),
                must_change_password: false,
            })
            .unwrap();
        let company = repos.auth.create_company("LIA", &user.id).unwrap().id;
        let other = repos.auth.create_company("Other", &user.id).unwrap().id;
        let source = Source {
            id: "src-lia".into(),
            website: "LIA Blog".into(),
            sheet_id: "sheet-123".into(),
            tab: "Blog Master".into(),
            kind: "post".into(),
            mapping: [
                ("id".into(), "Post ID".into()),
                ("title".into(), "Tiêu đề".into()),
                ("tags".into(), "Tags".into()),
                ("category".into(), "Category".into()),
                ("audience".into(), "Đối tượng đọc".into()),
                ("keyword".into(), "Từ khóa chính".into()),
                ("stage".into(), "Giai đoạn".into()),
                ("owner".into(), "Người phụ trách".into()),
                ("date".into(), "Ngày dự kiến đăng".into()),
                ("status".into(), "Trạng thái".into()),
                ("url".into(), "URL bài đã đăng".into()),
            ]
            .into(),
            updated: now_iso(),
            ymyl: true,
        };
        repos
            .add_content_source(&company, &source, &sample_snapshot())
            .unwrap();
        (repos, company, other, source.id)
    }

    #[test]
    fn enforces_tenant_isolation_and_audits_ymyl_and_backlinks() {
        let (repos, company, other, src_id) = setup_repos();

        // Cross-tenant isolation: other company sees zero trackers and gets 404 on explicit sourceId.
        let other_list = execute_content_tracker_read(&repos, &other, &json!({})).unwrap();
        assert_eq!(other_list.data.unwrap().as_array().unwrap().len(), 0);
        assert!(execute_content_tracker_read(
            &repos,
            &other,
            &json!({ "action": "audit", "sourceId": src_id })
        )
        .is_err());

        // Full workbook audit detects all expected Phase 0, cannibalization, YMYL, and backlink findings.
        let audit = execute_content_tracker_read(
            &repos,
            &company,
            &json!({ "action": "audit", "website": "LIA Blog" }),
        )
        .unwrap();
        let data = audit.data.unwrap();
        let wb_codes: Vec<&str> = data["workbookFindings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["code"].as_str())
            .collect();
        assert!(wb_codes.contains(&"missing_authors"));
        assert!(wb_codes.contains(&"tab_whitespace"));
        assert!(wb_codes.contains(&"date_format_mismatch"));
        assert!(wb_codes.contains(&"missing_gsc_columns"));
        assert!(wb_codes.contains(&"keyword_cannibalization"));
        assert!(wb_codes.contains(&"backlink_truncated_urls"));
        assert_eq!(data["backlinks"]["truncatedUrls"], json!(1));
        assert_eq!(data["backlinks"]["offVertical"], json!(1));
        assert_eq!(data["backlinks"]["linkedPost"], json!(1));

        // Entry inspection joins related tabs and flags SERP + YMYL author blockers.
        let entry = execute_content_tracker_read(
            &repos,
            &company,
            &json!({ "action": "entry", "postId": "LIA-BLOG-004" }),
        )
        .unwrap();
        let edata = entry.data.unwrap();
        assert!(edata["related"]["SEO & Keywords"].is_array());
        assert!(edata["related"]["Backlink Checklist"].is_array());
        let ecodes: Vec<&str> = edata["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["code"].as_str())
            .collect();
        assert!(ecodes.contains(&"serp_not_checked"));
        assert!(ecodes.contains(&"ymyl_missing_author"));
        assert!(ecodes.contains(&"keyword_cannibalization"));
        assert_eq!(edata["ocpraRole"], json!("O"));
        assert_eq!(edata["ocpraSource"], json!("inferred"));
    }

    #[test]
    fn detects_ocpra_cta_and_title_intent_mismatches_compatibly() {
        let (repos, company, _, _) = setup_repos();
        let ocpra_snapshot = json!([
            {
                "name": "Blog Master",
                "gid": "0",
                "headers": ["Post ID", "Tiêu đề", "Category", "Tags", "Đối tượng đọc", "Giai đoạn", "Trạng thái"],
                "rows": [
                    { "number": 2, "cells": ["B2B-01", "Understanding Industrial Water Filtration Basics", "Education", "Filtration", "P01", "Lên brief", "Chưa viết"] }
                ]
            },
            {
                "name": "SEO & Keywords",
                "gid": "1",
                "headers": ["Post ID", "Từ khóa chính", "OCPRA", "SERP đã kiểm tra?", "Title tag", "Meta description", "Slug", "Nguồn/ghi chú số liệu"],
                "rows": [
                    { "number": 2, "cells": ["B2B-01", "industrial water filtration basics", "O - Orient", "Đã kiểm", "Request Commercial Fleet Trailer Pricing Today Online", "Learn how commercial fleet buyers evaluate maintenance schedules, filter capacity, and operating reliability before choosing a filtration setup.", "/blog/industrial-water-filtration-basics", "Vol: 120"] }
                ]
            },
            {
                "name": "Content Briefs",
                "gid": "2",
                "headers": ["Post ID", "CTA"],
                "rows": [
                    { "number": 2, "cells": ["B2B-01", "Buy now / Request a quote"] }
                ]
            }
        ])
        .to_string();
        let src = Source {
            id: "src-b2b".into(),
            website: "Northstar".into(),
            sheet_id: "sheet-b2b".into(),
            tab: "Blog Master".into(),
            kind: "post".into(),
            mapping: [
                ("id".into(), "Post ID".into()),
                ("title".into(), "Tiêu đề".into()),
                ("category".into(), "Category".into()),
                ("tags".into(), "Tags".into()),
                ("audience".into(), "Đối tượng đọc".into()),
                ("stage".into(), "Giai đoạn".into()),
                ("status".into(), "Trạng thái".into()),
            ]
            .into(),
            updated: now_iso(),
            ymyl: false,
        };
        repos
            .add_content_source(&company, &src, &ocpra_snapshot)
            .unwrap();

        let entry = execute_content_tracker_read(
            &repos,
            &company,
            &json!({ "action": "entry", "sourceId": "src-b2b", "postId": "B2B-01" }),
        )
        .unwrap();
        let data = entry.data.unwrap();
        assert_eq!(data["ocpraRole"], json!("O"));
        assert_eq!(data["ocpraSource"], json!("explicit"));
        let codes: Vec<&str> = data["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["code"].as_str())
            .collect();
        assert!(codes.contains(&"cta_ocpra_mismatch"));
        assert!(codes.contains(&"title_intent_mismatch"));
    }

    #[test]
    fn a1_notation_handles_wide_columns_and_quoted_tab_names() {
        assert_eq!(col_index_to_a1(0), "A");
        assert_eq!(col_index_to_a1(25), "Z");
        assert_eq!(col_index_to_a1(26), "AA");
        assert_eq!(col_index_to_a1(27), "AB");
        assert_eq!(
            format_a1_cell("SEO & Keywords '26", 2, 12),
            "'SEO & Keywords ''26'!C12"
        );
    }

    #[test]
    fn propose_edit_validates_cells_post_id_append_and_blocks_header_overwrite() {
        let repos = Repos::open(":memory:", "test-secret-0123456789").unwrap();
        let company = repos.auth.create_company_standalone("Acme").unwrap().id;
        let other = repos.auth.create_company_standalone("Other").unwrap().id;
        let snapshot = json!([
            {
                "name": "Blog Master",
                "gid": "0",
                "headers": ["Post ID", "Tiêu đề", "Từ khóa chính", "Trạng thái"],
                "rows": [
                    { "number": 2, "cells": ["P-01", "Bài cũ", "crm spa", "Planned"] }
                ]
            }
        ])
        .to_string();
        let src = Source {
            id: "src-1".into(),
            website: "acme.vn".into(),
            sheet_id: "sheet-1".into(),
            tab: "Blog Master".into(),
            kind: "post".into(),
            mapping: [
                ("id".into(), "Post ID".into()),
                ("title".into(), "Tiêu đề".into()),
                ("keyword".into(), "Từ khóa chính".into()),
                ("status".into(), "Trạng thái".into()),
            ]
            .into(),
            updated: now_iso(),
            ymyl: false,
        };
        repos.add_content_source(&company, &src, &snapshot).unwrap();

        repos
            .team
            .upsert_agent_def(ma_db::repos::team::UpsertAgentDefInput {
                role: "marketing-leader".into(),
                name: "Leader".into(),
                description: String::new(),
                system_prompt: String::new(),
                default_skills: vec![],
                default_tools: vec!["content_tracker_propose_edit".into()],
                is_leader: true,
            })
            .unwrap();
        repos.team.ensure_presets_for_company(&company).unwrap();
        let agent = repos
            .team
            .resolve_agent(&company, "marketing-leader")
            .unwrap();
        let ctx = ToolContext {
            company_id: company.clone(),
            actor_user_id: None,
            agent,
            task_id: None,
            conversation_id: None,
        };

        // Row 1 overwrite must be rejected.
        assert!(execute_content_tracker_propose_edit(
            &repos,
            &ctx,
            &json!({
                "sourceId": "src-1",
                "operation": "update_cells",
                "summary": "Bad header edit",
                "updates": [{ "rowNumber": 1, "column": "status", "value": "Done" }]
            }),
        )
        .is_err());

        // Cross-tenant sourceId must fail.
        let other_ctx = ToolContext {
            company_id: other,
            ..ctx.clone()
        };
        assert!(execute_content_tracker_propose_edit(
            &repos,
            &other_ctx,
            &json!({
                "sourceId": "src-1",
                "operation": "update_cells",
                "summary": "Cross tenant",
                "updates": [{ "postId": "P-01", "column": "status", "value": "Writing" }]
            }),
        )
        .is_err());

        // Valid update_cells resolved via postId + mapped column name `status`.
        let out = execute_content_tracker_propose_edit(
            &repos,
            &ctx,
            &json!({
                "sourceId": "src-1",
                "operation": "update_cells",
                "summary": "Move P-01 to Writing",
                "reason": "Brief approved",
                "updates": [{ "postId": "P-01", "column": "status", "value": "Writing" }]
            }),
        )
        .unwrap();
        assert!(!out.is_error);
        let proposal_id = out.data.unwrap()["proposalId"].as_str().unwrap().to_string();
        let saved = repos
            .find_sheet_proposal(&company, &proposal_id)
            .unwrap()
            .unwrap();
        assert_eq!(saved.status, "pending");
        let changes: Vec<SheetCellChange> = serde_json::from_str(&saved.changes_json).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].a1_cell, "'Blog Master'!D2");
        assert_eq!(changes[0].before_value, "Planned");
        assert_eq!(changes[0].after_value, "Writing");

        // Valid append_row aligns values to sheet header order.
        let append_out = execute_content_tracker_propose_edit(
            &repos,
            &ctx,
            &json!({
                "sourceId": "src-1",
                "operation": "append_row",
                "summary": "Add new pillar article P-02",
                "rows": [{ "id": "P-02", "title": "Hướng dẫn chọn CRM", "status": "Planned" }]
            }),
        )
        .unwrap();
        let append_id = append_out.data.unwrap()["proposalId"]
            .as_str()
            .unwrap()
            .to_string();
        let append_saved = repos
            .find_sheet_proposal(&company, &append_id)
            .unwrap()
            .unwrap();
        let rows: Vec<SheetAppendRow> = serde_json::from_str(&append_saved.changes_json).unwrap();
        assert_eq!(
            rows[0].ordered_values,
            vec!["P-02", "Hướng dẫn chọn CRM", "", "Planned"]
        );
    }
}
