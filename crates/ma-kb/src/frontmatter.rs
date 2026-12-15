//! Minimal YAML frontmatter parser and path-based knowledge category inference.

use ma_core::is_kb_category;

/// Parsed Markdown frontmatter metadata and stripped body.
#[derive(Debug, Clone)]
pub struct ParsedFrontmatter {
    pub title: Option<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub body: String,
}

/// Parses leading `--- ... ---` frontmatter if present and returns metadata plus remaining Markdown.
pub fn parse_frontmatter(raw: &str) -> ParsedFrontmatter {
    let normalized = raw.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return ParsedFrontmatter {
            title: None,
            category: None,
            tags: Vec::new(),
            body: normalized,
        };
    };
    let Some((header, body)) = rest.split_once("\n---\n") else {
        return ParsedFrontmatter {
            title: None,
            category: None,
            tags: Vec::new(),
            body: normalized,
        };
    };

    let mut title = None;
    let mut category = None;
    let mut tags = Vec::new();

    for line in header.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("title:") {
            let clean = unquote(v.trim());
            if !clean.is_empty() {
                title = Some(clean);
            }
        } else if let Some(v) = trimmed.strip_prefix("category:") {
            let clean = unquote(v.trim());
            if !clean.is_empty() {
                category = Some(clean);
            }
        } else if let Some(v) = trimmed.strip_prefix("tags:") {
            let clean = v.trim().trim_start_matches('[').trim_end_matches(']');
            for part in clean.split(',') {
                let tag = unquote(part.trim());
                if !tag.is_empty() {
                    tags.push(tag);
                }
            }
        }
    }

    ParsedFrontmatter {
        title,
        category,
        tags,
        body: body.trim_start_matches('\n').to_string(),
    }
}

/// Infers a canonical knowledge category from a relative document path (e.g. `10-brand/voice.md`).
pub fn infer_category_from_path(path: &str) -> String {
    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
    if is_kb_category(first) {
        first.to_string()
    } else {
        "00-cong-ty".to_string()
    }
}

fn unquote(s: &str) -> String {
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}
