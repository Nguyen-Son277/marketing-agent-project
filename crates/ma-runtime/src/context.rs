//! Context token estimation and 70%-threshold history compaction.
//!
//! Compaction preserves leading system prompts, the initial user task brief,
//! and the most recent turns while collapsing intermediate turns into a plain-text
//! summary so no orphaned `tool` messages ever reach OpenAI or Anthropic APIs.

use ma_core::domain::estimate_tokens;
use ma_core::{now_iso, truncate_str};
use ma_llm::LlmMessage;

/// Metadata describing a single context compaction pass.
#[derive(Debug, Clone)]
pub struct CompactionRecord {
    pub reason: String,
    pub before_tokens: usize,
    pub after_tokens: usize,
    pub compacted_messages: usize,
    pub at: String,
}

/// Estimates token usage for a single message including tool call arguments and images.
pub fn estimate_message_tokens(msg: &LlmMessage) -> usize {
    let tool_tokens: usize = msg
        .tool_calls
        .iter()
        .map(|c| estimate_tokens(&c.name) + estimate_tokens(&c.arguments_json))
        .sum();
    estimate_tokens(&msg.content) + tool_tokens + msg.images.len() * 1_536 + 4
}

/// Estimates total token usage across a conversation history slice.
pub fn estimate_messages_tokens(messages: &[LlmMessage]) -> usize {
    messages.iter().map(estimate_message_tokens).sum()
}

/// Compacts middle conversation turns when estimated tokens exceed `threshold_ratio * budget_tokens`.
pub fn compact_messages(
    messages: &[LlmMessage],
    budget_tokens: usize,
    threshold_ratio: f64,
    keep_recent: usize,
) -> (Vec<LlmMessage>, Option<CompactionRecord>) {
    let before = estimate_messages_tokens(messages);
    let threshold = ((budget_tokens as f64) * threshold_ratio).floor() as usize;
    if messages.is_empty() || before <= threshold {
        return (messages.to_vec(), None);
    }

    let leading_end = messages.iter().take_while(|m| m.role == "system").count();
    let leading = &messages[..leading_end];
    let body = &messages[leading_end..];
    if body.len() <= 2 {
        return (messages.to_vec(), None);
    }

    let keep = keep_recent.max(1);
    let recent_start = body.len().saturating_sub(keep).max(1);
    let task_msg = &body[0];
    let middle = &body[1..recent_start];
    if middle.is_empty() {
        return (messages.to_vec(), None);
    }

    let mut summary_lines = vec!["## Compacted Earlier Execution Summary".to_string()];
    for m in middle {
        let preview = truncate_str(m.content.trim(), 220);
        if !preview.is_empty() {
            summary_lines.push(format!("- [{}]: {}", m.role, preview));
        }
    }
    let summary_msg = LlmMessage::text("system", summary_lines.join("\n"));

    let mut compacted = Vec::with_capacity(leading.len() + 2 + (body.len() - recent_start));
    compacted.extend_from_slice(leading);
    compacted.push(summary_msg);
    compacted.push(task_msg.clone());
    // Convert retained tail to safe plain-text turns so tool_call_id references are never orphaned.
    for m in &body[recent_start..] {
        if m.role == "tool" {
            compacted.push(LlmMessage::text(
                "user",
                format!(
                    "[Tool result {}]: {}",
                    m.name.as_deref().unwrap_or("tool"),
                    truncate_str(&m.content, 1_500)
                ),
            ));
        } else if !m.tool_calls.is_empty() {
            let names: Vec<&str> = m.tool_calls.iter().map(|c| c.name.as_str()).collect();
            compacted.push(LlmMessage::text(
                "assistant",
                format!("{} [called tools: {}]", m.content, names.join(", ")),
            ));
        } else {
            compacted.push(m.clone());
        }
    }

    let after = estimate_messages_tokens(&compacted);
    let record = CompactionRecord {
        reason: format!(
            "Exceeded {}% context budget ({before}/{budget_tokens} tokens)",
            (threshold_ratio * 100.0).round() as usize
        ),
        before_tokens: before,
        after_tokens: after,
        compacted_messages: middle.len(),
        at: now_iso(),
    };
    (compacted, Some(record))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_long_middle_history_without_orphan_tool_messages() {
        let mut msgs = vec![
            LlmMessage::text("system", "sys"),
            LlmMessage::text("user", "Initial task brief"),
        ];
        for i in 0..12 {
            msgs.push(LlmMessage::text(
                "assistant",
                format!("Step {i}: {}", "x".repeat(400)),
            ));
            msgs.push(LlmMessage {
                role: "tool".into(),
                content: format!("Result {i}: {}", "y".repeat(400)),
                images: vec![],
                tool_calls: vec![],
                tool_call_id: Some(format!("tc_{i}")),
                name: Some("kb_search".into()),
            });
        }
        let (compacted, rec) = compact_messages(&msgs, 1_000, 0.7, 4);
        assert!(rec.is_some());
        assert!(compacted.iter().all(|m| m.role != "tool"));
    }
}
