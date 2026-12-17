//! Upload magic-byte validation and text extraction for PDF, DOCX, TXT, Markdown, CSV, JSON, and images.

use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::Reader;
use zip::ZipArchive;

use ma_core::{AppError, AppResult};

const MAX_DOCX_EXPANDED_BYTES: u64 = 32 * 1024 * 1024;

/// Validated upload metadata and optional extracted text content.
#[derive(Debug, Clone)]
pub struct ExtractedUpload {
    pub mime_type: String,
    pub is_image: bool,
    pub text: Option<String>,
}

/// Inspects file magic bytes and filename extension, validates safety constraints,
/// and extracts plain text for supported document formats.
pub fn extract_uploaded_file(filename: &str, bytes: &[u8]) -> AppResult<ExtractedUpload> {
    if bytes.is_empty() {
        return Err(AppError::validation("Uploaded file is empty."));
    }

    // Detect image formats via magic bytes first.
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(ExtractedUpload {
            mime_type: "image/png".to_string(),
            is_image: true,
            text: None,
        });
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(ExtractedUpload {
            mime_type: "image/jpeg".to_string(),
            is_image: true,
            text: None,
        });
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(ExtractedUpload {
            mime_type: "image/webp".to_string(),
            is_image: true,
            text: None,
        });
    }

    // PDF magic header.
    if bytes.starts_with(b"%PDF-") {
        let extracted = pdf_extract::extract_text_from_mem(bytes)
            .map_err(|e| AppError::validation(format!("Unable to extract text from PDF: {e}")))?;
        let trimmed = extracted.trim().to_string();
        if trimmed.is_empty() {
            return Err(AppError::validation(
                "PDF contains no selectable text (scanned PDFs must be OCRed or uploaded as images).",
            ));
        }
        return Ok(ExtractedUpload {
            mime_type: "application/pdf".to_string(),
            is_image: false,
            text: Some(trimmed),
        });
    }

    let ext = filename
        .rsplit('.')
        .next()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // DOCX (ZIP archive containing word/document.xml).
    if ext == "docx" && bytes.starts_with(&[b'P', b'K', 0x03, 0x04]) {
        let text = extract_docx_text(bytes)?;
        return Ok(ExtractedUpload {
            mime_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                .to_string(),
            is_image: false,
            text: Some(text),
        });
    }

    // Plain UTF-8 text documents (md, txt, csv, json).
    if matches!(ext.as_str(), "md" | "markdown" | "txt" | "csv" | "json") {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| AppError::validation("Text document must be valid UTF-8."))?
            .trim()
            .to_string();
        let mime = match ext.as_str() {
            "md" | "markdown" => "text/markdown",
            "csv" => "text/csv",
            "json" => "application/json",
            _ => "text/plain",
        };
        return Ok(ExtractedUpload {
            mime_type: mime.to_string(),
            is_image: false,
            text: Some(text),
        });
    }

    Err(AppError::validation(format!(
        "Unsupported file format for '{filename}'."
    )))
}

/// Safely extracts paragraph text from a DOCX archive while rejecting macro-enabled
/// or ZIP-bomb payloads exceeding 32 MiB expanded.
pub fn extract_docx_text(bytes: &[u8]) -> AppResult<String> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| AppError::validation(format!("Invalid DOCX archive: {e}")))?;

    let mut total_uncompressed = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| AppError::validation(format!("Corrupt DOCX entry: {e}")))?;
        let name = entry.name().to_ascii_lowercase();
        if name.contains("vbaproject") || name.ends_with(".bin") {
            return Err(AppError::validation(
                "Macro-enabled DOCX files are rejected.",
            ));
        }
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        if total_uncompressed > MAX_DOCX_EXPANDED_BYTES {
            return Err(AppError::validation(
                "DOCX archive exceeds 32 MiB expanded safety limit.",
            ));
        }
    }

    let mut doc_xml = String::new();
    {
        let doc_file = archive
            .by_name("word/document.xml")
            .map_err(|_| AppError::validation("DOCX missing word/document.xml."))?;
        doc_file
            .take(MAX_DOCX_EXPANDED_BYTES + 1)
            .read_to_string(&mut doc_xml)
            .map_err(|e| AppError::validation(format!("Failed reading DOCX XML: {e}")))?;
    }

    if doc_xml.len() as u64 > MAX_DOCX_EXPANDED_BYTES {
        return Err(AppError::validation(
            "DOCX archive exceeds 32 MiB expanded safety limit.",
        ));
    }
    let mut reader = Reader::from_str(&doc_xml);
    let mut out = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"t" {
                    in_text = true;
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_text = false,
                b"p" | b"tr" => out.push('\n'),
                b"tc" => out.push('\t'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_text => {
                if let Ok(t) = e.unescape() {
                    out.push_str(&t);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(AppError::validation(format!("Malformed DOCX XML: {e}"))),
            _ => {}
        }
    }

    let cleaned = out.trim().to_string();
    if cleaned.is_empty() {
        return Err(AppError::validation("DOCX file contains no readable text."));
    }
    Ok(cleaned)
}
