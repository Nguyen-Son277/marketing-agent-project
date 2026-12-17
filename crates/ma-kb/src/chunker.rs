//! Heading-aware Markdown chunker preserving fenced code blocks and heading breadcrumb paths.

use ma_core::slugify;
use ma_db::repos::knowledge::ChunkInput;

/// Target maximum characters per chunk.
pub const DEFAULT_CHUNK_CHARS: usize = 800;
/// Character overlap retained between adjacent split chunks.
pub const DEFAULT_CHUNK_OVERLAP: usize = 120;

/// Splits a Markdown document into heading-aware chunks suitable for FTS5 and vector indexing.
pub fn chunk_markdown(
    markdown: &str,
    section_id: Option<&str>,
    category: Option<&str>,
) -> Vec<ChunkInput> {
    let normalized = markdown.replace("\r\n", "\n");
    let mut blocks: Vec<(Option<String>, String)> = Vec::new();
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut in_fence = false;

    let flush_block = |stack: &[(usize, String)],
                       lines: &mut Vec<String>,
                       out: &mut Vec<(Option<String>, String)>| {
        let joined = lines.join("\n").trim().to_string();
        lines.clear();
        if !joined.is_empty() {
            let path = if stack.is_empty() {
                None
            } else {
                Some(
                    stack
                        .iter()
                        .map(|(_, title)| title.as_str())
                        .collect::<Vec<_>>()
                        .join(" > "),
                )
            };
            out.push((path, joined));
        }
    };

    for line in normalized.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            current_lines.push(line.to_string());
            continue;
        }
        if !in_fence {
            if let Some((level, title)) = parse_heading(trimmed) {
                flush_block(&heading_stack, &mut current_lines, &mut blocks);
                while heading_stack
                    .last()
                    .map(|(l, _)| *l >= level)
                    .unwrap_or(false)
                {
                    heading_stack.pop();
                }
                heading_stack.push((level, title));
                current_lines.push(line.to_string());
                continue;
            }
        }
        current_lines.push(line.to_string());
    }
    flush_block(&heading_stack, &mut current_lines, &mut blocks);

    let mut chunks = Vec::new();
    let mut ordinal = 0i64;

    for (heading_path, text) in blocks {
        for piece in split_with_overlap(&text, DEFAULT_CHUNK_CHARS, DEFAULT_CHUNK_OVERLAP) {
            let trimmed = piece.trim();
            if trimmed.is_empty() {
                continue;
            }
            chunks.push(ChunkInput {
                ordinal,
                text: trimmed.to_string(),
                heading_path: heading_path.clone(),
                tokens: trimmed.chars().count().div_ceil(4) as i64,
                section_id: section_id.map(str::to_string),
                category: category.map(str::to_string),
            });
            ordinal += 1;
        }
    }

    if chunks.is_empty() && !normalized.trim().is_empty() {
        let trimmed = normalized.trim();
        chunks.push(ChunkInput {
            ordinal: 0,
            text: trimmed.to_string(),
            heading_path: None,
            tokens: trimmed.chars().count().div_ceil(4) as i64,
            section_id: section_id.map(str::to_string),
            category: category.map(str::to_string),
        });
    }

    chunks
}

/// Builds a `#slug` anchor URL from a document path and optional heading breadcrumb path.
pub fn heading_anchor_url(path: &str, heading_path: Option<&str>) -> Option<String> {
    let last_heading = heading_path?
        .rsplit(" > ")
        .next()
        .map(str::trim)
        .filter(|h| !h.is_empty())?;
    Some(format!("{path}#{}", slugify(last_heading)))
}

fn parse_heading(trimmed: &str) -> Option<(usize, String)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = trimmed[hashes..].strip_prefix(' ')?;
        let title = rest.trim().trim_end_matches('#').trim();
        if !title.is_empty() {
            return Some((hashes, title.to_string()));
        }
    }
    None
}

fn split_with_overlap(text: &str, max_chars: usize, overlap: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let step = max_chars.saturating_sub(overlap).max(1);
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + max_chars).min(chars.len());
        out.push(chars[start..end].iter().collect());
        if end >= chars.len() {
            break;
        }
        start += step;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_headings_and_builds_anchors() {
        let md = "# Intro\nHello world.\n\n## Pricing\nPlan A costs 100.\n";
        let chunks = chunk_markdown(md, None, Some("00-cong-ty"));
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[1].heading_path.as_deref(), Some("Intro > Pricing"));
        assert_eq!(
            heading_anchor_url("00-cong-ty/doc.md", chunks[1].heading_path.as_deref()).as_deref(),
            Some("00-cong-ty/doc.md#pricing")
        );
    }
}
