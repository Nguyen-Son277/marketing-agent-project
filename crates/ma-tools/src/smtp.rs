//! Async SMTP client supporting implicit TLS (port 465) and STARTTLS (port 587)
//! with `AUTH LOGIN` and RFC 5322 UTF-8 MIME messages.

use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use ma_core::{AppError, AppResult};

/// Decrypted SMTP connection credentials from `integrations` (`kind = 'email-smtp'`).
#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from: String,
    pub secure: bool,
}

/// Outbound email payload.
#[derive(Debug, Clone)]
pub struct EmailPayload {
    pub to: String,
    pub subject: String,
    pub body: String,
    /// Optional RFC 5322 `In-Reply-To` message ID (with or without angle brackets) for threading replies.
    pub in_reply_to: Option<String>,
    /// Optional RFC 5322 `References` header value for multi-turn email threads.
    pub references: Option<String>,
}

/// Verifies SMTP TCP/TLS connectivity and `AUTH LOGIN` credentials without sending mail.
pub async fn verify_smtp_connection(cfg: &SmtpConfig) -> AppResult<()> {
    tokio::time::timeout(Duration::from_secs(15), smtp_session(cfg, None))
        .await
        .map_err(|_| AppError::tool_error("SMTP connection timed out."))?
}

/// Sends a single UTF-8 plain-text email over SMTP TLS/STARTTLS.
pub async fn send_smtp_email(cfg: &SmtpConfig, payload: &EmailPayload) -> AppResult<()> {
    tokio::time::timeout(Duration::from_secs(25), smtp_session(cfg, Some(payload)))
        .await
        .map_err(|_| AppError::tool_error("SMTP send timed out."))?
}

fn build_tls_connector() -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

async fn smtp_session(cfg: &SmtpConfig, mail: Option<&EmailPayload>) -> AppResult<()> {
    let addr = crate::ssrf::resolve_public_addrs(&cfg.host, cfg.port).await?[0];
    let tcp = TcpStream::connect(addr)
        .await
        .map_err(|e| AppError::tool_error(format!("SMTP connect to {addr} failed: {e}")))?;

    if cfg.secure || cfg.port == 465 {
        let connector = build_tls_connector();
        let server_name = ServerName::try_from(cfg.host.clone())
            .map_err(|_| AppError::validation("Invalid SMTP host for TLS."))?;
        let tls = connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| AppError::tool_error(format!("SMTP TLS handshake failed: {e}")))?;
        run_smtp_commands(tls, cfg, mail, false).await
    } else {
        // Plain TCP -> EHLO -> optional STARTTLS upgrade.
        let mut reader = BufReader::new(tcp);
        expect_code(&mut reader, 220).await?;
        send_cmd(&mut reader, "EHLO marketing-agent.local").await?;
        let ehlo_resp = expect_code(&mut reader, 250).await?;
        if ehlo_resp.to_ascii_uppercase().contains("STARTTLS") {
            send_cmd(&mut reader, "STARTTLS").await?;
            expect_code(&mut reader, 220).await?;
            let raw_tcp = reader.into_inner();
            let connector = build_tls_connector();
            let server_name = ServerName::try_from(cfg.host.clone())
                .map_err(|_| AppError::validation("Invalid SMTP host for STARTTLS."))?;
            let tls = connector
                .connect(server_name, raw_tcp)
                .await
                .map_err(|e| AppError::tool_error(format!("SMTP STARTTLS failed: {e}")))?;
            run_smtp_commands(tls, cfg, mail, true).await
        } else {
            if !cfg.username.is_empty() {
                return Err(AppError::forbidden(
                    "Refusing SMTP authentication over unencrypted connection.",
                ));
            }
            run_post_ehlo(reader, cfg, mail).await
        }
    }
}

async fn run_smtp_commands<S>(
    stream: S,
    cfg: &SmtpConfig,
    mail: Option<&EmailPayload>,
    already_greeted: bool,
) -> AppResult<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut reader = BufReader::new(stream);
    if !already_greeted {
        expect_code(&mut reader, 220).await?;
    }
    send_cmd(&mut reader, "EHLO marketing-agent.local").await?;
    expect_code(&mut reader, 250).await?;
    run_post_ehlo(reader, cfg, mail).await
}

async fn run_post_ehlo<S>(
    mut reader: BufReader<S>,
    cfg: &SmtpConfig,
    mail: Option<&EmailPayload>,
) -> AppResult<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if !cfg.username.is_empty() {
        send_cmd(&mut reader, "AUTH LOGIN").await?;
        expect_code(&mut reader, 334).await?;
        send_cmd(&mut reader, &STANDARD.encode(cfg.username.as_bytes())).await?;
        expect_code(&mut reader, 334).await?;
        send_cmd(&mut reader, &STANDARD.encode(cfg.password.as_bytes())).await?;
        expect_code(&mut reader, 235).await?;
    }

    if let Some(payload) = mail {
        let from_addr = validate_email_addr(&cfg.from)?;
        let to_addr = validate_email_addr(&payload.to)?;
        send_cmd(&mut reader, &format!("MAIL FROM:<{from_addr}>")).await?;
        expect_code(&mut reader, 250).await?;
        send_cmd(&mut reader, &format!("RCPT TO:<{to_addr}>")).await?;
        expect_code(&mut reader, 250).await?;
        send_cmd(&mut reader, "DATA").await?;
        expect_code(&mut reader, 354).await?;

        let subject_b64 = STANDARD.encode(payload.subject.as_bytes());
        let body_b64 = STANDARD.encode(payload.body.as_bytes());
        let domain = from_addr
            .split_once('@')
            .map(|(_, d)| d)
            .unwrap_or("marketing-agent.local");
        let generated_msg_id = format!("<{}@{}>", ma_core::new_id(), domain);
        let mut extra_headers = format!("Message-ID: {generated_msg_id}\r\n");
        if let Some(ref reply_to) = payload.in_reply_to {
            let trimmed = sanitize_header(reply_to).trim().to_string();
            if !trimmed.is_empty() {
                let bracketed = if trimmed.starts_with('<') && trimmed.ends_with('>') {
                    trimmed
                } else {
                    format!("<{trimmed}>")
                };
                extra_headers.push_str(&format!("In-Reply-To: {bracketed}\r\n"));
            }
        }
        if let Some(ref refs) = payload.references {
            let trimmed = sanitize_header(refs).trim().to_string();
            if !trimmed.is_empty() {
                extra_headers.push_str(&format!("References: {trimmed}\r\n"));
            }
        }
        let mime = format!(
            "From: {}\r\nTo: {}\r\nSubject: =?UTF-8?B?{}?=\r\n{}MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n.\r\n",
            sanitize_header(&cfg.from),
            sanitize_header(&payload.to),
            subject_b64,
            extra_headers,
            body_b64
        );
        reader
            .get_mut()
            .write_all(mime.as_bytes())
            .await
            .map_err(|e| AppError::tool_error(format!("SMTP write DATA failed: {e}")))?;
        reader
            .get_mut()
            .flush()
            .await
            .map_err(|e| AppError::tool_error(format!("SMTP flush failed: {e}")))?;
        expect_code(&mut reader, 250).await?;
    }

    let _ = send_cmd(&mut reader, "QUIT").await;
    Ok(())
}

async fn send_cmd<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut BufReader<S>,
    cmd: &str,
) -> AppResult<()> {
    reader
        .get_mut()
        .write_all(format!("{cmd}\r\n").as_bytes())
        .await
        .map_err(|e| AppError::tool_error(format!("SMTP write failed: {e}")))?;
    reader
        .get_mut()
        .flush()
        .await
        .map_err(|e| AppError::tool_error(format!("SMTP flush failed: {e}")))?;
    Ok(())
}

async fn expect_code<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut BufReader<S>,
    expected: u16,
) -> AppResult<String> {
    let mut full = String::new();
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| AppError::tool_error(format!("SMTP read failed: {e}")))?;
        if n == 0 {
            return Err(AppError::tool_error(
                "SMTP server closed connection unexpectedly.",
            ));
        }
        full.push_str(&line);
        if line.len() >= 4 && &line.as_bytes()[3..4] == b" " {
            let code = line[..3].parse::<u16>().unwrap_or(0);
            if code != expected {
                return Err(AppError::tool_error(format!(
                    "SMTP expected {expected} but received: {}",
                    line.trim()
                )));
            }
            return Ok(full);
        }
    }
}

fn sanitize_header(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn validate_email_addr(raw: &str) -> AppResult<String> {
    let invalid = || AppError::validation("Invalid SMTP address.");
    if raw.chars().any(char::is_control) {
        return Err(invalid());
    }
    let addr = match raw.split_once('<') {
        Some((name, rest)) if !name.contains('>') => rest.strip_suffix('>').ok_or_else(invalid)?,
        _ => raw,
    };
    let (local, domain) = addr.split_once('@').ok_or_else(invalid)?;
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || addr.contains(['<', '>', ',', ';'])
        || addr.chars().any(char::is_whitespace)
    {
        return Err(invalid());
    }
    Ok(addr.to_string())
}
#[test]
fn validates_smtp_mailboxes() {
    assert_eq!(
        validate_email_addr("Team <team@example.org>").unwrap(),
        "team@example.org"
    );
    for addr in ["a@b\r\n", "a@b\0", "a b@c", "a@b@c", "<a@b> extra"] {
        assert!(validate_email_addr(addr).is_err());
    }
}
