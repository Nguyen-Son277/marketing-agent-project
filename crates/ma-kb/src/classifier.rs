//! Background LLM classification worker for auto-classified knowledge base uploads.

use std::time::Duration;

use chrono::Utc;
use ma_llm::outbound::LlmClient as Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;
use tracing::{info, warn};

use ma_core::{is_kb_category, new_id, AppResult, KB_CATEGORY_CODES, LEADER_ROLE};
use ma_db::{KbSectionRecord, Repos};
use ma_llm::{complete_chat, resolve_model_chain, LlmChatRequest, LlmMessage, RouteRequirements};

use crate::chunker::chunk_markdown;
use crate::embeddings::EmbeddingProvider;
use crate::indexer::embed_chunks;

/// Company-level configuration for choosing which LLM classifies uploaded knowledge docs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeClassifierSettings {
    /// `"leader"` (use marketing-leader's model) or `"custom"` (explicit `model_fk` chain).
    pub mode: String,
    pub model_fk: Option<String>,
    #[serde(default)]
    pub fallback_model_fks: Vec<String>,
}

impl Default for KnowledgeClassifierSettings {
    fn default() -> Self {
        Self {
            mode: "leader".to_string(),
            model_fk: None,
            fallback_model_fks: Vec::new(),
        }
    }
}

/// Spawns the background auto-classification worker polling every 2 seconds until `shutdown` fires.
pub fn spawn_classification_worker(
    repos: Repos,
    embeddings: EmbeddingProvider,
    client: Client,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    let _ = repos.knowledge.recover_running_classification_jobs();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                _ = interval.tick() => {
                    match repos.knowledge.claim_next_classification_job() {
                        Ok(Some(job)) => {
                            if let Err(err) = process_classification_job(&repos, &embeddings, &client, &job.id, &job.company_id, &job.document_id, job.attempts).await {
                                warn!("[kb-classifier] job {} failed: {}", job.id, err);
                            }
                        }
                        Ok(None) => {}
                        Err(err) => warn!("[kb-classifier] poll error: {}", err),
                    }
                }
            }
        }
        info!("[kb-classifier] worker stopped");
    })
}

async fn process_classification_job(
    repos: &Repos,
    embeddings: &EmbeddingProvider,
    client: &Client,
    job_id: &str,
    company_id: &str,
    document_id: &str,
    attempts: i64,
) -> AppResult<()> {
    let Some(doc) = repos
        .knowledge
        .find_document_by_id(company_id, document_id)?
    else {
        repos.knowledge.finish_classification_job(
            job_id,
            "failed",
            Some("Document deleted"),
            None,
        )?;
        return Ok(());
    };
    let content = doc.content.clone().unwrap_or_default();
    let spans = split_into_sections(&content, 4_000);
    let mut classified_sections = Vec::new();

    // Try classifying via company's configured LLM; fall back cleanly to retry or deterministic default.
    let llm_result = classify_spans_with_llm(repos, client, company_id, &doc.title, &spans).await;
    match llm_result {
        Ok(assignments) => {
            for (ordinal, ((start, end, slice), (title, cat, tags, conf))) in
                spans.iter().zip(assignments).enumerate()
            {
                let safe_cat = if is_kb_category(&cat) {
                    cat
                } else {
                    "00-cong-ty".to_string()
                };
                classified_sections.push(KbSectionRecord {
                    id: new_id(),
                    company_id: company_id.to_string(),
                    document_id: document_id.to_string(),
                    ordinal: ordinal as i64,
                    start_offset: *start as i64,
                    end_offset: *end as i64,
                    title: if title.is_empty() {
                        format!("{} #{}", doc.title, ordinal + 1)
                    } else {
                        title
                    },
                    category: safe_cat,
                    tags_json: serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string()),
                    confidence: conf.clamp(0.0, 1.0),
                    assignment_source: "ai".to_string(),
                });
                let _ = slice;
            }
        }
        Err(err) => {
            let msg = err.to_string();
            if attempts < 3 {
                let backoff_secs = if attempts == 1 { 30 } else { 120 };
                let next_at = (Utc::now() + chrono::Duration::seconds(backoff_secs)).to_rfc3339();
                repos.knowledge.finish_classification_job(
                    job_id,
                    "pending",
                    Some(&msg),
                    Some(&next_at),
                )?;
            } else {
                repos
                    .knowledge
                    .finish_classification_job(job_id, "failed", Some(&msg), None)?;
                let _ = repos.notifications.observe_kb_classification_failed(
                    company_id,
                    document_id,
                    &doc.title,
                );
            }
            return Err(err);
        }
    }

    repos
        .knowledge
        .replace_sections(company_id, document_id, &classified_sections)?;

    let mut all_chunk_inputs = Vec::new();
    let mut ordinal_counter = 0i64;
    for (sec, (_, _, slice)) in classified_sections.iter().zip(spans.iter()) {
        for mut chunk in chunk_markdown(slice, Some(&sec.id), Some(&sec.category)) {
            chunk.ordinal = ordinal_counter;
            ordinal_counter += 1;
            all_chunk_inputs.push(chunk);
        }
    }

    let stored = repos
        .knowledge
        .replace_chunks(company_id, document_id, &all_chunk_inputs)?;
    embed_chunks(repos, embeddings, company_id, &stored).await?;
    repos
        .knowledge
        .finish_classification_job(job_id, "ready", None, None)?;
    Ok(())
}

async fn classify_spans_with_llm(
    repos: &Repos,
    client: &Client,
    company_id: &str,
    doc_title: &str,
    spans: &[(usize, usize, String)],
) -> AppResult<Vec<(String, String, Vec<String>, f64)>> {
    let settings = repos
        .accounting
        .get_setting::<KnowledgeClassifierSettings>(&format!(
            "knowledge-classification-model:{company_id}"
        ))?
        .unwrap_or_default();

    let candidate = if settings.mode == "custom" {
        if let Some(ref fk) = settings.model_fk {
            if let Some(model) = repos.llm.find_model(fk)? {
                repos
                    .llm
                    .find_provider(&model.provider_id)?
                    .map(|provider| (model, provider))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let (model, provider) = match candidate {
        Some(pair) => pair,
        None => {
            let leader = repos.team.resolve_agent(company_id, LEADER_ROLE)?;
            let chain = resolve_model_chain(repos, &leader, RouteRequirements::default())?;
            let first = chain.into_iter().next().unwrap();
            (first.model, first.provider)
        }
    };

    let key = repos
        .llm
        .select_provider_key(&provider, &[])?
        .map(|k| k.api_key)
        .unwrap_or_default();

    let mut prompt = format!(
        "Classify each section of document '{}' into one of these exact category codes: {}.\nReturn STRICT JSON: {{\"sections\":[{{\"id\":0,\"title\":\"...\",\"category\":\"00-cong-ty\",\"tags\":[\"...\"],\"confidence\":0.9}}]}}\n\n",
        doc_title,
        KB_CATEGORY_CODES.join(", ")
    );
    for (idx, (_, _, slice)) in spans.iter().enumerate() {
        prompt.push_str(&format!("--- SECTION {idx} ---\n{slice}\n\n"));
    }

    let resp = complete_chat(
        client,
        &provider,
        &key,
        &LlmChatRequest {
            model: model.model_id.clone(),
            messages: vec![
                LlmMessage::text(
                    "system",
                    "You are a strict JSON knowledge base document classifier.",
                ),
                LlmMessage::text("user", prompt),
            ],
            tools: Vec::new(),
            max_tokens: Some(1500),
            reasoning_effort: None,
            temperature: Some(0.1),
        },
        None,
    )
    .await?;

    let mut out = vec![(String::new(), "00-cong-ty".to_string(), Vec::new(), 0.7); spans.len()];
    if let Some(json_str) = extract_json_object(&resp.text) {
        if let Ok(parsed) = serde_json::from_str::<Value>(json_str) {
            if let Some(arr) = parsed.get("sections").and_then(Value::as_array) {
                for (i, item) in arr.iter().enumerate() {
                    let idx = item.get("id").and_then(Value::as_u64).unwrap_or(i as u64) as usize;
                    if idx < out.len() {
                        let title = item
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let cat = item
                            .get("category")
                            .and_then(Value::as_str)
                            .unwrap_or("00-cong-ty")
                            .to_string();
                        let tags: Vec<String> = item
                            .get("tags")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let conf = item
                            .get("confidence")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.8);
                        out[idx] = (title, cat, tags, conf);
                    }
                }
            }
        }
    }
    Ok(out)
}

fn split_into_sections(content: &str, max_chars: usize) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = content.chars().collect();
    if chars.is_empty() {
        return vec![(0, 0, String::new())];
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + max_chars).min(chars.len());
        let slice: String = chars[start..end].iter().collect();
        out.push((start, end, slice));
        start = end;
    }
    out
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    (end >= start).then_some(&raw[start..=end])
}
