//! Localized HTTP error envelope (`{ "error": { ... } }`) matching `packages/shared/src/api.ts`.

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

use ma_core::{resolve_locale, translate_key, AppError, Locale};

/// Convenient result alias for Axum handlers returning [`ApiError`].
pub type ApiResult<T> = Result<T, ApiError>;

/// HTTP error wrapper around [`AppError`] carrying optional request locale for translation.
///
/// The inner [`AppError`] is heap-boxed so `Result<T, ApiError>` stays compact on the stack.
#[derive(Debug)]
pub struct ApiError {
    pub inner: Box<AppError>,
    pub locale: Locale,
}

impl ApiError {
    /// Attaches an explicit request [`Locale`] parsed from `Accept-Language`.
    pub fn with_locale(inner: AppError, locale: Locale) -> Self {
        Self {
            inner: Box::new(inner),
            locale,
        }
    }

    /// Translates `inner` using `Accept-Language` from `headers`.
    pub fn from_headers(inner: AppError, headers: &HeaderMap) -> Self {
        let accept = headers
            .get(axum::http::header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok());
        Self {
            inner: Box::new(inner),
            locale: resolve_locale(accept),
        }
    }

    /// Serializes this error into the canonical `{ "error": { ... } }` JSON payload.
    pub fn into_response_with_locale(self, locale: Locale) -> Response {
        let inner = *self.inner;
        let status = StatusCode::from_u16(inner.code.http_status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let message = inner
            .message_key
            .as_deref()
            .and_then(|k| translate_key(locale, k, inner.message_params.as_ref()))
            .unwrap_or_else(|| inner.message.clone());

        let mut err_obj = Map::new();
        err_obj.insert("code".to_string(), json!(inner.code.as_str()));
        err_obj.insert("message".to_string(), json!(message));
        if let Some(key) = inner.message_key {
            err_obj.insert("messageKey".to_string(), json!(key));
        }
        if let Some(params) = inner.message_params {
            err_obj.insert(
                "messageParams".to_string(),
                Value::Object(params.into_iter().collect()),
            );
        }
        if let Some(details) = inner.details {
            err_obj.insert("details".to_string(), details);
        }

        (status, Json(json!({ "error": err_obj }))).into_response()
    }
}

impl From<AppError> for ApiError {
    fn from(inner: AppError) -> Self {
        Self {
            inner: Box::new(inner),
            locale: Locale::Vi,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let locale = self.locale;
        self.into_response_with_locale(locale)
    }
}
