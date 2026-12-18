//! Knowledge base CRUD, multipart document/image upload, binary download, vision analysis,
//! classification model settings & retry, section category edits, and reindex routes.

use std::collections::HashMap;
use std::path::PathBuf;

use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, Extensions, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{
    is_kb_category, new_id, resolve_locale, sha256_hex, slugify, AppError, KB_CATEGORY_CODES,
};
use ma_db::repos::knowledge::{UpdateDocumentContentInput, UpsertDocumentInput};
use ma_kb::{
    chunk_markdown, embed_chunks, extract_uploaded_file, hybrid_retrieve, index_company_directory,
    KnowledgeClassifierSettings,
};
use ma_llm::{complete_chat, LlmChatRequest, LlmImage, LlmMessage};

use crate::http::{
    require_auth_user, require_manage, require_member, require_membership, ApiError, ApiResult,
};
use crate::services::knowledge_profile::{build_knowledge_profile, generate_knowledge_digest};
use crate::services::view_mappers::{knowledge_doc_view, knowledge_list_response};
use crate::state::AppState;

const MAX_KB_UPLOAD_BYTES: usize = 30 * 1024 * 1024;

/// Registers all `/api/companies/{company_id}/knowledge*` routes.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/knowledge";
    Router::new()
        .route(base, get(list_knowledge).post(upsert_knowledge))
        .route(
            &format!("{base}/upload"),
            post(upload_knowledge).layer(DefaultBodyLimit::max(MAX_KB_UPLOAD_BYTES)),
        )
        .route(&format!("{base}/reindex"), post(reindex_knowledge))
        .route(&format!("{base}/jobs"), get(list_index_jobs))
        .route(&format!("{base}/stats"), get(knowledge_stats))
        .route(&format!("{base}/profile"), get(get_knowledge_profile))
        .route(
            &format!("{base}/profile/digest"),
            post(generate_profile_digest),
        )
        .route(&format!("{base}/search"), post(search_knowledge))
        .route(
            &format!("{base}/classification/settings"),
            get(get_classification_settings).put(put_classification_settings),
        )
        .route(
            &format!("{base}/classification/settings/test"),
            post(test_classification_settings),
        )
        .route(
            &format!("{base}/classification/retry"),
            post(retry_all_failed_classifications),
        )
        .route(
            &format!("{base}/{{doc_id}}"),
            get(get_document)
                .patch(update_document_metadata)
                .delete(delete_document),
        )
        .route(
            &format!("{base}/{{doc_id}}/content"),
            patch(update_document_content),
        )
        .route(
            &format!("{base}/{{doc_id}}/supersession"),
            patch(set_document_supersession),
        )
        .route(
            &format!("{base}/{{doc_id}}/original"),
            get(download_original),
        )
        .route(
            &format!("{base}/{{doc_id}}/download"),
            get(download_original),
        )
        .route(
            &format!("{base}/{{doc_id}}/image-metadata"),
            patch(update_image_metadata),
        )
        .route(
            &format!("{base}/{{doc_id}}/image-analysis"),
            post(run_image_analysis),
        )
        .route(
            &format!("{base}/{{doc_id}}/classification"),
            get(get_classification_job),
        )
        .route(
            &format!("{base}/{{doc_id}}/classification/retry"),
            post(retry_doc_classification),
        )
        .route(
            &format!("{base}/{{doc_id}}/sections/{{section_id}}"),
            patch(update_section_category),
        )
}

#[derive(Deserialize)]
struct KnowledgeQuery {
    category: Option<String>,
    q: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertKnowledgeBody {
    path: String,
    title: String,
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    content: String,
    #[serde(default)]
    supersedes: Vec<String>,
}

#[derive(Deserialize)]
struct UpdateDocMetaBody {
    title: String,
    category: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct UpdateImageMetaBody {
    product: Option<String>,
    brand: Option<String>,
    description: Option<String>,
    tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct UpdateSectionBody {
    category: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct ReindexBody {
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchKnowledgeBody {
    query: String,
    agent_role: Option<String>,
    categories: Option<Vec<String>>,
    top_k: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateDocContentBody {
    title: Option<String>,
    category: Option<String>,
    tags: Option<Vec<String>>,
    content: String,
    #[serde(default)]
    reclassify: bool,
    #[serde(default)]
    supersedes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetSupersessionBody {
    /// Replacement document ID to mark this document superseded, or `null` to restore it.
    superseded_by: Option<String>,
}

fn uploads_storage_path(state: &AppState, company_id: &str, key: &str) -> PathBuf {
    state
        .config
        .companies_root
        .join(company_id)
        .join("uploads")
        .join(key)
}

async fn list_knowledge(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<KnowledgeQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let res = knowledge_list_response(
        &state.repos,
        &company_id,
        q.category.as_deref(),
        q.q.as_deref(),
    )
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(res))
}

async fn upsert_knowledge(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpsertKnowledgeBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    if !is_kb_category(&body.category) {
        return Err(ApiError::from_headers(
            AppError::validation(format!("Invalid knowledge category '{}'.", body.category)),
            &headers,
        ));
    }
    let chunks = chunk_markdown(&body.content, None, Some(&body.category));
    let (doc, stored_chunks) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.clone(),
                path: body.path.trim().to_string(),
                title: body.title.trim().to_string(),
                category: body.category.clone(),
                tags: body.tags,
                content: body.content,
                source: "manual".to_string(),
                created_by: Some(user.id.clone()),
                original_name: None,
                mime_type: None,
                size_bytes: None,
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: None,
            },
            &chunks,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = embed_chunks(&state.repos, &state.embeddings, &company_id, &stored_chunks).await;
    if !body.supersedes.is_empty() {
        state
            .repos
            .knowledge
            .supersede_documents(&company_id, &doc.id, &body.supersedes)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.accounting.write_audit(
            Some(&company_id),
            Some(&user.id),
            "knowledge.supersede",
            Some(&doc.id),
            Some(json!({ "supersededIds": body.supersedes })),
        );
    }
    let res = knowledge_list_response(&state.repos, &company_id, None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(res)))
}

async fn upload_knowledge(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename = String::new();
    let mut mime_type = String::from("application/octet-stream");
    let mut category_opt: Option<String> = None;
    let mut title_opt: Option<String> = None;
    let mut product_opt: Option<String> = None;
    let mut brand_opt: Option<String> = None;
    let mut description_opt: Option<String> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut supersedes: Vec<String> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::from_headers(AppError::validation(e.to_string()), &headers))?
    {
        match field.name().unwrap_or("") {
            "file" => {
                filename = field.file_name().unwrap_or("upload.bin").to_string();
                mime_type = field
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .to_string();
                file_bytes = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| {
                            ApiError::from_headers(AppError::validation(e.to_string()), &headers)
                        })?
                        .to_vec(),
                );
            }
            "category" => {
                if let Ok(t) = field.text().await {
                    if !t.trim().is_empty() {
                        category_opt = Some(t.trim().to_string());
                    }
                }
            }
            "title" => {
                if let Ok(t) = field.text().await {
                    if !t.trim().is_empty() {
                        title_opt = Some(t.trim().to_string());
                    }
                }
            }
            "product" => {
                if let Ok(t) = field.text().await {
                    if !t.trim().is_empty() {
                        product_opt = Some(t.trim().to_string());
                    }
                }
            }
            "brand" => {
                if let Ok(t) = field.text().await {
                    if !t.trim().is_empty() {
                        brand_opt = Some(t.trim().to_string());
                    }
                }
            }
            "description" => {
                if let Ok(t) = field.text().await {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        description_opt = Some(trimmed.chars().take(2000).collect());
                    }
                }
            }
            "tags" => {
                if let Ok(t) = field.text().await {
                    if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&t) {
                        tags = parsed;
                    }
                }
            }
            "supersedes" => {
                if let Ok(t) = field.text().await {
                    if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&t) {
                        supersedes = parsed;
                    }
                }
            }
            _ => {}
        }
    }

    let bytes = file_bytes.ok_or_else(|| {
        ApiError::from_headers(
            AppError::validation("Multipart form is missing 'file'."),
            &headers,
        )
    })?;
    if bytes.is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("Uploaded file is empty."),
            &headers,
        ));
    }

    let checksum = sha256_hex(&bytes);
    if let Some(existing) = state
        .repos
        .knowledge
        .find_document_by_original_checksum(&company_id, &checksum)
        .map_err(|e| ApiError::from_headers(e, &headers))?
    {
        let doc_view = knowledge_doc_view(&state.repos, &existing, false)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        return Ok((
            StatusCode::OK,
            Json(json!({ "document": doc_view, "duplicate": true })),
        ));
    }

    let storage_key = format!("{}_{}", new_id(), slugify(&filename));
    let target = uploads_storage_path(&state, &company_id, &storage_key);
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| ApiError::from_headers(AppError::internal(e.to_string()), &headers))?;
    }
    tokio::fs::write(&target, &bytes)
        .await
        .map_err(|e| ApiError::from_headers(AppError::internal(e.to_string()), &headers))?;

    let is_image = mime_type.starts_with("image/");
    let category = category_opt
        .filter(|c| is_kb_category(c))
        .unwrap_or_else(|| "00-cong-ty".to_string());
    let title = title_opt.unwrap_or_else(|| {
        filename
            .rsplit_once('.')
            .map(|(stem, _)| stem.to_string())
            .unwrap_or_else(|| filename.clone())
    });

    let (content, warning) = if is_image {
        let mut desc = format!("# {title}\n\nProduct image uploaded: {filename}");
        if let Some(ref p) = product_opt {
            desc.push_str(&format!("\n- Product: {p}"));
        }
        if let Some(ref b) = brand_opt {
            desc.push_str(&format!("\n- Brand: {b}"));
        }
        (desc, None)
    } else {
        match extract_uploaded_file(&filename, &bytes) {
            Ok(ext) => (ext.text.unwrap_or_default(), None),
            Err(err) => (String::new(), Some(err.to_string())),
        }
    };

    let doc_path = format!("{category}/uploads/{storage_key}.md");
    let chunks = chunk_markdown(&content, None, Some(&category));
    let (doc, stored_chunks) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.clone(),
                path: doc_path,
                title,
                category: category.clone(),
                tags,
                content: content.clone(),
                source: "upload".to_string(),
                created_by: Some(user.id.clone()),
                original_name: Some(filename),
                mime_type: Some(mime_type),
                size_bytes: Some(bytes.len() as i64),
                storage_key: Some(storage_key),
                original_checksum: Some(checksum),
                image_product: product_opt,
                image_brand: brand_opt,
                image_description: description_opt,
                image_analysis_status: if is_image {
                    Some("pending".to_string())
                } else {
                    Some("none".to_string())
                },
            },
            &chunks,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let _ = embed_chunks(&state.repos, &state.embeddings, &company_id, &stored_chunks).await;
    let job = if !is_image && !content.trim().is_empty() {
        state
            .repos
            .knowledge
            .enqueue_classification_job(&company_id, &doc.id)
            .ok()
    } else {
        None
    };

    if !supersedes.is_empty() {
        state
            .repos
            .knowledge
            .supersede_documents(&company_id, &doc.id, &supersedes)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.accounting.write_audit(
            Some(&company_id),
            Some(&user.id),
            "knowledge.supersede",
            Some(&doc.id),
            Some(json!({ "supersededIds": supersedes })),
        );
    }

    let similar_documents: Vec<Value> = if !is_image {
        state
            .repos
            .knowledge
            .find_similar_active_documents(
                &company_id,
                &doc.id,
                doc.original_name.as_deref(),
                &doc.title,
            )
            .unwrap_or_default()
            .into_iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "title": s.title,
                    "path": s.path,
                    "originalName": s.original_name,
                    "category": s.category,
                    "contentUpdatedAt": s.content_updated_at,
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    let doc_view = knowledge_doc_view(&state.repos, &doc, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "document": doc_view,
            "job": job,
            "duplicate": false,
            "warning": warning,
            "similarDocuments": similar_documents,
        })),
    ))
}

async fn get_document(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let doc = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    let doc_view = knowledge_doc_view(&state.repos, &doc, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let sections: Vec<Value> = state
        .repos
        .knowledge
        .list_sections(&company_id, &doc.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|s| {
            let tags: Vec<String> = serde_json::from_str(&s.tags_json).unwrap_or_default();
            json!({
                "id": s.id,
                "title": s.title,
                "category": s.category,
                "tags": tags,
                "confidence": s.confidence,
                "startOffset": s.start_offset,
                "endOffset": s.end_offset,
                "assignmentSource": s.assignment_source,
            })
        })
        .collect();
    Ok(Json(json!({ "document": doc_view, "sections": sections })))
}

async fn download_original(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let doc = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    if let Some(ref key) = doc.storage_key {
        let path = uploads_storage_path(&state, &company_id, key);
        if let Ok(bytes) = tokio::fs::read(&path).await {
            let mime = doc
                .mime_type
                .clone()
                .unwrap_or_else(|| "application/octet-stream".to_string());
            let name = doc
                .original_name
                .clone()
                .unwrap_or_else(|| format!("{}.bin", doc.id));
            let disp = if crate::http::middleware::is_safe_inline_image_mime(&mime) {
                "inline".to_string()
            } else {
                format!(
                    "attachment; filename*=UTF-8''{}",
                    percent_encoding::utf8_percent_encode(
                        &name,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                )
            };
            return Ok((
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CONTENT_DISPOSITION, disp),
                    (
                        header::CONTENT_SECURITY_POLICY,
                        "default-src 'none'; sandbox".to_string(),
                    ),
                    (header::CACHE_CONTROL, "no-store, private".to_string()),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                ],
                bytes,
            )
                .into_response());
        }
    }
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "text/markdown; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename*=UTF-8''{}.md",
                    percent_encoding::utf8_percent_encode(
                        &doc.title,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                ),
            ),
        ],
        doc.content.unwrap_or_default().into_bytes(),
    )
        .into_response())
}

async fn update_document_metadata(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateDocMetaBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let existing = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    let next_cat = body
        .category
        .filter(|c| is_kb_category(c))
        .unwrap_or(existing.category);
    let existing_content = existing.content.unwrap_or_default();
    let chunks = chunk_markdown(&existing_content, None, Some(&next_cat));
    let (updated, _) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.clone(),
                path: existing.path,
                title: body.title.trim().to_string(),
                category: next_cat,
                tags: body.tags,
                content: existing_content,
                source: existing.source,
                created_by: existing.created_by,
                original_name: existing.original_name,
                mime_type: existing.mime_type,
                size_bytes: existing.size_bytes,
                storage_key: existing.storage_key,
                original_checksum: existing.original_checksum,
                image_product: existing.image_product,
                image_brand: existing.image_brand,
                image_description: existing.image_description,
                image_analysis_status: Some(existing.image_analysis_status),
            },
            &chunks,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = knowledge_doc_view(&state.repos, &updated, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "document": view })))
}

async fn update_image_metadata(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateImageMetaBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let updated = state
        .repos
        .knowledge
        .update_image_metadata(
            &company_id,
            &doc_id,
            body.product.map(Some),
            body.brand.map(Some),
            body.description.map(Some),
            body.tags,
            None,
            None,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = knowledge_doc_view(&state.repos, &updated, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "document": view })))
}

async fn run_image_analysis(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let doc = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Image document not found."), &headers)
        })?;
    let key = doc.storage_key.as_deref().ok_or_else(|| {
        ApiError::from_headers(
            AppError::validation("Document does not have a stored original image."),
            &headers,
        )
    })?;
    let bytes = tokio::fs::read(uploads_storage_path(&state, &company_id, key))
        .await
        .map_err(|e| ApiError::from_headers(AppError::internal(e.to_string()), &headers))?;

    let models = state
        .repos
        .llm
        .list_models_for_company(&company_id, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let vision_model = models
        .into_iter()
        .find(|m| m.enabled && m.supports_vision)
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::needs_configuration(
                    "No vision-capable LLM model is enabled for image analysis.",
                ),
                &headers,
            )
        })?;
    let provider = state
        .repos
        .llm
        .require_provider(&vision_model.provider_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let key_rec = state
        .repos
        .llm
        .select_provider_key(&provider, &[])
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::needs_configuration("Vision provider has no API key configured."),
                &headers,
            )
        })?;

    let mut msg = LlmMessage::text(
        "user",
        "Describe this product image concisely for marketing teams in 2-4 sentences (product appearance, colors, visible text/brand, and suggested marketing angle).",
    );
    msg.images.push(LlmImage {
        mime_type: doc
            .mime_type
            .clone()
            .unwrap_or_else(|| "image/png".to_string()),
        base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
        filename: doc.original_name.clone(),
    });
    let req = LlmChatRequest {
        model: vision_model.model_id,
        messages: vec![msg],
        tools: Vec::new(),
        max_tokens: Some(400),
        reasoning_effort: None,
        temperature: Some(0.2),
    };
    let resp = complete_chat(&state.llm_client, &provider, &key_rec.api_key, &req, None)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let updated = state
        .repos
        .knowledge
        .update_image_metadata(
            &company_id,
            &doc_id,
            None,
            None,
            Some(Some(resp.text.trim().to_string())),
            None,
            Some("ready".to_string()),
            Some(None),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = knowledge_doc_view(&state.repos, &updated, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(
        json!({ "document": view, "result": { "description": resp.text.trim() } }),
    ))
}

async fn delete_document(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    if let Some(key) = state
        .repos
        .knowledge
        .delete_document(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
    {
        let _ = tokio::fs::remove_file(uploads_storage_path(&state, &company_id, &key)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn reindex_knowledge(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ReindexBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let company = state
        .repos
        .auth
        .find_company_by_id(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company not found."), &headers)
        })?;
    let kb_dir = state.config.companies_root.join(&company.slug).join("kb");
    let report = index_company_directory(
        &state.repos,
        &state.embeddings,
        &company_id,
        &kb_dir,
        body.force,
    )
    .await
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "indexed": report.indexed,
        "skipped": report.skipped,
        "chunks": report.chunks,
        "errors": report.errors,
    })))
}

async fn list_index_jobs(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let jobs = state
        .repos
        .knowledge
        .list_index_jobs(&company_id, 50)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "jobs": jobs })))
}

async fn knowledge_stats(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let stats = state
        .repos
        .knowledge
        .stats(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "documents": stats.documents,
        "chunks": stats.chunks,
        "embedded": stats.embedded,
    })))
}

fn classification_settings_key(company_id: &str) -> String {
    format!("knowledge-classification-model:{company_id}")
}

fn resolve_effective_classifier_models(
    state: &AppState,
    company_id: &str,
    settings: &KnowledgeClassifierSettings,
) -> (Vec<Value>, Vec<String>) {
    let mut models = Vec::new();
    let mut issues = Vec::new();
    let mut candidate_fks = Vec::new();
    if settings.mode == "custom" {
        if let Some(ref fk) = settings.model_fk {
            candidate_fks.push(fk.clone());
        }
        candidate_fks.extend(settings.fallback_model_fks.clone());
    } else if let Ok(leader) = state
        .repos
        .team
        .resolve_agent(company_id, "marketing-leader")
    {
        if let Some(m) = leader.model {
            candidate_fks.push(m.id);
        }
    }

    for fk in candidate_fks {
        if let Ok(Some(m)) = state.repos.llm.find_model(&fk) {
            if let Ok(Some(p)) = state.repos.llm.find_provider(&m.provider_id) {
                if m.enabled && p.enabled {
                    models.push(json!({
                        "id": m.id,
                        "modelId": m.model_id,
                        "label": m.label,
                        "providerId": p.id,
                        "providerName": p.name,
                    }));
                }
            }
        }
    }
    if models.is_empty() {
        issues.push(
            "No enabled classification model is currently available. Assign a model to Marketing Leader or select a custom model."
                .to_string(),
        );
    }
    (models, issues)
}

async fn get_classification_settings(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let settings = state
        .repos
        .accounting
        .get_setting::<KnowledgeClassifierSettings>(&classification_settings_key(&company_id))
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .unwrap_or_default();
    let (models, issues) = resolve_effective_classifier_models(&state, &company_id, &settings);
    Ok(Json(json!({
        "settings": settings,
        "effectiveModels": models,
        "valid": !models.is_empty(),
        "issues": issues,
        "source": settings.mode,
    })))
}

async fn put_classification_settings(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<KnowledgeClassifierSettings>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .accounting
        .set_setting(&classification_settings_key(&company_id), &body)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let (models, issues) = resolve_effective_classifier_models(&state, &company_id, &body);
    Ok(Json(json!({
        "settings": body,
        "effectiveModels": models,
        "valid": !models.is_empty(),
        "issues": issues,
        "source": body.mode,
    })))
}

async fn test_classification_settings(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let settings = state
        .repos
        .accounting
        .get_setting::<KnowledgeClassifierSettings>(&classification_settings_key(&company_id))
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .unwrap_or_default();
    let (models, issues) = resolve_effective_classifier_models(&state, &company_id, &settings);
    let Some(first) = models.first() else {
        return Ok(Json(json!({
            "ok": false,
            "message": issues.join(" "),
        })));
    };
    let label = first
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("model");
    Ok(Json(json!({
        "ok": true,
        "message": format!("Classification model '{label}' is configured and ready."),
        "model": first,
    })))
}

async fn get_classification_job(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let _ = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    let job = state
        .repos
        .knowledge
        .find_classification_job(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "job": job })))
}

async fn retry_doc_classification(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let _ = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    let job = state
        .repos
        .knowledge
        .enqueue_classification_job(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "job": job })))
}

async fn retry_all_failed_classifications(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let (queued, processing, failed) = state
        .repos
        .knowledge
        .retry_failed_classification_jobs(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "queued": queued,
        "processing": processing,
        "failed": failed,
    })))
}

async fn update_section_category(
    State(state): State<AppState>,
    Path((company_id, doc_id, section_id)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateSectionBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    if !is_kb_category(&body.category) {
        return Err(ApiError::from_headers(
            AppError::validation("Invalid knowledge category."),
            &headers,
        ));
    }
    state
        .repos
        .knowledge
        .update_section_category(
            &company_id,
            &doc_id,
            &section_id,
            &body.category,
            Some(body.tags.as_slice()),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let doc = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;
    let doc_view = knowledge_doc_view(&state.repos, &doc, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let sections: Vec<Value> = state
        .repos
        .knowledge
        .list_sections(&company_id, &doc.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|s| {
            let tags: Vec<String> = serde_json::from_str(&s.tags_json).unwrap_or_default();
            json!({
                "id": s.id,
                "title": s.title,
                "category": s.category,
                "tags": tags,
                "confidence": s.confidence,
                "startOffset": s.start_offset,
                "endOffset": s.end_offset,
                "assignmentSource": s.assignment_source,
            })
        })
        .collect();
    Ok(Json(json!({ "document": doc_view, "sections": sections })))
}

async fn get_knowledge_profile(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let profile = build_knowledge_profile(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(profile))
}

async fn generate_profile_digest(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let locale = resolve_locale(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    );
    let digest = generate_knowledge_digest(&state, &company_id, &user.id, locale)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "digest": digest })))
}

async fn search_knowledge(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SearchKnowledgeBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let query = body.query.trim();
    if query.is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("Search query must not be empty."),
            &headers,
        ));
    }

    let requested_cats: Option<Vec<String>> = match body.categories {
        Some(list) if !list.is_empty() => {
            for c in &list {
                if !is_kb_category(c) {
                    return Err(ApiError::from_headers(
                        AppError::validation(format!("Invalid knowledge category '{c}'.")),
                        &headers,
                    ));
                }
            }
            Some(list)
        }
        _ => None,
    };

    let requested_role = body
        .agent_role
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty() && *r != "all");

    let allowed_categories: Vec<String> = if let Some(role_name) = requested_role {
        let resolved = state
            .repos
            .team
            .resolve_agent(&company_id, role_name)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        match requested_cats {
            Some(filter) => resolved
                .knowledge_read
                .into_iter()
                .filter(|c| filter.contains(c))
                .collect(),
            None => resolved.knowledge_read,
        }
    } else {
        requested_cats.unwrap_or_else(|| {
            KB_CATEGORY_CODES
                .iter()
                .map(|c| (*c).to_string())
                .collect()
        })
    };

    let top_k = body.top_k.unwrap_or(8).clamp(1, 20);
    let hits = hybrid_retrieve(
        &state.repos,
        &state.embeddings,
        &company_id,
        &allowed_categories,
        query,
        top_k,
    )
    .await
    .map_err(|e| ApiError::from_headers(e, &headers))?;

    let docs = state
        .repos
        .knowledge
        .list_documents(&company_id, None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let docs_by_id: HashMap<String, _> = docs.into_iter().map(|d| (d.id.clone(), d)).collect();

    let hit_views: Vec<Value> = hits
        .into_iter()
        .map(|h| {
            let meta = docs_by_id.get(&h.document_id);
            json!({
                "chunkId": h.chunk_id,
                "documentId": h.document_id,
                "path": h.path,
                "title": h.title,
                "category": h.category,
                "sectionId": h.section_id,
                "headingPath": h.heading_path,
                "headingUrl": h.heading_url,
                "text": h.text,
                "score": h.score,
                "lexicalRank": h.lexical_rank,
                "vectorRank": h.vector_rank,
                "source": meta.map(|d| d.source.as_str()).unwrap_or("unknown"),
                "originalName": meta.and_then(|d| d.original_name.as_deref()),
                "updatedAt": h.updated_at,
                "isNewest": h.is_newest,
            })
        })
        .collect();

    Ok(Json(json!({
        "query": query,
        "agentRole": requested_role,
        "allowedCategories": allowed_categories,
        "embeddingModel": state.embeddings.model_name(),
        "hits": hit_views,
    })))
}

async fn update_document_content(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateDocContentBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let existing = state
        .repos
        .knowledge
        .find_document_by_id(&company_id, &doc_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Document not found."), &headers)
        })?;

    if existing
        .mime_type
        .as_deref()
        .map(|m| m.starts_with("image/"))
        .unwrap_or(false)
    {
        return Err(ApiError::from_headers(
            AppError::validation(
                "Product image metadata should be updated via the image-metadata endpoint.",
            ),
            &headers,
        ));
    }

    let next_cat = match body.category {
        Some(ref cat) => {
            if !is_kb_category(cat) {
                return Err(ApiError::from_headers(
                    AppError::validation(format!("Invalid knowledge category '{cat}'.")),
                    &headers,
                ));
            }
            cat.clone()
        }
        None => existing.category.clone(),
    };

    let is_upload = existing.original_name.is_some()
        || existing.source == "upload"
        || existing.source == "upload-auto";
    let chunks = chunk_markdown(&body.content, None, Some(&next_cat));

    let (updated, stored_chunks) = state
        .repos
        .knowledge
        .update_document_content(
            UpdateDocumentContentInput {
                company_id: company_id.clone(),
                doc_id: doc_id.clone(),
                title: body.title,
                category: Some(next_cat),
                tags: body.tags,
                content: body.content,
                clear_sections: is_upload,
                mark_classification_ready: is_upload && !body.reclassify,
            },
            &chunks,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let _ = embed_chunks(&state.repos, &state.embeddings, &company_id, &stored_chunks).await;

    if is_upload && body.reclassify && !updated.content.as_deref().unwrap_or("").trim().is_empty() {
        let _ = state
            .repos
            .knowledge
            .enqueue_classification_job(&company_id, &updated.id);
    }

    if !body.supersedes.is_empty() {
        state
            .repos
            .knowledge
            .supersede_documents(&company_id, &updated.id, &body.supersedes)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.accounting.write_audit(
            Some(&company_id),
            Some(&user.id),
            "knowledge.supersede",
            Some(&updated.id),
            Some(json!({ "supersededIds": body.supersedes })),
        );
    }

    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "knowledge.content.update",
        Some(&updated.id),
        Some(json!({
            "path": updated.path,
            "source": updated.source,
            "version": updated.version,
            "reclassify": body.reclassify,
        })),
    );

    let doc_view = knowledge_doc_view(&state.repos, &updated, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let sections: Vec<Value> = state
        .repos
        .knowledge
        .list_sections(&company_id, &updated.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|s| {
            let tags: Vec<String> = serde_json::from_str(&s.tags_json).unwrap_or_default();
            json!({
                "id": s.id,
                "title": s.title,
                "category": s.category,
                "tags": tags,
                "confidence": s.confidence,
                "startOffset": s.start_offset,
                "endOffset": s.end_offset,
                "assignmentSource": s.assignment_source,
            })
        })
        .collect();
    Ok(Json(json!({ "document": doc_view, "sections": sections })))
}

async fn set_document_supersession(
    State(state): State<AppState>,
    Path((company_id, doc_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SetSupersessionBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let updated = match body
        .superseded_by
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(replacement_id) => {
            let mut list = state
                .repos
                .knowledge
                .supersede_documents(&company_id, replacement_id, std::slice::from_ref(&doc_id))
                .map_err(|e| ApiError::from_headers(e, &headers))?;
            let _ = state.repos.accounting.write_audit(
                Some(&company_id),
                Some(&user.id),
                "knowledge.supersede",
                Some(&doc_id),
                Some(json!({ "supersededBy": replacement_id })),
            );
            list.pop().ok_or_else(|| {
                ApiError::from_headers(AppError::not_found("Document not found."), &headers)
            })?
        }
        None => {
            let restored = state
                .repos
                .knowledge
                .restore_document(&company_id, &doc_id)
                .map_err(|e| ApiError::from_headers(e, &headers))?;
            let _ = state.repos.accounting.write_audit(
                Some(&company_id),
                Some(&user.id),
                "knowledge.restore",
                Some(&doc_id),
                None,
            );
            restored
        }
    };

    let doc_view = knowledge_doc_view(&state.repos, &updated, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "document": doc_view })))
}
