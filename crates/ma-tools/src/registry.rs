//! Tool registry, grant enforcement, catalog metadata, and built-in agent tool handlers.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use ma_core::{is_kb_category, truncate_str, AppError, AppResult, KB_CATEGORY_CODES};
use ma_db::repos::knowledge::UpsertDocumentInput;
use ma_db::{Repos, ResolvedAgent};
use ma_kb::{chunk_markdown, embed_chunks, hybrid_retrieve, EmbeddingProvider};

use crate::smtp::{send_smtp_email, EmailPayload, SmtpConfig};
use crate::social_browser::BrowserWorkerClient;
use crate::ssrf::assert_public_url;

/// Metadata describing an available built-in tool for the Team configuration UI and LLM schemas.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCatalogItem {
    pub name: String,
    pub description: String,
    pub requires_approval: bool,
    pub parameters: Value,
    pub timeout_ms: u64,
}

/// Execution context passed to every tool invocation carrying verified tenancy and agent identity.
#[derive(Debug, Clone)]
pub struct ToolContext {
    pub company_id: String,
    pub actor_user_id: Option<String>,
    pub agent: ResolvedAgent,
    pub task_id: Option<String>,
    pub conversation_id: Option<String>,
}

/// Outcome returned by a tool handler to the agent tool loop.
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
    pub data: Option<Value>,
}

/// Central tool registry holding shared dependencies for executing agent tools.
#[derive(Clone)]
pub struct ToolRegistry {
    pub repos: Repos,
    pub embeddings: EmbeddingProvider,
    pub client: Client,
    pub companies_root: PathBuf,
    pub browser_worker: BrowserWorkerClient,
    catalog: Vec<ToolCatalogItem>,
}

impl ToolRegistry {
    /// Constructs a `ToolRegistry` containing all canonical built-in marketing tools.
    pub fn new(
        repos: Repos,
        embeddings: EmbeddingProvider,
        client: Client,
        companies_root: PathBuf,
        browser_worker: BrowserWorkerClient,
    ) -> Self {
        Self {
            repos,
            embeddings,
            client,
            companies_root,
            browser_worker,
            catalog: build_builtin_catalog(),
        }
    }

    /// Lists all registered built-in tools.
    pub fn catalog(&self) -> &[ToolCatalogItem] {
        &self.catalog
    }

    /// Returns `true` when `tool` is safe for read-only sub-agent Q&A and Leader triage runs.
    ///
    /// Strips all approval-gated outward actions, workspace/KB mutators, and recursive
    /// collaboration tools so sub-agents can only inspect data and answer questions.
    pub fn is_read_only_tool(tool: &ToolCatalogItem) -> bool {
        if tool.requires_approval {
            return false;
        }
        !matches!(
            tool.name.as_str(),
            "kb_write"
                | "files_write"
                | "artifact_publish"
                | "browser_job_create"
                | "browser_content"
                | "agent_ask"
                | "agent_escalate"
                | "blocker_report"
                | "task_create"
                | "task_assign"
        )
    }

    /// Returns tool catalog items filtered strictly to those granted to `agent`.
    pub fn tools_for_agent(&self, agent: &ResolvedAgent) -> Vec<ToolCatalogItem> {
        let mut out: Vec<ToolCatalogItem> = self
            .catalog
            .iter()
            .filter(|t| agent.tool_names.iter().any(|g| g == &t.name))
            .cloned()
            .collect();

        // Automatically expose `skill_read` when any granted skill carries reference files.
        let has_refs = agent.skills.iter().any(|s| {
            s.references
                .as_ref()
                .map(|r| !r.is_empty())
                .unwrap_or(false)
        });
        if has_refs {
            out.push(ToolCatalogItem {
                name: "skill_read".to_string(),
                description: "Read a reference file attached to one of your granted skills."
                    .to_string(),
                requires_approval: false,
                timeout_ms: 15_000,
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "skill": { "type": "string" },
                        "path": { "type": "string" }
                    },
                    "required": ["skill", "path"]
                }),
            });
        }
        out
    }

    /// Executes a named tool after enforcing that the agent's preset explicitly grants it.
    pub async fn execute(&self, name: &str, args: &Value, ctx: &ToolContext) -> ToolOutput {
        // Security boundary: verify tool grant unless synthetic `skill_read` with references.
        if name == "skill_read" {
            return handle_skill_read(args, ctx);
        }
        if !ctx.agent.tool_names.iter().any(|t| t == name) {
            return ToolOutput {
                content: format!(
                    "[ERROR] Agent '{}' is not granted tool '{}'.",
                    ctx.agent.role, name
                ),
                is_error: true,
                data: None,
            };
        }

        let timeout_ms = self
            .catalog
            .iter()
            .find(|t| t.name == name)
            .map(|t| t.timeout_ms)
            .unwrap_or(30_000);

        let fut = self.dispatch_granted(name, args, ctx);
        match tokio::time::timeout(Duration::from_millis(timeout_ms), fut).await {
            Ok(Ok(output)) => output,
            Ok(Err(err)) => ToolOutput {
                content: format!("[ERROR] {err}"),
                is_error: true,
                data: None,
            },
            Err(_) => ToolOutput {
                content: format!("[ERROR] Tool '{name}' timed out after {timeout_ms}ms."),
                is_error: true,
                data: None,
            },
        }
    }

    async fn dispatch_granted(
        &self,
        name: &str,
        args: &Value,
        ctx: &ToolContext,
    ) -> AppResult<ToolOutput> {
        match name {
            "kb_search" => self.tool_kb_search(args, ctx).await,
            "kb_read" => self.tool_kb_read(args, ctx),
            "kb_write" => self.tool_kb_write(args, ctx).await,
            "content_tracker_read" => crate::content_tracker::execute_content_tracker_read(
                &self.repos,
                &ctx.company_id,
                args,
            ),
            "gsc_query" => {
                crate::gsc::execute_gsc_query(&self.client, &self.repos, &ctx.company_id, args)
                    .await
            }
            "gsc_inspect_url" => {
                crate::gsc::execute_gsc_inspect_url(
                    &self.client,
                    &self.repos,
                    &ctx.company_id,
                    args,
                )
                .await
            }
            "gsc_opportunities" => {
                crate::gsc::execute_gsc_opportunities(
                    &self.client,
                    &self.repos,
                    &ctx.company_id,
                    args,
                )
                .await
            }
            "files_list" => self.tool_files_list(args, ctx),
            "files_read" => self.tool_files_read(args, ctx),
            "files_write" => self.tool_files_write(args, ctx),
            "artifact_publish" => self.tool_artifact_publish(args, ctx),
            "agent_escalate" | "blocker_report" => self.tool_blocker_report(args, ctx),
            "agent_ask" => self.tool_agent_ask(args, ctx),
            "http_fetch" => self.tool_http_fetch(args).await,
            "web_search" => self.tool_firecrawl_search(args, ctx).await,
            "web_scrape" | "competitor_watch" => self.tool_firecrawl_scrape(args, ctx).await,
            "email_send" => self.tool_email_send(args, ctx).await,
            "browser_channels" => self.tool_browser_channels(ctx),
            "browser_content" => self.tool_browser_content(args, ctx),
            "browser_job_create" => self.tool_browser_job_create(args, ctx),
            "browser_step" => self.tool_browser_step(args, ctx).await,
            "wordpress_sites" => self.tool_wordpress_sites(ctx),
            other => Ok(ToolOutput {
                content: format!(
                    "Tool '{other}' requires an active external integration connection in Settings."
                ),
                is_error: false,
                data: None,
            }),
        }
    }

    async fn tool_kb_search(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let query = str_arg(args, "query")?;
        let top_k = args.get("topK").and_then(Value::as_u64).unwrap_or(6) as usize;
        let hits = hybrid_retrieve(
            &self.repos,
            &self.embeddings,
            &ctx.company_id,
            &ctx.agent.knowledge_read,
            &query,
            top_k,
        )
        .await?;
        if hits.is_empty() {
            return Ok(ToolOutput {
                content: "No matching documents found within your permitted knowledge categories."
                    .to_string(),
                is_error: false,
                data: Some(json!([])),
            });
        }
        let mut lines = Vec::new();
        for (i, h) in hits.iter().enumerate() {
            lines.push(format!(
                "[{}] {} ({}) — {}\n{}",
                i + 1,
                h.title,
                h.heading_url.as_deref().unwrap_or(&h.path),
                h.category,
                truncate_str(&h.text, 600)
            ));
        }
        Ok(ToolOutput {
            content: lines.join("\n\n"),
            is_error: false,
            data: serde_json::to_value(&hits).ok(),
        })
    }

    fn tool_kb_read(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let path = str_arg(args, "path")?;
        let doc = self
            .repos
            .knowledge
            .find_document(&ctx.company_id, &path)?
            .ok_or_else(|| {
                AppError::not_found(format!("Knowledge document '{path}' not found."))
            })?;
        if !ctx.agent.knowledge_read.iter().any(|c| c == &doc.category) {
            return Err(AppError::forbidden(format!(
                "Agent '{}' cannot read knowledge category '{}'.",
                ctx.agent.role, doc.category
            ))
            .with_key("errors.kb.readDenied")
            .with_param("category", doc.category));
        }
        Ok(ToolOutput {
            content: doc.content.unwrap_or_default(),
            is_error: false,
            data: Some(json!({ "id": doc.id, "path": doc.path, "title": doc.title })),
        })
    }

    async fn tool_kb_write(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let path = str_arg(args, "path")?;
        let title = str_arg(args, "title")?;
        let category = str_arg(args, "category")?;
        let content = str_arg(args, "content")?;
        if !is_kb_category(&category) {
            return Err(AppError::validation(format!(
                "Invalid knowledge category '{category}'. Expected one of: {}",
                KB_CATEGORY_CODES.join(", ")
            )));
        }
        if !ctx.agent.knowledge_write.iter().any(|c| c == &category) {
            return Err(AppError::forbidden(format!(
                "Agent '{}' cannot write to knowledge category '{}'.",
                ctx.agent.role, category
            ))
            .with_key("errors.kb.writeDenied")
            .with_param("category", category)
            .with_param("allowed", ctx.agent.knowledge_write.join(", ")));
        }
        let tags: Vec<String> = args
            .get("tags")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let chunks = chunk_markdown(&content, None, Some(&category));
        let (doc, stored) = self.repos.knowledge.upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: ctx.company_id.clone(),
                path: path.clone(),
                title,
                category,
                tags,
                content,
                source: format!("agent:{}", ctx.agent.role),
                created_by: ctx.actor_user_id.clone(),
                original_name: None,
                mime_type: Some("text/markdown".to_string()),
                size_bytes: None,
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: None,
            },
            &chunks,
        )?;
        let _ = embed_chunks(&self.repos, &self.embeddings, &ctx.company_id, &stored).await;
        Ok(ToolOutput {
            content: format!(
                "Saved knowledge document '{}' (version {}).",
                doc.path, doc.version
            ),
            is_error: false,
            data: Some(json!({ "id": doc.id, "path": doc.path, "version": doc.version })),
        })
    }

    fn company_file_path(&self, company_id: &str, rel: &str) -> AppResult<PathBuf> {
        let root = self.companies_root.join(company_id);
        let candidate = Path::new(rel);
        for comp in candidate.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                return Err(AppError::forbidden(
                    "Path traversal outside company workspace is forbidden.",
                ));
            }
        }
        Ok(root.join(candidate))
    }

    fn tool_files_list(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let rel = args.get("dir").and_then(Value::as_str).unwrap_or("");
        let target = self.company_file_path(&ctx.company_id, rel)?;
        if !target.exists() {
            return Ok(ToolOutput {
                content: "Directory is empty.".to_string(),
                is_error: false,
                data: Some(json!([])),
            });
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(&target)
            .map_err(|e| AppError::tool_error(format!("Failed reading directory: {e}")))?
            .flatten()
        {
            names.push(entry.file_name().to_string_lossy().to_string());
        }
        names.sort();
        Ok(ToolOutput {
            content: names.join("\n"),
            is_error: false,
            data: Some(json!(names)),
        })
    }

    fn tool_files_read(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let rel = str_arg(args, "path")?;
        let target = self.company_file_path(&ctx.company_id, &rel)?;
        let content = fs::read_to_string(&target)
            .map_err(|e| AppError::not_found(format!("Unable to read file '{rel}': {e}")))?;
        Ok(ToolOutput {
            content,
            is_error: false,
            data: None,
        })
    }

    fn tool_files_write(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let rel = str_arg(args, "path")?;
        let content = str_arg(args, "content")?;
        let target = self.company_file_path(&ctx.company_id, &rel)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::tool_error(format!("Failed creating folder: {e}")))?;
        }
        fs::write(&target, content.as_bytes())
            .map_err(|e| AppError::tool_error(format!("Failed writing file: {e}")))?;
        Ok(ToolOutput {
            content: format!("Wrote {} bytes to '{rel}'.", content.len()),
            is_error: false,
            data: Some(json!({ "path": rel })),
        })
    }

    fn tool_artifact_publish(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let name = str_arg(args, "name")?;
        let kind = args
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("markdown");
        let content = args.get("content").and_then(Value::as_str);
        let path = args.get("path").and_then(Value::as_str);
        let art = self.repos.work.add_artifact(
            &ctx.company_id,
            ctx.task_id.as_deref(),
            &name,
            kind,
            content,
            path,
            Some(json!({ "author": ctx.agent.role })),
        )?;
        Ok(ToolOutput {
            content: format!("Published artifact '{}' (id: {}).", art.name, art.id),
            is_error: false,
            data: Some(json!({ "artifactId": art.id, "name": art.name })),
        })
    }

    fn tool_blocker_report(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let message = args
            .get("reason")
            .or_else(|| args.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("Blocker reported");
        let msg = self.repos.work.add_agent_message(
            &ctx.company_id,
            &ctx.agent.role,
            "marketing-leader",
            ctx.task_id.as_deref(),
            "blocker",
            message,
        )?;
        Ok(ToolOutput {
            content: format!("Blocker escalated to Leader (message id: {}).", msg.id),
            is_error: false,
            data: Some(json!({ "messageId": msg.id })),
        })
    }

    fn tool_agent_ask(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let to_role = str_arg(args, "toRole")?;
        let question = str_arg(args, "question")?;
        let msg = self.repos.work.add_agent_message(
            &ctx.company_id,
            &ctx.agent.role,
            &to_role,
            ctx.task_id.as_deref(),
            "request",
            &question,
        )?;
        Ok(ToolOutput {
            content: format!("Recorded inquiry to '{to_role}' (message id: {}).", msg.id),
            is_error: false,
            data: Some(json!({ "messageId": msg.id })),
        })
    }

    async fn tool_http_fetch(&self, args: &Value) -> AppResult<ToolOutput> {
        let url_str = str_arg(args, "url")?;
        let parsed = assert_public_url(&url_str, false).await?;
        let resp = self
            .client
            .get(parsed)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("HTTP fetch failed: {e}")))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        let stripped = strip_html_tags(&body);
        Ok(ToolOutput {
            content: format!("HTTP {status}\n\n{}", truncate_str(&stripped, 8_000)),
            is_error: !(200..300).contains(&status),
            data: Some(json!({ "status": status })),
        })
    }

    async fn tool_firecrawl_search(
        &self,
        args: &Value,
        ctx: &ToolContext,
    ) -> AppResult<ToolOutput> {
        let query = str_arg(args, "query")?;
        let (base_url, api_key) = self.require_firecrawl(&ctx.company_id)?;
        assert_public_url(&base_url, false).await?;
        let resp = self
            .client
            .post(format!("{base_url}/v1/search"))
            .bearer_auth(&api_key)
            .timeout(Duration::from_secs(30))
            .json(&json!({ "query": query, "limit": args.get("limit").and_then(Value::as_u64).unwrap_or(5) }))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Firecrawl search failed: {e}")))?;
        let text = resp.text().await.unwrap_or_default();
        Ok(ToolOutput {
            content: truncate_str(&text, 10_000),
            is_error: false,
            data: None,
        })
    }

    async fn tool_firecrawl_scrape(
        &self,
        args: &Value,
        ctx: &ToolContext,
    ) -> AppResult<ToolOutput> {
        let url_str = str_arg(args, "url")?;
        let _ = assert_public_url(&url_str, false).await?;
        let (base_url, api_key) = self.require_firecrawl(&ctx.company_id)?;
        assert_public_url(&base_url, false).await?;
        let resp = self
            .client
            .post(format!("{base_url}/v1/scrape"))
            .bearer_auth(&api_key)
            .timeout(Duration::from_secs(45))
            .json(&json!({ "url": url_str, "formats": ["markdown"] }))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Firecrawl scrape failed: {e}")))?;
        let text = resp.text().await.unwrap_or_default();
        Ok(ToolOutput {
            content: truncate_str(&text, 12_000),
            is_error: false,
            data: None,
        })
    }

    fn require_firecrawl(&self, company_id: &str) -> AppResult<(String, String)> {
        let integration = self
            .repos
            .accounting
            .find_integration_by_kind(company_id, "firecrawl")?
            .ok_or_else(|| {
                AppError::needs_configuration("Firecrawl integration is not configured.")
                    .with_key("errors.tool.notConfigured")
                    .with_param("tool", "firecrawl")
            })?;
        let cfg = self
            .repos
            .accounting
            .decrypt_integration_config(&integration)?
            .ok_or_else(|| AppError::needs_configuration("Firecrawl config missing."))?;
        let api_key = cfg
            .get("apiKey")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let base_url = cfg
            .get("baseUrl")
            .and_then(Value::as_str)
            .unwrap_or("https://api.firecrawl.dev")
            .trim_end_matches('/')
            .to_string();
        Ok((base_url, api_key))
    }

    async fn tool_email_send(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let to = str_arg(args, "to")?;
        let subject = str_arg(args, "subject")?;
        let body = str_arg(args, "body")?;
        if ctx.agent.preset.require_approval {
            let art = self.repos.work.add_artifact(
                &ctx.company_id,
                ctx.task_id.as_deref(),
                &format!("Email Draft: {subject}"),
                "markdown",
                Some(&format!("To: {to}\nSubject: {subject}\n\n{body}")),
                None,
                Some(json!({ "kind": "email-draft", "to": to })),
            )?;
            return Ok(ToolOutput {
                content: format!(
                    "Approval is required before sending outbound email. Saved draft artifact '{}'.",
                    art.id
                ),
                is_error: false,
                data: Some(json!({ "draftArtifactId": art.id })),
            });
        }
        let integration = self
            .repos
            .accounting
            .find_integration_by_kind(&ctx.company_id, "email-smtp")?
            .ok_or_else(|| AppError::needs_configuration("email-smtp is not configured."))?;
        let cfg_val = self
            .repos
            .accounting
            .decrypt_integration_config(&integration)?
            .ok_or_else(|| AppError::needs_configuration("Missing SMTP config."))?;
        let smtp = SmtpConfig {
            host: cfg_val
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            port: cfg_val.get("port").and_then(Value::as_u64).unwrap_or(587) as u16,
            username: cfg_val
                .get("user")
                .or_else(|| cfg_val.get("username"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            password: cfg_val
                .get("pass")
                .or_else(|| cfg_val.get("password"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            from: cfg_val
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            secure: cfg_val
                .get("secure")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        };
        send_smtp_email(
            &smtp,
            &EmailPayload {
                to: to.clone(),
                subject,
                body,
            },
        )
        .await?;
        Ok(ToolOutput {
            content: format!("Email sent to {to}."),
            is_error: false,
            data: None,
        })
    }

    fn tool_browser_channels(&self, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let channels = self.repos.social_browser.list_channels(&ctx.company_id)?;
        Ok(ToolOutput {
            content: serde_json::to_string_pretty(&channels).unwrap_or_default(),
            is_error: false,
            data: serde_json::to_value(&channels).ok(),
        })
    }

    fn tool_browser_content(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        if let (Some(title), Some(body)) = (
            args.get("title").and_then(Value::as_str),
            args.get("body").and_then(Value::as_str),
        ) {
            let created = self
                .repos
                .social_browser
                .create_content(&ctx.company_id, title, body)?;
            return Ok(ToolOutput {
                content: serde_json::to_string_pretty(&created).unwrap_or_default(),
                is_error: false,
                data: serde_json::to_value(&created).ok(),
            });
        }
        let contents = self.repos.social_browser.list_contents(&ctx.company_id)?;
        Ok(ToolOutput {
            content: serde_json::to_string_pretty(&contents).unwrap_or_default(),
            is_error: false,
            data: serde_json::to_value(&contents).ok(),
        })
    }

    fn tool_browser_job_create(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let channel_id = str_arg(args, "channelId")?;
        let kind = args.get("kind").and_then(Value::as_str).unwrap_or("read");
        let instructions = str_arg(args, "instructions")?;
        let idem = str_arg(args, "idempotencyKey")?;
        let actor = ctx.actor_user_id.as_deref().unwrap_or("system");
        let job = self.repos.social_browser.create_job(
            &ctx.company_id,
            &channel_id,
            args.get("contentId").and_then(Value::as_str),
            kind,
            &instructions,
            &idem,
            actor,
        )?;
        Ok(ToolOutput {
            content: serde_json::to_string_pretty(&job).unwrap_or_default(),
            is_error: false,
            data: serde_json::to_value(&job).ok(),
        })
    }

    async fn tool_browser_step(&self, args: &Value, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let job_id = str_arg(args, "jobId")?;
        let job = self
            .repos
            .social_browser
            .find_job(&ctx.company_id, &job_id)?
            .ok_or_else(|| AppError::not_found("Browser job not found."))?;
        let channel = self
            .repos
            .social_browser
            .find_channel(&ctx.company_id, &job.channel_id)?
            .ok_or_else(|| AppError::not_found("Browser channel not found."))?;
        let mut payload = args.clone();
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("entryUrl".to_string(), json!(channel.entry_url));
            obj.insert("allowedHosts".to_string(), json!(channel.allowed_hosts));
            obj.insert("kind".to_string(), json!(job.kind));
        }
        let resp = self
            .browser_worker
            .agent_step(&self.repos, &ctx.company_id, &channel.desktop_id, &payload)
            .await?;
        let _ = self.repos.social_browser.add_job_event(
            &job.id,
            args.get("action").and_then(Value::as_str).unwrap_or("step"),
            &truncate_str(&resp.to_string(), 500),
        );
        Ok(ToolOutput {
            content: serde_json::to_string_pretty(&resp).unwrap_or_default(),
            is_error: false,
            data: Some(resp),
        })
    }

    fn tool_wordpress_sites(&self, ctx: &ToolContext) -> AppResult<ToolOutput> {
        let sites = self.repos.wordpress.list_sites(&ctx.company_id)?;
        Ok(ToolOutput {
            content: serde_json::to_string_pretty(&sites).unwrap_or_default(),
            is_error: false,
            data: serde_json::to_value(&sites).ok(),
        })
    }
}

fn handle_skill_read(args: &Value, ctx: &ToolContext) -> ToolOutput {
    let skill_name = args.get("skill").and_then(Value::as_str).unwrap_or("");
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    for skill in &ctx.agent.skills {
        if skill.name == skill_name {
            if let Some(ref refs) = skill.references {
                if let Some(found) = refs.iter().find(|r| r.path == path) {
                    return ToolOutput {
                        content: found.content.clone(),
                        is_error: false,
                        data: None,
                    };
                }
            }
        }
    }
    ToolOutput {
        content: format!("[ERROR] Reference '{path}' not found in skill '{skill_name}'."),
        is_error: true,
        data: None,
    }
}

fn str_arg(args: &Value, key: &str) -> AppResult<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::validation(format!("Missing required string parameter '{key}'.")))
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len().min(16_384));
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn build_builtin_catalog() -> Vec<ToolCatalogItem> {
    let items: &[(&str, &str, bool, u64, Value)] = &[
        ("kb_search", "Search permitted company knowledge base categories using hybrid FTS5 + vector search.", false, 20_000, json!({"type":"object","properties":{"query":{"type":"string"},"topK":{"type":"integer"}},"required":["query"]})),
        ("kb_read", "Read the full Markdown content of a permitted knowledge document by path.", false, 15_000, json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]})),
        ("kb_write", "Create or update a Markdown document in a writable knowledge category.", false, 30_000, json!({"type":"object","properties":{"path":{"type":"string"},"title":{"type":"string"},"category":{"type":"string"},"content":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}}},"required":["path","title","category","content"]})),
        ("content_tracker_read", "Inspect connected Google Sheets editorial trackers (list sources, browse tabs, inspect a Post ID across tabs, or run 7-step SEO SOP and backlink triage audits).", false, 15_000, json!({"type":"object","properties":{"action":{"type":"string","enum":["list","tabs","entry","audit"]},"sourceId":{"type":"string"},"website":{"type":"string"},"tab":{"type":"string"},"postId":{"type":"string"},"query":{"type":"string"},"offset":{"type":"integer"},"limit":{"type":"integer"}}})),
        ("files_list", "List files inside the company workspace directory.", false, 10_000, json!({"type":"object","properties":{"dir":{"type":"string"}}})),
        ("files_read", "Read a file inside the company workspace directory.", false, 10_000, json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]})),
        ("files_write", "Write a file inside the company workspace directory.", false, 15_000, json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]})),
        ("artifact_publish", "Publish a deliverable artifact (markdown, json, csv, html, link).", false, 15_000, json!({"type":"object","properties":{"name":{"type":"string"},"kind":{"type":"string"},"content":{"type":"string"},"path":{"type":"string"}},"required":["name"]})),
        ("task_create", "Create a structured specialist task.", false, 15_000, json!({"type":"object","properties":{"title":{"type":"string"},"briefMd":{"type":"string"},"assigneeRole":{"type":"string"}},"required":["title","briefMd"]})),
        ("task_assign", "Assign a task to a specialist role.", false, 15_000, json!({"type":"object","properties":{"taskId":{"type":"string"},"role":{"type":"string"}},"required":["taskId","role"]})),
        ("agent_ask", "Ask another specialist agent (or marketing-leader) a targeted question and receive their real, evidence-backed reply. Use when missing information belongs to another role's knowledge scope.", false, 60_000, json!({"type":"object","properties":{"toRole":{"type":"string","description":"Canonical role to ask: market-research, seo-technical, web-technical, content-writer, social-media, paid-media, email-crm, design-video, analytics, community-care, or marketing-leader."},"question":{"type":"string","description":"Specific question the peer specialist can answer from their knowledge scope or read-only tools."},"context":{"type":"string","description":"Optional concise task context helping the peer give an exact answer."}},"required":["toRole","question"]})),
        ("agent_escalate", "Escalate missing business context, policy risk, or a blocker to the Marketing Leader. The Leader checks the full company KB and campaign brief first; if still missing, the task pauses in 'blocked' status to ask the user.", false, 60_000, json!({"type":"object","properties":{"reason":{"type":"string","description":"Why you cannot complete the task without this information or decision."},"questions":{"type":"array","items":{"type":"string"},"description":"Optional 1-3 concrete questions needed to unblock the task."}},"required":["reason"]})),
        ("blocker_report", "Report missing data or a blocker to the Marketing Leader. The Leader checks the full company KB and brief first; if still missing, the task pauses in 'blocked' status to ask the user.", false, 60_000, json!({"type":"object","properties":{"reason":{"type":"string","description":"Why the task is blocked."},"questions":{"type":"array","items":{"type":"string"},"description":"Optional 1-3 concrete questions needed to unblock the task."}},"required":["reason"]})),
        ("http_fetch", "Fetch a public HTTP/HTTPS web page (SSRF protected).", false, 25_000, json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"]})),
        ("web_search", "Search the web via Firecrawl.", false, 30_000, json!({"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer"}},"required":["query"]})),
        ("web_scrape", "Scrape a public web page to Markdown via Firecrawl.", false, 45_000, json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"]})),
        ("competitor_watch", "Inspect a competitor web page via Firecrawl.", false, 45_000, json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"]})),
        ("gsc_query", "Query Google Search Console performance metrics (queries, pages, daily trends, or query+page pairs) for a company website.", false, 30_000, json!({"type":"object","properties":{"siteUrl":{"type":"string","description":"Optional GSC property URL or propertyId; defaults to the company's default bound property."},"startDate":{"type":"string","description":"YYYY-MM-DD start date (defaults to 28-day window)."},"endDate":{"type":"string","description":"YYYY-MM-DD end date (defaults to today minus 3 days)."},"dimensions":{"type":"array","items":{"type":"string","enum":["query","page","date","device","country"]},"default":["query"]},"rowLimit":{"type":"integer","minimum":1,"maximum":500,"default":50},"urlFilter":{"type":"string","description":"Optional substring filter on page URL."},"queryFilter":{"type":"string","description":"Optional substring filter on search query."}}})),
        ("gsc_inspect_url", "Inspect URL indexing status, canonical, robots, and crawl state in Google Search Console.", false, 30_000, json!({"type":"object","properties":{"url":{"type":"string","description":"Full https:// URL to inspect."},"siteUrl":{"type":"string","description":"Optional GSC property URL or propertyId."}},"required":["url"]})),
        ("gsc_opportunities", "Read prioritized SEO opportunities from Google Search Console (striking_distance, low_ctr, content_decay, content_gap, cannibalization) to decide which pages to update or what new content to write.", false, 35_000, json!({"type":"object","properties":{"propertyId":{"type":"string","description":"Optional bound GSC propertyId or siteUrl; defaults to default property."},"rangeDays":{"type":"integer","enum":[7,28,90],"default":28},"kind":{"type":"string","enum":["striking_distance","low_ctr","content_decay","content_gap","cannibalization"]},"forceSync":{"type":"boolean","default":false}}})),
        ("ga4_report", "Run a Google Analytics 4 metrics report.", false, 30_000, json!({"type":"object","properties":{"startDate":{"type":"string"},"endDate":{"type":"string"}},"required":["startDate","endDate"]})),
        ("sheets_write", "Write tabular rows to Google Sheets.", true, 30_000, json!({"type":"object","properties":{"spreadsheetId":{"type":"string"},"range":{"type":"string"},"values":{"type":"array"}},"required":["spreadsheetId","range","values"]})),
        ("meta_insights", "Read Meta Page/Ads insights.", false, 30_000, json!({"type":"object","properties":{"metric":{"type":"string"}}})),
        ("meta_publish", "Create a Meta Page post draft or publish when approved.", true, 30_000, json!({"type":"object","properties":{"message":{"type":"string"},"published":{"type":"boolean"}},"required":["message"]})),
        ("linkedin_publish", "Create a LinkedIn post draft or publish when approved.", true, 30_000, json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]})),
        ("linkedin_insights", "Read LinkedIn Page analytics.", false, 30_000, json!({"type":"object","properties":{}})),
        ("ads_meta", "Inspect or plan Meta Ads campaigns.", true, 30_000, json!({"type":"object","properties":{"action":{"type":"string"}},"required":["action"]})),
        ("ads_google", "Inspect or plan Google Ads campaigns.", true, 30_000, json!({"type":"object","properties":{"action":{"type":"string"}},"required":["action"]})),
        ("email_send", "Create an email draft or send via configured SMTP.", true, 30_000, json!({"type":"object","properties":{"to":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}},"required":["to","subject","body"]})),
        ("browser_channels", "List configured remote social browser channels.", false, 15_000, json!({"type":"object","properties":{}})),
        ("browser_content", "List or create social browser content drafts.", false, 15_000, json!({"type":"object","properties":{"title":{"type":"string"},"body":{"type":"string"}}})),
        ("browser_job_create", "Create an idempotent social browser job.", false, 15_000, json!({"type":"object","properties":{"channelId":{"type":"string"},"kind":{"type":"string"},"instructions":{"type":"string"},"idempotencyKey":{"type":"string"}},"required":["channelId","instructions","idempotencyKey"]})),
        ("browser_step", "Execute one sequential step on a remote social browser desktop.", true, 25_000, json!({"type":"object","properties":{"jobId":{"type":"string"},"action":{"type":"string"}},"required":["jobId","action"]})),
        ("wordpress_sites", "List configured WordPress sites for this company.", false, 15_000, json!({"type":"object","properties":{}})),
        ("wordpress_read", "Read posts, pages, menus, or settings from a WordPress site.", false, 30_000, json!({"type":"object","properties":{"siteId":{"type":"string"},"resource":{"type":"string"}},"required":["siteId"]})),
        ("wordpress_content", "Create or update WordPress posts/pages.", true, 45_000, json!({"type":"object","properties":{"siteId":{"type":"string"},"action":{"type":"string"}},"required":["siteId","action"]})),
        ("wordpress_seo", "Inspect or update WordPress SEO metadata.", true, 30_000, json!({"type":"object","properties":{"siteId":{"type":"string"}},"required":["siteId"]})),
        ("wordpress_admin", "Inspect WordPress plugin/theme admin state.", true, 30_000, json!({"type":"object","properties":{"siteId":{"type":"string"}},"required":["siteId"]})),
        ("wordpress_audit", "Run performance and technical audit on a WordPress site.", false, 90_000, json!({"type":"object","properties":{"siteId":{"type":"string"}},"required":["siteId"]})),
        ("wordpress_optimize", "Optimize WordPress assets and cache.", true, 60_000, json!({"type":"object","properties":{"siteId":{"type":"string"}},"required":["siteId"]})),
        ("wordpress_restore", "Restore a WordPress snapshot or verify backup status.", true, 60_000, json!({"type":"object","properties":{"siteId":{"type":"string"}},"required":["siteId"]})),
    ];

    items
        .iter()
        .map(|(name, desc, req_app, timeout, params)| ToolCatalogItem {
            name: (*name).to_string(),
            description: (*desc).to_string(),
            requires_approval: *req_app,
            parameters: params.clone(),
            timeout_ms: *timeout,
        })
        .collect()
}
