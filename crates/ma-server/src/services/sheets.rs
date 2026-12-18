//! Read-only import of anonymously accessible Google Sheets. No browser credentials.
use calamine::{Data, Reader, SheetVisible, Xlsx};
use ma_core::{AppError, AppResult};
use ma_db::Repos;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use reqwest::{redirect::Policy, Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, io::Cursor, time::Duration};

const DEFAULT_SHEETS_API_BASE: &str = "https://sheets.googleapis.com";

#[derive(Serialize, Deserialize)]
pub(crate) struct Row {
    pub(crate) number: u32,
    pub(crate) cells: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Tab {
    pub name: String,
    gid: Option<String>,
    pub headers: Vec<String>,
    pub(crate) rows: Vec<Row>,
}

fn invalid() -> AppError {
    AppError::validation("Expected a Google Sheets link").with_key("content.invalid")
}
fn unreadable() -> AppError {
    AppError::validation("Cannot read public spreadsheet").with_key("content.unreadable")
}
fn large() -> AppError {
    AppError::validation("Spreadsheet exceeds import limits").with_key("content.large")
}

pub(crate) fn sheet_id(raw: &str) -> AppResult<String> {
    let url = Url::parse(raw.trim()).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host_str() != Some("docs.google.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    let pattern=Regex::new(r"^/spreadsheets/(?:u/[0-9]+/)?d/([a-zA-Z0-9_-]{10,180})(?:/(?:edit|view|preview|copy|htmlview)?)?/?$").unwrap();
    pattern
        .captures(url.path())
        .map(|c| c[1].to_owned())
        .ok_or_else(invalid)
}

async fn download(client: &Client, url: String, limit: usize) -> AppResult<Vec<u8>> {
    let mut res = client
        .get(url)
        .send()
        .await
        .map_err(|_| unreadable())?
        .error_for_status()
        .map_err(|_| unreadable())?;
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| unreadable())? {
        if data.len() + chunk.len() > limit {
            return Err(large());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

// XLSX sheetId is sequential, unrelated to Google's gid. Resolve names from the
// public tab switcher. Never evaluate script or assume tab order when unavailable.
fn tab_ids(html: &str) -> BTreeMap<String, String> {
    let item = Regex::new(
        r#"items\.push\(\{name:\s*("(?:[^"\\]|\\.)*"),\s*pageUrl:[^\n}]*?gid:\s*"(-?[0-9]+)""#,
    )
    .unwrap();
    let escape = Regex::new(r"\\x([a-fA-F0-9]{2})").unwrap();
    item.captures_iter(html)
        .filter_map(|m| {
            let escaped = escape.replace_all(&m[1], r"\u00$1");
            let name = serde_json::from_str::<String>(&escaped).ok()?;
            Some((name, m[2].to_owned()))
        })
        .collect()
}

fn cell_text(cell: Data) -> String {
    if let Data::DateTime(time) = &cell {
        if !time.is_duration() {
            if let Some(dt) = time.as_datetime() {
                return dt
                    .format(if dt.time() == chrono::NaiveTime::MIN {
                        "%Y-%m-%d"
                    } else {
                        "%Y-%m-%d %H:%M:%S"
                    })
                    .to_string();
            }
        }
    }
    cell.to_string()
}

fn parse(bytes: Vec<u8>, html: &str) -> AppResult<Vec<Tab>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|_| unreadable())?;
    if zip.len() > 1500 {
        return Err(large());
    }
    let mut size = 0u64;
    for i in 0..zip.len() {
        size = size.saturating_add(zip.by_index(i).map_err(|_| unreadable())?.size());
        if size > 64 * 1024 * 1024 {
            return Err(large());
        }
    }
    drop(zip);
    let mut book = Xlsx::new(Cursor::new(bytes)).map_err(|_| unreadable())?;
    let ids = tab_ids(html);
    let mut tabs = Vec::new();
    let mut text_size = 0;
    let mut total_cells = 0;
    for sheet in book.sheets_metadata().to_vec() {
        if sheet.visible != SheetVisible::Visible {
            continue;
        }
        let name = sheet.name;
        let mut reader = book
            .worksheet_cells_reader(&name)
            .map_err(|_| unreadable())?;
        let mut records = BTreeMap::<u32, Vec<String>>::new();
        while let Some(cell) = reader.next_cell().map_err(|_| unreadable())? {
            let (r, c) = cell.get_position();
            let value = cell_text(cell.get_value().clone().into());
            if value.trim().is_empty() {
                continue;
            }
            text_size += value.len();
            if c >= 256 || text_size > 6 * 1024 * 1024 {
                return Err(large());
            }
            let row = records.entry(r + 1).or_default();
            let len = c as usize + 1;
            if len > row.len() {
                total_cells += len - row.len();
                if total_cells > 250_000 {
                    return Err(large());
                }
                row.resize(len, String::new());
            }
            row[c as usize] = value;
        }
        let headers = records
            .pop_first()
            .map(|(_, cells)| cells)
            .unwrap_or_default();
        let rows = records
            .into_iter()
            .map(|(number, cells)| Row { number, cells })
            .collect();
        tabs.push(Tab {
            gid: ids.get(&name).cloned(),
            name,
            headers,
            rows,
        });
    }
    if tabs.iter().all(|t| t.headers.is_empty()) {
        return Err(unreadable());
    }
    Ok(tabs)
}

/// Parses a Google Sheets REST API v4 `spreadsheets.get?includeGridData=true` response
/// into the canonical `Tab` model while enforcing the same cell and payload limits.
pub(crate) fn parse_sheets_api_json(payload: &Value) -> AppResult<Vec<Tab>> {
    let sheets = payload
        .get("sheets")
        .and_then(Value::as_array)
        .ok_or_else(unreadable)?;
    let mut tabs = Vec::new();
    let mut text_size = 0usize;
    let mut total_cells = 0usize;

    for sheet in sheets {
        let Some(props) = sheet.get("properties") else {
            continue;
        };
        if props
            .get("hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(name) = props.get("title").and_then(Value::as_str) else {
            continue;
        };
        let gid = props
            .get("sheetId")
            .and_then(|v| v.as_i64().map(|n| n.to_string()));
        let mut records = BTreeMap::<u32, Vec<String>>::new();
        if let Some(grid_data) = sheet.get("data").and_then(Value::as_array) {
            if let Some(row_data) = grid_data
                .first()
                .and_then(|g| g.get("rowData"))
                .and_then(Value::as_array)
            {
                for (r_idx, row_val) in row_data.iter().enumerate() {
                    let Some(values) = row_val.get("values").and_then(Value::as_array) else {
                        continue;
                    };
                    for (c_idx, cell) in values.iter().enumerate() {
                        let text = cell
                            .get("formattedValue")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if text.trim().is_empty() {
                            continue;
                        }
                        text_size += text.len();
                        if c_idx >= 256 || text_size > 6 * 1024 * 1024 {
                            return Err(large());
                        }
                        let row = records.entry(r_idx as u32 + 1).or_default();
                        let len = c_idx + 1;
                        if len > row.len() {
                            total_cells += len - row.len();
                            if total_cells > 250_000 {
                                return Err(large());
                            }
                            row.resize(len, String::new());
                        }
                        row[c_idx] = text.to_string();
                    }
                }
            }
        }
        let headers = records
            .pop_first()
            .map(|(_, cells)| cells)
            .unwrap_or_default();
        let rows = records
            .into_iter()
            .map(|(number, cells)| Row { number, cells })
            .collect();
        tabs.push(Tab {
            name: name.to_string(),
            gid,
            headers,
            rows,
        });
    }
    if tabs.iter().all(|t| t.headers.is_empty()) {
        return Err(unreadable());
    }
    Ok(tabs)
}

async fn fetch_sheets_api_with_token(
    client: &Client,
    api_base: &str,
    sheet_id: &str,
    access_token: &str,
) -> Result<Value, u16> {
    let base = api_base.trim_end_matches('/');
    let url = format!(
        "{base}/v4/spreadsheets/{sheet_id}?includeGridData=true&fields=sheets(properties(title,sheetId,hidden),data.rowData.values.formattedValue)"
    );
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(22))
        .send()
        .await
        .map_err(|_| 0u16)?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(status);
    }
    resp.json::<Value>().await.map_err(|_| 502u16)
}

async fn post_sheets_api_with_token(
    client: &Client,
    url: &str,
    access_token: &str,
    body: &Value,
) -> Result<Value, (u16, String)> {
    let resp = client
        .post(url)
        .bearer_auth(access_token)
        .json(body)
        .timeout(Duration::from_secs(22))
        .send()
        .await
        .map_err(|e| (0u16, e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err((status, text));
    }
    serde_json::from_str::<Value>(&text).map_err(|_| (502u16, "Invalid Google Sheets JSON response.".to_string()))
}

struct GoogleSheetsOAuth {
    integration_kind: String,
    integration_name: String,
    cfg: Map<String, Value>,
    access_token: String,
}

fn load_google_sheets_oauth(repos: &Repos, company_id: &str) -> AppResult<GoogleSheetsOAuth> {
    let rec = repos
        .accounting
        .find_integration_by_kind(company_id, "google-sheets")?
        .ok_or_else(|| {
            AppError::conflict(
                "Writing to Google Sheets requires connecting the Google Sheets OAuth integration in Settings -> Integrations.",
            )
            .with_key("content.writeRequiresOauth")
        })?;
    let Some(Value::Object(cfg)) = repos.accounting.decrypt_integration_config(&rec)? else {
        return Err(AppError::conflict(
            "Google Sheets OAuth integration has no valid credentials. Reconnect in Settings -> Integrations.",
        )
        .with_key("content.writeRequiresOauth"));
    };
    let access_token = cfg
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::conflict(
                "Google Sheets OAuth token is missing. Reconnect Google Sheets in Settings -> Integrations.",
            )
            .with_key("content.writeRequiresOauth")
        })?;
    Ok(GoogleSheetsOAuth {
        integration_kind: rec.kind,
        integration_name: rec.name,
        cfg,
        access_token,
    })
}

async fn try_refresh_and_persist_token(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    oauth: &mut GoogleSheetsOAuth,
) -> Option<String> {
    let cid = oauth.cfg.get("clientId").and_then(Value::as_str)?;
    let csec = oauth.cfg.get("clientSecret").and_then(Value::as_str)?;
    let rt = oauth.cfg.get("refreshToken").and_then(Value::as_str)?;
    let new_token = refresh_google_access_token(client, cid, csec, rt).await?;
    oauth.cfg.insert("accessToken".into(), json!(new_token));
    oauth.access_token = new_token.clone();
    let _ = repos.accounting.upsert_integration(
        company_id,
        &oauth.integration_kind,
        &oauth.integration_name,
        &Value::Object(oauth.cfg.clone()),
        "connected",
    );
    Some(new_token)
}

fn map_google_write_error(status: u16, detail: &str) -> AppError {
    let safe_detail = detail.chars().take(240).collect::<String>();
    match status {
        401 => AppError::conflict(
            "Google Sheets OAuth session expired. Reconnect Google Sheets in Settings -> Integrations.",
        )
        .with_key("content.writeAuthExpired"),
        403 => AppError::conflict(
            "Connected Google account does not have Editor permission on this spreadsheet.",
        )
        .with_key("content.writeForbidden"),
        404 => AppError::not_found("Google Sheet not found or inaccessible.")
            .with_key("content.writeNotFound"),
        429 => AppError::tool_error("Google Sheets API rate limit exceeded. Try again shortly."),
        0 => AppError::tool_error(format!("Could not reach Google Sheets API: {safe_detail}")),
        _ => AppError::tool_error(format!(
            "Google Sheets write failed (HTTP {status}): {safe_detail}"
        )),
    }
}

/// Looks up the current formatted cell value at `(tab_name, row_number, col_index)` inside parsed tabs.
pub(crate) fn cell_at(
    tabs: &[Tab],
    tab_name: &str,
    row_number: u32,
    col_index: usize,
) -> Option<String> {
    let tab = tabs.iter().find(|t| t.name == tab_name)?;
    let row = tab.rows.iter().find(|r| r.number == row_number)?;
    row.cells.get(col_index).cloned()
}

/// Reads the authoritative live Google Sheet using the company's connected `google-sheets` OAuth
/// integration (never falling back to anonymous public export).
pub(crate) async fn read_live_for_write(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    sheet_id: &str,
    api_base: Option<&str>,
) -> AppResult<Vec<Tab>> {
    let base = api_base.unwrap_or(DEFAULT_SHEETS_API_BASE);
    let mut oauth = load_google_sheets_oauth(repos, company_id)?;
    let payload = match fetch_sheets_api_with_token(client, base, sheet_id, &oauth.access_token)
        .await
    {
        Ok(v) => v,
        Err(401) => {
            let new_token = try_refresh_and_persist_token(client, repos, company_id, &mut oauth)
                .await
                .ok_or_else(|| map_google_write_error(401, "token refresh failed"))?;
            fetch_sheets_api_with_token(client, base, sheet_id, &new_token)
                .await
                .map_err(|status| map_google_write_error(status, "after token refresh"))?
        }
        Err(status) => return Err(map_google_write_error(status, "live sheet read")),
    };
    parse_sheets_api_json(&payload)
}

/// Writes an atomic batch of A1 cell updates to Google Sheets with `valueInputOption=RAW`
/// (preventing spreadsheet formula injection).
pub(crate) async fn write_batch_cells(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    sheet_id: &str,
    updates: &[(String, String)],
    api_base: Option<&str>,
) -> AppResult<Value> {
    let base = api_base.unwrap_or(DEFAULT_SHEETS_API_BASE).trim_end_matches('/');
    let url = format!("{base}/v4/spreadsheets/{sheet_id}/values:batchUpdate");
    let data: Vec<Value> = updates
        .iter()
        .map(|(a1, val)| {
            json!({
                "range": a1,
                "majorDimension": "ROWS",
                "values": [[val]],
            })
        })
        .collect();
    let body = json!({
        "valueInputOption": "RAW",
        "data": data,
    });
    let mut oauth = load_google_sheets_oauth(repos, company_id)?;
    match post_sheets_api_with_token(client, &url, &oauth.access_token, &body).await {
        Ok(val) => Ok(val),
        Err((401, _)) => {
            let new_token = try_refresh_and_persist_token(client, repos, company_id, &mut oauth)
                .await
                .ok_or_else(|| map_google_write_error(401, "token refresh failed"))?;
            post_sheets_api_with_token(client, &url, &new_token, &body)
                .await
                .map_err(|(st, msg)| map_google_write_error(st, &msg))
        }
        Err((st, msg)) => Err(map_google_write_error(st, &msg)),
    }
}

/// Appends new rows at the end of `tab_name` using `valueInputOption=RAW` and `insertDataOption=INSERT_ROWS`.
pub(crate) async fn append_tab_rows(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    sheet_id: &str,
    tab_name: &str,
    rows: &[Vec<String>],
    api_base: Option<&str>,
) -> AppResult<Value> {
    let base = api_base.unwrap_or(DEFAULT_SHEETS_API_BASE).trim_end_matches('/');
    let raw_range = format!("{}!A1", ma_tools::content_tracker::quote_sheet_tab(tab_name));
    let encoded_range = utf8_percent_encode(&raw_range, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "{base}/v4/spreadsheets/{sheet_id}/values/{encoded_range}:append?valueInputOption=RAW&insertDataOption=INSERT_ROWS"
    );
    let body = json!({
        "majorDimension": "ROWS",
        "values": rows,
    });
    let mut oauth = load_google_sheets_oauth(repos, company_id)?;
    match post_sheets_api_with_token(client, &url, &oauth.access_token, &body).await {
        Ok(val) => Ok(val),
        Err((401, _)) => {
            let new_token = try_refresh_and_persist_token(client, repos, company_id, &mut oauth)
                .await
                .ok_or_else(|| map_google_write_error(401, "token refresh failed"))?;
            post_sheets_api_with_token(client, &url, &new_token, &body)
                .await
                .map_err(|(st, msg)| map_google_write_error(st, &msg))
        }
        Err((st, msg)) => Err(map_google_write_error(st, &msg)),
    }
}

async fn refresh_google_access_token(
    client: &Client,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Option<String> {
    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .timeout(Duration::from_secs(15))
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    body.get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Reads a Google Sheet using the company's connected `google-sheets` OAuth integration
/// when available (supporting private spreadsheets with automatic token refresh), and
/// falls back seamlessly to the anonymous public XLSX export.
pub(crate) async fn read_for_company(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    id: &str,
) -> AppResult<Vec<Tab>> {
    read_for_company_with_base(client, repos, company_id, id, None).await
}

pub(crate) async fn read_for_company_with_base(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    id: &str,
    api_base: Option<&str>,
) -> AppResult<Vec<Tab>> {
    let base = api_base.unwrap_or(DEFAULT_SHEETS_API_BASE);
    if let Ok(mut oauth) = load_google_sheets_oauth(repos, company_id) {
        let api_res = fetch_sheets_api_with_token(client, base, id, &oauth.access_token).await;
        let payload = match api_res {
            Ok(v) => Some(v),
            Err(401) => {
                if let Some(new_token) =
                    try_refresh_and_persist_token(client, repos, company_id, &mut oauth).await
                {
                    fetch_sheets_api_with_token(client, base, id, &new_token)
                        .await
                        .ok()
                } else {
                    None
                }
            }
            Err(_) => None,
        };
        if let Some(json_val) = payload {
            if let Ok(tabs) = parse_sheets_api_json(&json_val) {
                return Ok(tabs);
            }
        }
    }
    read(id).await
}

pub(crate) async fn read(id: &str) -> AppResult<Vec<Tab>> {
    static IMPORTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _permit = IMPORTS.acquire().await.map_err(|_| unreadable())?;
    let client = Client::builder()
        .timeout(Duration::from_secs(22))
        .redirect(Policy::custom(|a| {
            let u = a.url();
            if a.previous().len() < 5
                && u.scheme() == "https"
                && u.port().is_none()
                && u.host_str().is_some_and(|h| {
                    h == "docs.google.com" || h.ends_with(".googleusercontent.com")
                })
            {
                a.follow()
            } else {
                a.error("Invalid redirect")
            }
        }))
        .build()
        .map_err(|_| unreadable())?;
    let base = format!("https://docs.google.com/spreadsheets/d/{id}");
    let (book, html) = tokio::join!(
        download(
            &client,
            format!("{base}/export?format=xlsx"),
            10 * 1024 * 1024
        ),
        download(&client, format!("{base}/htmlview"), 2 * 1024 * 1024)
    );
    let bytes = book?;
    tokio::task::spawn_blocking(move || {
        parse(bytes, &String::from_utf8_lossy(&html.unwrap_or_default()))
    })
    .await
    .map_err(|_| unreadable())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn only_google_spreadsheets_are_accepted() {
        assert_eq!(
            sheet_id("https://docs.google.com/spreadsheets/u/1/d/example_123-45/edit?gid=3#gid=3")
                .unwrap(),
            "example_123-45"
        );
        for link in [
            "http://docs.google.com/spreadsheets/d/example_123-45/edit",
            "https://docs.google.com.example.org/spreadsheets/d/example_123-45/edit",
            "https://docs.google.com/document/d/example_123-45/edit",
            "https://docs.google.com/spreadsheets/d/abc%2F1234567890/edit",
        ] {
            assert!(sheet_id(link).is_err());
        }
        assert!(parse(b"<html>Sign in</html>".to_vec(), "").is_err());
    }
    #[test]
    fn reads_sparse_rows_and_google_tab_ids() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in [
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="SEO &amp; Keywords" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row r="2"><c r="A2" t="str"><v>Post ID</v></c><c r="C2" t="str"><v>Title</v></c></row><row r="6"><c r="A6" t="str"><v>A</v></c><c r="C6" t="str"><v>Example</v></c></row></sheetData></worksheet>"#,
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        let data = zip.finish().unwrap().into_inner();
        let tabs=parse(data.clone(),r#"items.push({name: "SEO \x26 Keywords", pageUrl: "example", gid: "345",initialSheet: false});"#).unwrap();
        assert_eq!(tabs[0].gid.as_deref(), Some("345"));
        assert_eq!(tabs[0].headers, ["Post ID", "", "Title"]);
        assert_eq!(tabs[0].rows[0].number, 6);
        assert_eq!(tabs[0].rows[0].cells, ["A", "", "Example"]);
        assert!(parse(data, "").unwrap()[0].gid.is_none());
    }
    #[test]
    fn parses_google_sheets_api_v4_json_and_skips_hidden_tabs() {
        let payload = json!({
            "sheets": [
                {
                    "properties": { "title": "Hidden", "sheetId": 9, "hidden": true },
                    "data": [{ "rowData": [{ "values": [{ "formattedValue": "Secret" }] }] }]
                },
                {
                    "properties": { "title": "Blog Master", "sheetId": 42, "hidden": false },
                    "data": [{
                        "rowData": [
                            { "values": [{ "formattedValue": "Post ID" }, {}, { "formattedValue": "Title" }] },
                            {},
                            { "values": [{ "formattedValue": "P-01" }, {}, { "formattedValue": "Private Plan" }] }
                        ]
                    }]
                }
            ]
        });
        let tabs = parse_sheets_api_json(&payload).unwrap();
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].name, "Blog Master");
        assert_eq!(tabs[0].gid.as_deref(), Some("42"));
        assert_eq!(tabs[0].headers, ["Post ID", "", "Title"]);
        assert_eq!(tabs[0].rows.len(), 1);
        assert_eq!(tabs[0].rows[0].number, 3);
        assert_eq!(tabs[0].rows[0].cells, ["P-01", "", "Private Plan"]);
    }
}
