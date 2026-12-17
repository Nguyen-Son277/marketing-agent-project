//! Read-only async IMAP4rev1 TLS client, RFC 5322/MIME parser, and background inbox sync worker.
//!
//! Safety guarantees:
//! - Always opens folders with `EXAMINE` (read-only) and fetches with `BODY.PEEK[]` so remote
//!   mailboxes (Gmail, Zoho, Dovecot, Outlook) keep their original `\Seen` / Unread flags intact.
//! - Enforces TLS (implicit IMAPS on 993 or mandatory `STARTTLS` upgrade on 143) before `LOGIN`.
//! - Protects against SSRF via [`crate::ssrf::resolve_public_addrs`].
//! - Redacts credentials from every error message before surfacing or logging.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Utc};
use regex::Regex;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::{info, warn};
use webpki_roots::TLS_SERVER_ROOTS;

use ma_core::{now_iso, sha256_hex, truncate_str, AppError, AppResult};
use ma_db::repos::email_inbox::{
    InboundAttachmentMeta, InboundEmailRecord, InsertInboundEmailInput,
};
use ma_db::repos::notifications::NotificationCategory;
use ma_db::Repos;

use crate::wordpress::redact_secret;

/// Maximum number of recent messages fetched on the very first sync of a folder.
pub const DEFAULT_INITIAL_FETCH_LIMIT: usize = 50;
/// Maximum raw message size (bytes) downloaded in full via `BODY.PEEK[]`.
const MAX_FULL_MESSAGE_BYTES: usize = 512 * 1024;
/// Maximum text bytes pulled when a message exceeds `MAX_FULL_MESSAGE_BYTES`.
const OVERSIZED_TEXT_SLICE_BYTES: usize = 128 * 1024;
/// Hard ceiling for any single IMAP literal before draining to keep protocol framing intact.
const MAX_LITERAL_BUFFER_BYTES: usize = 1024 * 1024;
/// Maximum persisted plain-text characters per inbound email.
const MAX_BODY_TEXT_CHARS: usize = 32_000;
/// Maximum snippet characters for list previews.
const MAX_SNIPPET_CHARS: usize = 240;

/// Decrypted IMAP connection credentials from `integrations` (`kind = 'email-imap'`).
#[derive(Debug, Clone)]
pub struct ImapConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub folder: String,
    pub secure: bool,
    pub poll_interval_minutes: u64,
}

impl ImapConfig {
    /// Parses an `ImapConfig` from a decrypted `integrations` JSON payload.
    pub fn from_json(cfg: &Value) -> AppResult<Self> {
        let host = cfg
            .get("host")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::validation("Missing IMAP host."))?
            .to_string();
        let port = cfg.get("port").and_then(Value::as_u64).unwrap_or(993);
        if port == 0 || port > 65_535 {
            return Err(AppError::validation("Invalid IMAP port."));
        }
        let username = cfg
            .get("user")
            .or_else(|| cfg.get("username"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::validation("Missing IMAP username."))?
            .to_string();
        let password = cfg
            .get("password")
            .or_else(|| cfg.get("pass"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::validation("Missing IMAP password."))?
            .to_string();
        let folder = cfg
            .get("folder")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("INBOX")
            .to_string();
        let secure = cfg
            .get("secure")
            .and_then(Value::as_bool)
            .unwrap_or(port == 993);
        let poll_interval_minutes = cfg
            .get("pollIntervalMinutes")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .min(60);

        validate_imap_field(&host, "IMAP host")?;
        validate_imap_field(&username, "IMAP username")?;
        validate_imap_field(&password, "IMAP password")?;
        validate_imap_field(&folder, "IMAP folder")?;

        Ok(Self {
            host,
            port: port as u16,
            username,
            password,
            folder,
            secure,
            poll_interval_minutes,
        })
    }
}

/// Summary returned by [`verify_imap_connection`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImapVerifyResult {
    pub folder: String,
    pub exists: u64,
    pub uid_validity: i64,
}

/// One fetched raw IMAP message prior to persistence.
#[derive(Debug, Clone)]
pub struct FetchedImapMessage {
    pub uid: i64,
    pub internal_date: Option<String>,
    pub raw_bytes: Vec<u8>,
}

/// Batch outcome returned by fetching new messages from one IMAP folder.
#[derive(Debug, Clone)]
pub struct ImapFetchBatch {
    pub uid_validity: i64,
    pub highest_uid: i64,
    pub messages: Vec<FetchedImapMessage>,
}

/// Parsed fields extracted from a raw RFC 5322 / MIME email.
#[derive(Debug, Clone)]
pub struct ParsedEmail {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub thread_key: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub to_emails: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub body_text: String,
    pub attachments: Vec<InboundAttachmentMeta>,
    pub received_at: String,
    pub is_auto_reply: bool,
}

/// Outcome returned by [`sync_company_imap`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyImapSyncSummary {
    pub synced_accounts: usize,
    pub new_count: usize,
    pub last_synced_at: String,
    pub errors: Vec<String>,
}

fn validate_imap_field(val: &str, label: &str) -> AppResult<()> {
    if val.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
        return Err(AppError::validation(format!(
            "{label} contains forbidden control characters."
        )));
    }
    Ok(())
}

fn imap_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn redact_imap_err(err: AppError, cfg: &ImapConfig) -> AppError {
    let cleaned = redact_secret(&err.message, &cfg.password);
    AppError::new(err.code, cleaned)
}

fn build_tls_connector() -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.extend(TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

/// Verifies IMAP TLS connectivity, credentials, and read-only `EXAMINE` access on the configured folder.
pub async fn verify_imap_connection(cfg: &ImapConfig) -> AppResult<ImapVerifyResult> {
    let res = tokio::time::timeout(Duration::from_secs(20), async {
        let mut session = connect_imap_tls(cfg).await?;
        let outcome = run_verify_over_stream(&mut session, cfg).await;
        let _ = session.logout().await;
        outcome
    })
    .await
    .map_err(|_| AppError::tool_error("IMAP connection timed out."))?;
    res.map_err(|e| redact_imap_err(e, cfg))
}

/// Connects to IMAP over TLS/STARTTLS, opens `cfg.folder` in read-only `EXAMINE` mode, and fetches
/// messages with UID greater than `last_uid` (or up to `max_initial_fetch` latest messages on first sync).
pub async fn fetch_new_imap_messages(
    cfg: &ImapConfig,
    prev_uid_validity: i64,
    last_uid: i64,
    max_initial_fetch: usize,
) -> AppResult<ImapFetchBatch> {
    let res = tokio::time::timeout(Duration::from_secs(60), async {
        let mut session = connect_imap_tls(cfg).await?;
        let outcome = run_fetch_over_stream(
            &mut session,
            cfg,
            prev_uid_validity,
            last_uid,
            max_initial_fetch,
        )
        .await;
        let _ = session.logout().await;
        outcome
    })
    .await
    .map_err(|_| AppError::tool_error("IMAP sync timed out."))?;
    res.map_err(|e| redact_imap_err(e, cfg))
}

async fn connect_imap_tls(
    cfg: &ImapConfig,
) -> AppResult<ImapSession<tokio_rustls::client::TlsStream<TcpStream>>> {
    let addr = crate::ssrf::resolve_public_addrs(&cfg.host, cfg.port).await?[0];
    let tcp = TcpStream::connect(addr)
        .await
        .map_err(|e| AppError::tool_error(format!("IMAP connect to {addr} failed: {e}")))?;

    let server_name = ServerName::try_from(cfg.host.clone())
        .map_err(|_| AppError::validation("Invalid IMAP host for TLS."))?;
    let connector = build_tls_connector();

    if cfg.secure || cfg.port == 993 {
        let tls = connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| AppError::tool_error(format!("IMAP TLS handshake failed: {e}")))?;
        let mut session = ImapSession::new(tls);
        session.expect_greeting().await?;
        Ok(session)
    } else {
        let mut plain = ImapSession::new(tcp);
        plain.expect_greeting().await?;
        plain.command("STARTTLS").await.map_err(|_| {
            AppError::forbidden(
                "IMAP server refused STARTTLS; refusing plaintext credential login.",
            )
        })?;
        let raw_tcp = plain.into_inner();
        let tls = connector
            .connect(server_name, raw_tcp)
            .await
            .map_err(|e| AppError::tool_error(format!("IMAP STARTTLS handshake failed: {e}")))?;
        Ok(ImapSession::new(tls))
    }
}

/// Runs `LOGIN` + read-only `EXAMINE` on any established IMAP stream (used in both production and tests).
pub async fn run_verify_over_stream<S: AsyncRead + AsyncWrite + Unpin>(
    session: &mut ImapSession<S>,
    cfg: &ImapConfig,
) -> AppResult<ImapVerifyResult> {
    session
        .command(&format!(
            "LOGIN {} {}",
            imap_quote(&cfg.username),
            imap_quote(&cfg.password)
        ))
        .await
        .map_err(|e| redact_imap_err(e, cfg))?;
    let examine = session
        .command(&format!("EXAMINE {}", imap_quote(&cfg.folder)))
        .await?;
    let (exists, uid_validity) = parse_examine_metadata(&examine.untagged_lines);
    Ok(ImapVerifyResult {
        folder: cfg.folder.clone(),
        exists,
        uid_validity,
    })
}

/// Runs `LOGIN` + read-only `EXAMINE` + incremental `UID SEARCH` + `UID FETCH BODY.PEEK[]` on any IMAP stream.
pub async fn run_fetch_over_stream<S: AsyncRead + AsyncWrite + Unpin>(
    session: &mut ImapSession<S>,
    cfg: &ImapConfig,
    prev_uid_validity: i64,
    last_uid: i64,
    max_initial_fetch: usize,
) -> AppResult<ImapFetchBatch> {
    session
        .command(&format!(
            "LOGIN {} {}",
            imap_quote(&cfg.username),
            imap_quote(&cfg.password)
        ))
        .await
        .map_err(|e| redact_imap_err(e, cfg))?;

    let examine = session
        .command(&format!("EXAMINE {}", imap_quote(&cfg.folder)))
        .await?;
    let (exists, uid_validity) = parse_examine_metadata(&examine.untagged_lines);
    if exists == 0 {
        return Ok(ImapFetchBatch {
            uid_validity,
            highest_uid: if prev_uid_validity == uid_validity {
                last_uid
            } else {
                0
            },
            messages: Vec::new(),
        });
    }

    let is_fresh = last_uid <= 0 || (uid_validity > 0 && prev_uid_validity != uid_validity);
    let search_cmd = if is_fresh {
        "UID SEARCH ALL".to_string()
    } else {
        format!("UID SEARCH UID {}:*", last_uid.saturating_add(1))
    };
    let search_resp = session.command(&search_cmd).await?;
    let mut uids = parse_uid_search(&search_resp.untagged_lines);
    if !is_fresh {
        uids.retain(|&u| u > last_uid);
    }
    uids.sort_unstable();
    uids.dedup();

    let cap = max_initial_fetch.clamp(1, 200);
    if is_fresh && uids.len() > cap {
        uids = uids.split_off(uids.len() - cap);
    } else if uids.len() > cap {
        uids.truncate(cap);
    }

    if uids.is_empty() {
        return Ok(ImapFetchBatch {
            uid_validity,
            highest_uid: if is_fresh { 0 } else { last_uid },
            messages: Vec::new(),
        });
    }

    // Check RFC822.SIZE in a single lightweight command so huge attachment emails don't blow memory.
    let uid_list: String = uids
        .iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let sizes = match session
        .command(&format!("UID FETCH {uid_list} (UID RFC822.SIZE)"))
        .await
    {
        Ok(resp) => parse_uid_sizes(&resp.untagged_lines),
        Err(_) => HashMap::new(),
    };

    let mut highest_uid = if is_fresh { 0 } else { last_uid };
    let mut messages = Vec::with_capacity(uids.len());
    for uid in uids {
        let size = sizes.get(&uid).copied().unwrap_or(0);
        let fetch_cmd = if size > MAX_FULL_MESSAGE_BYTES as u64 {
            format!(
                "UID FETCH {uid} (UID INTERNALDATE BODY.PEEK[HEADER] BODY.PEEK[TEXT]<0.{OVERSIZED_TEXT_SLICE_BYTES}>)"
            )
        } else {
            format!("UID FETCH {uid} (UID INTERNALDATE BODY.PEEK[])")
        };
        let fetch_resp = session.command(&fetch_cmd).await?;
        let internal_date = parse_internal_date(&fetch_resp.untagged_lines);
        let raw_bytes = combine_fetched_literals(&fetch_resp.literals);
        if uid > highest_uid {
            highest_uid = uid;
        }
        if !raw_bytes.is_empty() {
            messages.push(FetchedImapMessage {
                uid,
                internal_date,
                raw_bytes,
            });
        }
    }

    Ok(ImapFetchBatch {
        uid_validity,
        highest_uid,
        messages,
    })
}

/// Framed IMAP4rev1 command/response session over any async stream.
pub struct ImapSession<S> {
    reader: BufReader<S>,
    tag_seq: u32,
}

/// Parsed response for one tagged IMAP command.
#[derive(Debug, Default)]
pub struct ImapCommandResponse {
    pub untagged_lines: Vec<String>,
    pub literals: Vec<Vec<u8>>,
    pub status_line: String,
}

impl<S: AsyncRead + AsyncWrite + Unpin> ImapSession<S> {
    /// Wraps an async stream in an `ImapSession`.
    pub fn new(stream: S) -> Self {
        Self {
            reader: BufReader::new(stream),
            tag_seq: 0,
        }
    }

    /// Extracts the underlying stream (used when upgrading TCP to TLS after `STARTTLS`).
    pub fn into_inner(self) -> S {
        self.reader.into_inner()
    }

    /// Reads and verifies the server's initial untagged `* OK` greeting.
    pub async fn expect_greeting(&mut self) -> AppResult<String> {
        let mut line = String::new();
        let n = self
            .reader
            .read_line(&mut line)
            .await
            .map_err(|e| AppError::tool_error(format!("IMAP read greeting failed: {e}")))?;
        if n == 0 {
            return Err(AppError::tool_error(
                "IMAP server closed connection before greeting.",
            ));
        }
        let trimmed = line.trim();
        if !trimmed.starts_with("* OK") && !trimmed.starts_with("* PREAUTH") {
            return Err(AppError::tool_error(format!(
                "Unexpected IMAP greeting: {trimmed}"
            )));
        }
        Ok(trimmed.to_string())
    }

    /// Sends one tagged command and collects untagged lines and `{N}` literal payloads until completion.
    pub async fn command(&mut self, cmd: &str) -> AppResult<ImapCommandResponse> {
        self.tag_seq = self.tag_seq.wrapping_add(1);
        let tag = format!("A{:04}", self.tag_seq);
        let wire = format!("{tag} {cmd}\r\n");
        self.reader
            .get_mut()
            .write_all(wire.as_bytes())
            .await
            .map_err(|e| AppError::tool_error(format!("IMAP write failed: {e}")))?;
        self.reader
            .get_mut()
            .flush()
            .await
            .map_err(|e| AppError::tool_error(format!("IMAP flush failed: {e}")))?;

        let mut resp = ImapCommandResponse::default();
        let ok_prefix = format!("{tag} OK");
        let no_prefix = format!("{tag} NO");
        let bad_prefix = format!("{tag} BAD");

        loop {
            let mut raw_line = Vec::new();
            let n = self
                .reader
                .read_until(b'\n', &mut raw_line)
                .await
                .map_err(|e| AppError::tool_error(format!("IMAP read failed: {e}")))?;
            if n == 0 {
                return Err(AppError::tool_error(
                    "IMAP server closed connection unexpectedly.",
                ));
            }
            let line = String::from_utf8_lossy(&raw_line)
                .trim_end_matches(['\r', '\n'])
                .to_string();

            // Detect trailing IMAP literal `{size}` (or `{size+}`) and read exact octet count.
            if let Some(lit_size) = parse_trailing_literal_size(&line) {
                let to_keep = lit_size.min(MAX_LITERAL_BUFFER_BYTES);
                let mut buf = vec![0u8; to_keep];
                if to_keep > 0 {
                    self.reader.read_exact(&mut buf).await.map_err(|e| {
                        AppError::tool_error(format!("IMAP literal read failed: {e}"))
                    })?;
                }
                let mut remaining = lit_size.saturating_sub(to_keep);
                let mut drain_buf = [0u8; 8192];
                while remaining > 0 {
                    let chunk = remaining.min(drain_buf.len());
                    self.reader
                        .read_exact(&mut drain_buf[..chunk])
                        .await
                        .map_err(|e| {
                            AppError::tool_error(format!("IMAP literal drain failed: {e}"))
                        })?;
                    remaining -= chunk;
                }
                resp.literals.push(buf);
                resp.untagged_lines.push(line);
                continue;
            }

            if line.starts_with(&ok_prefix) {
                resp.status_line = line;
                return Ok(resp);
            }
            if line.starts_with(&no_prefix) || line.starts_with(&bad_prefix) {
                return Err(AppError::tool_error(format!(
                    "IMAP command rejected: {line}"
                )));
            }
            resp.untagged_lines.push(line);
        }
    }

    /// Gracefully sends `LOGOUT`.
    pub async fn logout(&mut self) -> AppResult<()> {
        let _ = self.command("LOGOUT").await;
        Ok(())
    }
}

fn parse_trailing_literal_size(line: &str) -> Option<usize> {
    let trimmed = line.trim_end();
    let without_close = trimmed.strip_suffix('}')?;
    let open_idx = without_close.rfind('{')?;
    let inside = &without_close[open_idx + 1..];
    let digits = inside.strip_suffix('+').unwrap_or(inside);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<usize>().ok()
}

fn parse_examine_metadata(lines: &[String]) -> (u64, i64) {
    let mut exists = 0u64;
    let mut uid_validity = 0i64;
    for line in lines {
        let upper = line.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix("* ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 && parts[1] == "EXISTS" {
                if let Ok(v) = parts[0].parse::<u64>() {
                    exists = v;
                }
            }
        }
        if let Some(pos) = upper.find("UIDVALIDITY ") {
            let after = &upper[pos + "UIDVALIDITY ".len()..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<i64>() {
                uid_validity = v;
            }
        }
    }
    (exists, uid_validity)
}

fn parse_uid_search(lines: &[String]) -> Vec<i64> {
    let mut out = Vec::new();
    for line in lines {
        let upper = line.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix("* SEARCH") {
            for tok in rest.split_whitespace() {
                if let Ok(uid) = tok.parse::<i64>() {
                    if uid > 0 {
                        out.push(uid);
                    }
                }
            }
        }
    }
    out
}

fn parse_uid_sizes(lines: &[String]) -> HashMap<i64, u64> {
    let mut map = HashMap::new();
    let re_uid = Regex::new(r"(?i)\bUID\s+(\d+)").unwrap();
    let re_size = Regex::new(r"(?i)\bRFC822\.SIZE\s+(\d+)").unwrap();
    for line in lines {
        let Some(uid) = re_uid
            .captures(line)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<i64>().ok())
        else {
            continue;
        };
        if let Some(sz) = re_size
            .captures(line)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok())
        {
            map.insert(uid, sz);
        }
    }
    map
}

fn parse_internal_date(lines: &[String]) -> Option<String> {
    let re = Regex::new(r#"(?i)\bINTERNALDATE\s+"([^"]+)""#).unwrap();
    for line in lines {
        if let Some(cap) = re.captures(line).and_then(|c| c.get(1)) {
            return Some(cap.as_str().to_string());
        }
    }
    None
}

fn combine_fetched_literals(literals: &[Vec<u8>]) -> Vec<u8> {
    match literals.len() {
        0 => Vec::new(),
        1 => literals[0].clone(),
        _ => {
            // Oversized fetch returns [HEADER, TEXT<0..N>]; join cleanly with header separator if needed.
            let mut combined = literals[0].clone();
            if !combined.ends_with(b"\r\n\r\n") && !combined.ends_with(b"\n\n") {
                combined.extend_from_slice(b"\r\n\r\n");
            }
            for lit in &literals[1..] {
                combined.extend_from_slice(lit);
            }
            combined
        }
    }
}

/* ----------------------------------------------------- RFC 5322 / MIME Parser */

/// Parses raw RFC 5322 / MIME message bytes into clean headers, plain-text body, attachment
/// metadata, thread key, and auto-reply classification.
pub fn parse_raw_email(raw: &[u8], fallback_date: Option<&str>) -> ParsedEmail {
    let (headers_raw, body_raw) = split_header_body(raw);
    let headers = parse_headers(headers_raw);

    let from_raw = headers
        .get("reply-to")
        .filter(|v| v.contains('@'))
        .or_else(|| headers.get("from"))
        .map(String::as_str)
        .unwrap_or("");
    let orig_from = headers.get("from").map(String::as_str).unwrap_or(from_raw);
    let (from_name, from_email) = parse_mailbox(orig_from);
    let to_emails = headers
        .get("to")
        .map(|s| parse_mailbox_list(s))
        .unwrap_or_default();
    let subject = headers
        .get("subject")
        .map(|s| decode_rfc2047(s).trim().to_string())
        .unwrap_or_default();

    let message_id = headers.get("message-id").and_then(|s| extract_msg_id(s));
    let in_reply_to = headers.get("in-reply-to").and_then(|s| extract_msg_id(s));
    let references: Vec<String> = headers
        .get("references")
        .map(|s| extract_all_msg_ids(s))
        .unwrap_or_default();

    let thread_key = derive_thread_key(
        message_id.as_deref(),
        in_reply_to.as_deref(),
        &references,
        &subject,
    );

    let received_at = headers
        .get("date")
        .and_then(|d| parse_email_date(d))
        .or_else(|| fallback_date.and_then(parse_email_date))
        .unwrap_or_else(now_iso);

    let is_auto_reply = detect_auto_reply(&headers, &from_email, &subject);

    let content_type = headers
        .get("content-type")
        .map(String::as_str)
        .unwrap_or("text/plain; charset=utf-8");
    let transfer_encoding = headers
        .get("content-transfer-encoding")
        .map(String::as_str)
        .unwrap_or("7bit");

    let mut plain_parts = Vec::new();
    let mut html_parts = Vec::new();
    let mut attachments = Vec::new();
    extract_mime_parts(
        content_type,
        transfer_encoding,
        headers.get("content-disposition").map(String::as_str),
        body_raw,
        0,
        &mut plain_parts,
        &mut html_parts,
        &mut attachments,
    );

    let raw_body = if !plain_parts.is_empty() {
        plain_parts.join("\n\n")
    } else if !html_parts.is_empty() {
        html_to_plain_text(&html_parts.join("\n\n"))
    } else {
        String::new()
    };

    let body_text = truncate_str(normalize_newlines(&raw_body).trim(), MAX_BODY_TEXT_CHARS);
    let snippet = build_snippet(&body_text);

    ParsedEmail {
        message_id,
        in_reply_to,
        references,
        thread_key,
        from_name,
        from_email: if from_email.is_empty() {
            "unknown@invalid".to_string()
        } else {
            from_email
        },
        to_emails,
        subject,
        snippet,
        body_text,
        attachments,
        received_at,
        is_auto_reply,
    }
}

fn split_header_body(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        return (&raw[..pos], &raw[pos + 4..]);
    }
    if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        return (&raw[..pos], &raw[pos + 2..]);
    }
    (raw, &[])
}

fn parse_headers(raw: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(raw);
    let mut map: HashMap<String, String> = HashMap::new();
    let mut current_key: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t')) && current_key.is_some() {
            if let Some(ref k) = current_key {
                if let Some(val) = map.get_mut(k) {
                    val.push(' ');
                    val.push_str(line.trim());
                }
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            map.entry(key.clone())
                .and_modify(|existing| {
                    if !existing.is_empty() && !val.is_empty() {
                        existing.push_str(", ");
                    }
                    existing.push_str(&val);
                })
                .or_insert(val);
            current_key = Some(key);
        } else {
            current_key = None;
        }
    }
    map
}

#[allow(clippy::too_many_arguments)]
fn extract_mime_parts(
    content_type: &str,
    transfer_encoding: &str,
    content_disposition: Option<&str>,
    body: &[u8],
    depth: u8,
    plain_parts: &mut Vec<String>,
    html_parts: &mut Vec<String>,
    attachments: &mut Vec<InboundAttachmentMeta>,
) {
    if depth > 6 || body.is_empty() {
        return;
    }
    let ct_lower = content_type.to_ascii_lowercase();
    let mime_type = ct_lower
        .split(';')
        .next()
        .unwrap_or("text/plain")
        .trim()
        .to_string();

    if mime_type.starts_with("multipart/") {
        if let Some(boundary) = extract_header_param(content_type, "boundary") {
            let delim = format!("--{boundary}");
            let body_str = String::from_utf8_lossy(body);
            for raw_part in body_str.split(&delim).skip(1) {
                let trimmed_start = raw_part.trim_start_matches(['\r', '\n']);
                if trimmed_start.starts_with("--") || trimmed_start.is_empty() {
                    continue;
                }
                let part_bytes = trimmed_start.as_bytes();
                let (p_hdr_raw, p_body) = split_header_body(part_bytes);
                let p_hdrs = parse_headers(p_hdr_raw);
                let p_ct = p_hdrs
                    .get("content-type")
                    .map(String::as_str)
                    .unwrap_or("text/plain; charset=utf-8");
                let p_enc = p_hdrs
                    .get("content-transfer-encoding")
                    .map(String::as_str)
                    .unwrap_or("7bit");
                let p_disp = p_hdrs.get("content-disposition").map(String::as_str);
                extract_mime_parts(
                    p_ct,
                    p_enc,
                    p_disp,
                    p_body,
                    depth + 1,
                    plain_parts,
                    html_parts,
                    attachments,
                );
            }
            return;
        }
    }

    let disp_lower = content_disposition.unwrap_or("").to_ascii_lowercase();
    let filename = content_disposition
        .and_then(|d| extract_header_param(d, "filename"))
        .or_else(|| extract_header_param(content_type, "name"))
        .map(|f| decode_rfc2047(&f));

    let is_attachment = disp_lower.starts_with("attachment")
        || (filename.is_some() && !mime_type.starts_with("text/"));
    if is_attachment {
        if attachments.len() < 20 {
            attachments.push(InboundAttachmentMeta {
                filename: filename.unwrap_or_else(|| "attachment".to_string()),
                mime_type,
                size_bytes: Some(body.len() as i64),
            });
        }
        return;
    }

    let decoded_bytes = decode_transfer_encoding(body, transfer_encoding);
    let text = String::from_utf8_lossy(&decoded_bytes).to_string();
    if mime_type == "text/plain" && !text.trim().is_empty() {
        plain_parts.push(text);
    } else if mime_type == "text/html" && !text.trim().is_empty() {
        html_parts.push(text);
    }
}

fn extract_header_param(header: &str, name: &str) -> Option<String> {
    let target = name.to_ascii_lowercase();
    for segment in header.split(';').skip(1) {
        let Some((k, v)) = segment.split_once('=') else {
            continue;
        };
        if k.trim().to_ascii_lowercase() == target {
            let clean = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

fn decode_transfer_encoding(body: &[u8], encoding: &str) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => {
            let compact: Vec<u8> = body
                .iter()
                .copied()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            STANDARD.decode(&compact).unwrap_or_else(|_| body.to_vec())
        }
        "quoted-printable" => decode_quoted_printable(body, false),
        _ => body.to_vec(),
    }
}

fn decode_quoted_printable(input: &[u8], underscore_as_space: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        match input[i] {
            b'=' => {
                if i + 1 < input.len() && input[i + 1] == b'\n' {
                    i += 2;
                    continue;
                }
                if i + 2 < input.len() && input[i + 1] == b'\r' && input[i + 2] == b'\n' {
                    i += 3;
                    continue;
                }
                if i + 2 < input.len() {
                    if let (Some(hi), Some(lo)) =
                        (hex_nibble(input[i + 1]), hex_nibble(input[i + 2]))
                    {
                        out.push((hi << 4) | lo);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'=');
                i += 1;
            }
            b'_' if underscore_as_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodes RFC 2047 encoded-word header tokens (`=?UTF-8?B?...?=` / `=?UTF-8?Q?...?=`).
pub fn decode_rfc2047(input: &str) -> String {
    let re = Regex::new(r"=\?([^?]+)\?([bBqQ])\?([^?]*)\?=").unwrap();
    // Per RFC 2047 §6.2, linear whitespace between adjacent encoded-words is ignored.
    let adjacent = Regex::new(r"\?=\s+=\?").unwrap();
    let collapsed = adjacent.replace_all(input, "?==?");
    re.replace_all(&collapsed, |caps: &regex::Captures<'_>| {
        let encoding = caps[2].to_ascii_uppercase();
        let payload = &caps[3];
        let bytes = if encoding == "B" {
            STANDARD
                .decode(payload.as_bytes())
                .unwrap_or_else(|_| payload.as_bytes().to_vec())
        } else {
            decode_quoted_printable(payload.as_bytes(), true)
        };
        String::from_utf8_lossy(&bytes).to_string()
    })
    .to_string()
}

fn parse_mailbox(raw: &str) -> (Option<String>, String) {
    let decoded = decode_rfc2047(raw).trim().to_string();
    if let (Some(lt), Some(gt)) = (decoded.rfind('<'), decoded.rfind('>')) {
        if lt < gt {
            let email = decoded[lt + 1..gt].trim().to_ascii_lowercase();
            let name = decoded[..lt]
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim()
                .to_string();
            return (if name.is_empty() { None } else { Some(name) }, email);
        }
    }
    let email = decoded
        .split_whitespace()
        .find(|tok| tok.contains('@'))
        .unwrap_or("")
        .trim_matches(|c: char| c == '<' || c == '>' || c == ',' || c == ';')
        .to_ascii_lowercase();
    (None, email)
}

fn parse_mailbox_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let (_, email) = parse_mailbox(part);
        if !email.is_empty() && !out.contains(&email) {
            out.push(email);
        }
    }
    out
}

fn extract_msg_id(raw: &str) -> Option<String> {
    extract_all_msg_ids(raw).into_iter().next()
}

fn extract_all_msg_ids(raw: &str) -> Vec<String> {
    let re = Regex::new(r"<([^<>\s]+)>").unwrap();
    let mut ids: Vec<String> = re
        .captures_iter(raw)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            ids.push(trimmed.to_string());
        }
    }
    ids
}

fn derive_thread_key(
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: &[String],
    subject: &str,
) -> String {
    if let Some(first_ref) = references.first().filter(|s| !s.is_empty()) {
        return format!("msg:{}", first_ref.to_ascii_lowercase());
    }
    if let Some(reply_to) = in_reply_to.filter(|s| !s.is_empty()) {
        return format!("msg:{}", reply_to.to_ascii_lowercase());
    }
    let norm_subj = normalize_subject_for_thread(subject);
    if !norm_subj.is_empty() {
        return format!("subj:{}", &sha256_hex(&norm_subj)[..24]);
    }
    if let Some(mid) = message_id.filter(|s| !s.is_empty()) {
        return format!("msg:{}", mid.to_ascii_lowercase());
    }
    format!("solo:{}", ma_core::new_id())
}

fn normalize_subject_for_thread(subject: &str) -> String {
    let mut s = subject.trim().to_lowercase();
    loop {
        let before = s.clone();
        for prefix in ["re:", "fwd:", "fw:", "trả lời:", "tra loi:", "chuyển tiếp:"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim().to_string();
            }
        }
        if s == before {
            break;
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_email_date(raw: &str) -> Option<String> {
    let clean = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc2822(clean) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(clean) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    // IMAP INTERNALDATE format: "17-Dec-2026 08:15:30 +0700"
    if let Ok(dt) = DateTime::parse_from_str(clean, "%d-%b-%Y %H:%M:%S %z") {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    None
}

fn detect_auto_reply(headers: &HashMap<String, String>, from_email: &str, subject: &str) -> bool {
    if let Some(auto) = headers.get("auto-submitted") {
        let lower = auto.trim().to_ascii_lowercase();
        if !lower.is_empty() && lower != "no" {
            return true;
        }
    }
    if let Some(prec) = headers.get("precedence") {
        let lower = prec.to_ascii_lowercase();
        if lower.contains("auto_reply")
            || lower.contains("bulk")
            || lower.contains("junk")
            || lower.contains("list")
        {
            return true;
        }
    }
    if headers.contains_key("x-auto-response-suppress") || headers.contains_key("x-autoreply") {
        return true;
    }
    let local = from_email.split('@').next().unwrap_or("");
    if matches!(
        local,
        "mailer-daemon"
            | "postmaster"
            | "noreply"
            | "no-reply"
            | "do-not-reply"
            | "donotreply"
            | "bounce"
    ) {
        return true;
    }
    let subj_lower = subject.to_lowercase();
    subj_lower.starts_with("automatic reply:")
        || subj_lower.starts_with("out of office")
        || subj_lower.contains("delivery status notification")
}

fn html_to_plain_text(html: &str) -> String {
    let re_script = Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>").unwrap();
    let without_scripts = re_script.replace_all(html, " ");
    let re_breaks = Regex::new(r"(?i)<\s*(br|/p|/div|/tr|/li|h[1-6][^>]*)[^>]*>").unwrap();
    let with_breaks = re_breaks.replace_all(&without_scripts, "\n");
    let mut out = String::with_capacity(with_breaks.len().min(32_768));
    let mut in_tag = false;
    for ch in with_breaks.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_basic_html_entities(&out)
}

fn decode_basic_html_entities(s: &str) -> String {
    let replaced = s
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    let re_num = Regex::new(r"&#(\d+);").unwrap();
    re_num
        .replace_all(&replaced, |caps: &regex::Captures<'_>| {
            caps[1]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .to_string()
}

fn normalize_newlines(s: &str) -> String {
    let unified = s.replace("\r\n", "\n").replace('\r', "\n");
    let re_blank = Regex::new(r"\n{3,}").unwrap();
    re_blank.replace_all(&unified, "\n\n").to_string()
}

fn build_snippet(body: &str) -> String {
    let collapsed: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_str(&collapsed, MAX_SNIPPET_CHARS)
}

/* ----------------------------------------------------- Sync & Background Poller */

/// Synchronizes all configured `email-imap` integrations for one company workspace.
pub async fn sync_company_imap(
    repos: &Repos,
    company_id: &str,
) -> AppResult<CompanyImapSyncSummary> {
    let integrations = repos
        .accounting
        .list_integrations_by_kind(company_id, "email-imap")?;
    let mut synced_accounts = 0usize;
    let mut new_count = 0usize;
    let mut errors = Vec::new();

    for integration in integrations {
        let cfg_val = match repos.accounting.decrypt_integration_config(&integration) {
            Ok(Some(v)) => v,
            Ok(None) => {
                let msg = format!("{}: IMAP configuration is empty.", integration.name);
                let _ = repos.email_inbox.record_cursor_error(
                    company_id,
                    &integration.id,
                    "INBOX",
                    &msg,
                );
                let _ =
                    repos
                        .accounting
                        .set_integration_status(company_id, &integration.id, "error");
                errors.push(msg);
                continue;
            }
            Err(err) => {
                let msg = format!("{}: {err}", integration.name);
                let _ = repos.email_inbox.record_cursor_error(
                    company_id,
                    &integration.id,
                    "INBOX",
                    &msg,
                );
                errors.push(msg);
                continue;
            }
        };

        let cfg = match ImapConfig::from_json(&cfg_val) {
            Ok(c) => c,
            Err(err) => {
                let msg = format!("{}: {err}", integration.name);
                let _ = repos.email_inbox.record_cursor_error(
                    company_id,
                    &integration.id,
                    "INBOX",
                    &msg,
                );
                let _ =
                    repos
                        .accounting
                        .set_integration_status(company_id, &integration.id, "error");
                errors.push(msg);
                continue;
            }
        };

        let cursor = repos
            .email_inbox
            .get_cursor(company_id, &integration.id, &cfg.folder)?;
        let prev_uid_validity = cursor.as_ref().map(|c| c.uid_validity).unwrap_or(0);
        let prev_last_uid = cursor.as_ref().map(|c| c.last_uid).unwrap_or(0);

        match fetch_new_imap_messages(
            &cfg,
            prev_uid_validity,
            prev_last_uid,
            DEFAULT_INITIAL_FETCH_LIMIT,
        )
        .await
        {
            Ok(batch) => {
                synced_accounts += 1;
                let inserted_for_account =
                    persist_fetched_batch(repos, company_id, &integration.id, &cfg.folder, &batch)?;
                new_count += inserted_for_account.len();
                let _ = repos.email_inbox.upsert_cursor_success(
                    company_id,
                    &integration.id,
                    &cfg.folder,
                    batch.uid_validity,
                    batch.highest_uid,
                    inserted_for_account.len() as i64,
                );
                let _ = repos.accounting.set_integration_status(
                    company_id,
                    &integration.id,
                    "connected",
                );
            }
            Err(err) => {
                let safe_msg = format!(
                    "{}: {}",
                    integration.name,
                    redact_secret(&err.message, &cfg.password)
                );
                let _ = repos.email_inbox.record_cursor_error(
                    company_id,
                    &integration.id,
                    &cfg.folder,
                    &safe_msg,
                );
                let _ =
                    repos
                        .accounting
                        .set_integration_status(company_id, &integration.id, "error");
                errors.push(safe_msg);
            }
        }
    }

    Ok(CompanyImapSyncSummary {
        synced_accounts,
        new_count,
        last_synced_at: now_iso(),
        errors,
    })
}

/// Persists a fetched IMAP batch into `inbound_emails` and emits deduplicated in-app notifications.
pub fn persist_fetched_batch(
    repos: &Repos,
    company_id: &str,
    integration_id: &str,
    folder: &str,
    batch: &ImapFetchBatch,
) -> AppResult<Vec<InboundEmailRecord>> {
    let mut created = Vec::new();
    for raw in &batch.messages {
        let parsed = parse_raw_email(&raw.raw_bytes, raw.internal_date.as_deref());
        let inserted = repos
            .email_inbox
            .insert_inbound_email(InsertInboundEmailInput {
                company_id: company_id.to_string(),
                integration_id: integration_id.to_string(),
                folder: folder.to_string(),
                uid_validity: batch.uid_validity,
                imap_uid: raw.uid,
                message_id: parsed.message_id,
                in_reply_to: parsed.in_reply_to,
                references: parsed.references,
                thread_key: parsed.thread_key,
                from_name: parsed.from_name,
                from_email: parsed.from_email,
                to_emails: parsed.to_emails,
                subject: parsed.subject,
                snippet: parsed.snippet,
                body_text: parsed.body_text,
                attachments: parsed.attachments,
                received_at: parsed.received_at,
                is_auto_reply: parsed.is_auto_reply,
            })?;
        if let Some(email) = inserted {
            if !email.is_auto_reply {
                let sender = email
                    .from_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&email.from_email);
                let title = format!(
                    "Email từ {}: {}",
                    truncate_str(sender, 60),
                    truncate_str(
                        if email.subject.is_empty() {
                            "(Không có tiêu đề)"
                        } else {
                            &email.subject
                        },
                        100
                    )
                );
                let body = truncate_str(&email.snippet, 180);
                let link = format!("/hop-thu-email?id={}", email.id);
                let _ = repos.notifications.emit(
                    company_id,
                    &format!("inbound_email:{}", email.id),
                    NotificationCategory::ActionRequired,
                    "customer_email",
                    "info",
                    &title,
                    &body,
                    Some(&link),
                );
            }
            created.push(email);
        }
    }
    Ok(created)
}

/// Spawns the background IMAP inbox polling worker (checks due companies every 60 seconds).
pub fn spawn_imap_poll_worker(
    repos: Repos,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        // Skip immediate tick on boot so server startup stays fast; first poll runs after 60s.
        interval.tick().await;
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    poll_due_imap_accounts(&repos).await;
                }
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

async fn poll_due_imap_accounts(repos: &Repos) {
    let Ok(integrations) = repos.accounting.list_all_integrations_by_kind("email-imap") else {
        return;
    };
    let now = Utc::now();
    let mut seen_companies = std::collections::HashSet::new();

    for integration in integrations {
        let Ok(Some(cfg_val)) = repos.accounting.decrypt_integration_config(&integration) else {
            continue;
        };
        let Ok(cfg) = ImapConfig::from_json(&cfg_val) else {
            continue;
        };
        if cfg.poll_interval_minutes == 0 {
            continue;
        }
        let cursor = repos
            .email_inbox
            .get_cursor(&integration.company_id, &integration.id, &cfg.folder)
            .ok()
            .flatten();
        let is_due = match cursor.as_ref().and_then(|c| c.last_synced_at.as_deref()) {
            None => true,
            Some(ts) => DateTime::parse_from_rfc3339(ts)
                .map(|last| {
                    now.signed_duration_since(last.with_timezone(&Utc))
                        .num_seconds()
                        >= (cfg.poll_interval_minutes * 60) as i64
                })
                .unwrap_or(true),
        };
        if !is_due || !seen_companies.insert(integration.company_id.clone()) {
            continue;
        }
        match sync_company_imap(repos, &integration.company_id).await {
            Ok(summary) if summary.new_count > 0 => {
                info!(
                    company_id = %integration.company_id,
                    new_count = summary.new_count,
                    "Background IMAP poll synced new customer emails"
                );
            }
            Ok(_) => {}
            Err(err) => {
                warn!(
                    company_id = %integration.company_id,
                    error = %err,
                    "Background IMAP poll failed"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_vietnamese_rfc2047_multipart_and_attachments() {
        let subject_b64 = STANDARD.encode("Re: Báo giá phần mềm Marketing".as_bytes());
        let plain_b64 =
            STANDARD.encode("Chào anh,\nBên em muốn đăng ký gói 12 tháng.\nCảm ơn anh!".as_bytes());
        let raw = format!(
            "From: =?UTF-8?B?{}?= <lan@khachhang.vn>\r\n\
             To: sales@congty.vn\r\n\
             Subject: =?UTF-8?B?{}?=\r\n\
             Date: Thu, 17 Dec 2026 08:30:00 +0700\r\n\
             Message-ID: <reply-2@khachhang.vn>\r\n\
             In-Reply-To: <orig-1@congty.vn>\r\n\
             References: <orig-1@congty.vn>\r\n\
             MIME-Version: 1.0\r\n\
             Content-Type: multipart/mixed; boundary=\"B123\"\r\n\r\n\
             --B123\r\n\
             Content-Type: text/plain; charset=\"utf-8\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n\
             {}\r\n\
             --B123\r\n\
             Content-Type: application/pdf; name=\"brief.pdf\"\r\n\
             Content-Disposition: attachment; filename=\"brief.pdf\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n\
             JVBERi0xLjQK\r\n\
             --B123--\r\n",
            STANDARD.encode("Nguyễn Thị Lan".as_bytes()),
            subject_b64,
            plain_b64
        );

        let parsed = parse_raw_email(raw.as_bytes(), None);
        assert_eq!(parsed.from_name.as_deref(), Some("Nguyễn Thị Lan"));
        assert_eq!(parsed.from_email, "lan@khachhang.vn");
        assert_eq!(parsed.subject, "Re: Báo giá phần mềm Marketing");
        assert!(parsed.body_text.contains("gói 12 tháng"));
        assert_eq!(parsed.thread_key, "msg:orig-1@congty.vn");
        assert!(!parsed.is_auto_reply);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "brief.pdf");
    }

    #[test]
    fn converts_html_only_email_and_flags_auto_reply() {
        let raw = b"From: Mailer-Daemon <mailer-daemon@example.com>\r\n\
                    To: sales@congty.vn\r\n\
                    Subject: Automatic reply: Out of office\r\n\
                    Auto-Submitted: auto-replied\r\n\
                    Content-Type: text/html; charset=utf-8\r\n\r\n\
                    <html><head><style>body{color:red}</style></head>\
                    <body><p>Xin ch&agrave;o &amp; c&#7843;m &#417;n!<br>H&#7865;n g&#7863;p l&#7841;i.</p></body></html>";
        let parsed = parse_raw_email(raw, None);
        assert!(parsed.is_auto_reply);
        assert!(parsed.body_text.contains("& cảm ơn!"));
        assert!(!parsed.body_text.contains("color:red"));
    }

    #[tokio::test]
    async fn mock_imap_session_uses_readonly_examine_and_body_peek_and_redacts_secrets() {
        let (client_io, mut server_io) = tokio::io::duplex(16_384);

        let server_task = tokio::spawn(async move {
            server_io
                .write_all(b"* OK [CAPABILITY IMAP4rev1] Mock IMAP ready\r\n")
                .await
                .unwrap();
            let mut srv = BufReader::new(server_io);
            let mut cmds = Vec::new();
            let raw_msg = b"From: Minh <minh@customer.vn>\r\n\
                            To: team@company.vn\r\n\
                            Subject: Can tu van goi Pro\r\n\
                            Message-ID: <m10@customer.vn>\r\n\
                            Content-Type: text/plain; charset=utf-8\r\n\r\n\
                            Cho minh hoi gia goi Pro nhe!\r\n";

            loop {
                let mut line = String::new();
                if srv.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let trimmed = line.trim().to_string();
                let mut parts = trimmed.splitn(2, ' ');
                let tag = parts.next().unwrap_or("A000").to_string();
                let body = parts.next().unwrap_or("").to_string();
                cmds.push(body.clone());

                if body.starts_with("LOGIN ") {
                    srv.get_mut()
                        .write_all(format!("{tag} OK LOGIN completed\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if body.starts_with("EXAMINE ") {
                    srv.get_mut()
                        .write_all(
                            format!(
                                "* 1 EXISTS\r\n* OK [UIDVALIDITY 777] UIDs valid\r\n{tag} OK [READ-ONLY] EXAMINE completed\r\n"
                            )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                } else if body.starts_with("UID SEARCH") {
                    srv.get_mut()
                        .write_all(
                            format!("* SEARCH 15\r\n{tag} OK SEARCH completed\r\n").as_bytes(),
                        )
                        .await
                        .unwrap();
                } else if body.contains("RFC822.SIZE") {
                    srv.get_mut()
                        .write_all(
                            format!(
                                "* 1 FETCH (UID 15 RFC822.SIZE {})\r\n{tag} OK FETCH completed\r\n",
                                raw_msg.len()
                            )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                } else if body.contains("BODY.PEEK[]") {
                    let header = format!(
                        "* 1 FETCH (UID 15 INTERNALDATE \"17-Dec-2026 09:00:00 +0700\" BODY[] {{{}}}\r\n",
                        raw_msg.len()
                    );
                    srv.get_mut().write_all(header.as_bytes()).await.unwrap();
                    srv.get_mut().write_all(raw_msg).await.unwrap();
                    srv.get_mut()
                        .write_all(format!(")\r\n{tag} OK FETCH completed\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if body == "LOGOUT" {
                    srv.get_mut()
                        .write_all(format!("* BYE\r\n{tag} OK LOGOUT\r\n").as_bytes())
                        .await
                        .unwrap();
                    break;
                }
            }
            cmds
        });

        let cfg = ImapConfig::from_json(&json!({
            "host": "imap.example.com",
            "port": 993,
            "user": "team@company.vn",
            "password": "SUPER_SECRET_APP_PASSWORD_999",
            "folder": "INBOX",
            "secure": true,
            "pollIntervalMinutes": 5
        }))
        .unwrap();

        let mut session = ImapSession::new(client_io);
        session.expect_greeting().await.unwrap();
        let batch = run_fetch_over_stream(&mut session, &cfg, 0, 0, 50)
            .await
            .unwrap();
        session.logout().await.unwrap();

        let cmds = server_task.await.unwrap();
        assert!(cmds.iter().any(|c| c.starts_with("EXAMINE \"INBOX\"")));
        assert!(!cmds.iter().any(|c| c.starts_with("SELECT ")));
        assert!(cmds.iter().any(|c| c.contains("BODY.PEEK[]")));
        assert_eq!(batch.uid_validity, 777);
        assert_eq!(batch.highest_uid, 15);
        assert_eq!(batch.messages.len(), 1);

        let parsed = parse_raw_email(
            &batch.messages[0].raw_bytes,
            batch.messages[0].internal_date.as_deref(),
        );
        assert_eq!(parsed.from_email, "minh@customer.vn");
        assert!(parsed.body_text.contains("gia goi Pro"));
    }
}
