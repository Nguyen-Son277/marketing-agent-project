//! Canonical application error type and HTTP status code mapping.
//!
//! Every backend crate returns `AppResult<T>`. The HTTP layer translates
//! `AppError` into a stable JSON envelope without leaking internal details
//! in production.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::i18n::{resolve_locale, translate_key};

/// Stable machine-readable error codes shared with the frontend API client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppErrorCode {
    /// Input validation or schema failure (HTTP 400).
    Validation,
    /// Missing or invalid authentication credentials/session (HTTP 401).
    Unauthorized,
    /// Authenticated caller lacks permission or account approval (HTTP 403).
    Forbidden,
    /// Resource missing or hidden due to tenant anti-enumeration (HTTP 404).
    NotFound,
    /// HTTP method not allowed on a known route (HTTP 405).
    MethodNotAllowed,
    /// State conflict such as duplicate email or optimistic lock mismatch (HTTP 409).
    Conflict,
    /// Required system or company configuration is missing/invalid (HTTP 424).
    NeedsConfiguration,
    /// Upstream or local rate limit exceeded (HTTP 429).
    RateLimited,
    /// Company daily or per-task cost budget exceeded (HTTP 429).
    BudgetExceeded,
    /// Unexpected internal server or database failure (HTTP 500).
    Internal,
    /// Upstream LLM or OAuth provider error (HTTP 502).
    ProviderError,
    /// External tool or integration failure (HTTP 502).
    ToolError,
}

impl AppErrorCode {
    /// Returns the wire-format snake_case string used in JSON error payloads.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::Conflict => "conflict",
            Self::NeedsConfiguration => "needs_configuration",
            Self::RateLimited => "rate_limited",
            Self::BudgetExceeded => "budget_exceeded",
            Self::Internal => "internal",
            Self::ProviderError => "provider_error",
            Self::ToolError => "tool_error",
        }
    }

    /// Maps each application error code to its canonical HTTP status code.
    pub fn http_status(self) -> u16 {
        match self {
            Self::Validation => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::Conflict => 409,
            Self::NeedsConfiguration => 424,
            Self::RateLimited | Self::BudgetExceeded => 429,
            Self::Internal => 500,
            Self::ProviderError | Self::ToolError => 502,
        }
    }
}

/// Structured application error propagated across crates and converted into JSON at the HTTP edge.
#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct AppError {
    /// Canonical error category determining HTTP status.
    pub code: AppErrorCode,
    /// Fallback human-readable message used when no translation key matches.
    pub message: String,
    /// Optional i18n catalog key resolved against the request's `Accept-Language` header.
    pub message_key: Option<String>,
    /// Optional named interpolation parameters for `message_key`.
    pub message_params: Option<BTreeMap<String, Value>>,
    /// Optional diagnostic details (only exposed in non-production for 4xx responses).
    pub details: Option<Value>,
}

/// Standard `Result` alias across all backend crates.
pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// Constructs a new `AppError` with the specified code and default message.
    pub fn new(code: AppErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            message_key: None,
            message_params: None,
            details: None,
        }
    }

    /// Attaches a localization catalog key to this error.
    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.message_key = Some(key.into());
        self
    }

    /// Attaches named interpolation parameters for the localization key.
    pub fn with_params(mut self, params: BTreeMap<String, Value>) -> Self {
        self.message_params = Some(params);
        self
    }

    /// Attaches a single named interpolation parameter for the localization key.
    pub fn with_param(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.message_params
            .get_or_insert_with(BTreeMap::new)
            .insert(name.into(), value.into());
        self
    }

    /// Attaches optional structured diagnostic details.
    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    /// Returns the HTTP status code for this error.
    pub fn status_code(&self) -> u16 {
        self.code.http_status()
    }

    /// Builds a 400 validation error.
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::Validation, message)
    }

    /// Builds a 401 unauthorized error.
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::Unauthorized, message)
    }

    /// Builds a 403 forbidden error.
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::Forbidden, message)
    }

    /// Builds a 404 not found error.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::NotFound, message)
    }

    /// Builds a 409 conflict error.
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::Conflict, message)
    }

    /// Builds a 424 needs-configuration error.
    pub fn needs_configuration(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::NeedsConfiguration, message)
    }

    /// Builds a 429 budget-exceeded error.
    pub fn budget_exceeded(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::BudgetExceeded, message)
    }

    /// Builds a 500 internal error.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::Internal, message)
    }

    /// Builds a 502 upstream provider error.
    pub fn provider_error(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::ProviderError, message)
    }

    /// Builds a 502 external tool error.
    pub fn tool_error(message: impl Into<String>) -> Self {
        Self::new(AppErrorCode::ToolError, message)
    }

    /// Serializes this error into the canonical JSON API envelope, resolving
    /// `message_key` against `accept_language` when available.
    pub fn to_envelope_json(&self, is_production: bool, accept_language: Option<&str>) -> Value {
        let mut resolved_message = self.message.clone();
        if let Some(ref key) = self.message_key {
            let locale = resolve_locale(accept_language);
            if let Some(translated) = translate_key(locale, key, self.message_params.as_ref()) {
                resolved_message = translated;
            }
        }

        let mut error_obj = serde_json::Map::new();
        error_obj.insert(
            "code".to_string(),
            Value::String(self.code.as_str().to_string()),
        );
        error_obj.insert("message".to_string(), Value::String(resolved_message));

        if let Some(ref key) = self.message_key {
            error_obj.insert("messageKey".to_string(), Value::String(key.clone()));
        }
        if let Some(ref params) = self.message_params {
            if let Ok(val) = serde_json::to_value(params) {
                error_obj.insert("messageParams".to_string(), val);
            }
        }
        if !is_production && self.status_code() < 500 {
            if let Some(ref details) = self.details {
                error_obj.insert("details".to_string(), details.clone());
            }
        }

        let mut root = serde_json::Map::new();
        root.insert("error".to_string(), Value::Object(error_obj));
        Value::Object(root)
    }
}
