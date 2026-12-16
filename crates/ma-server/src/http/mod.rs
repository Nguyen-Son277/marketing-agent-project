//! HTTP transport primitives: localized error responses, session cookies, and auth middleware.

pub mod error;
pub mod middleware;

pub use error::{ApiError, ApiResult};
pub use middleware::{
    account_access_middleware, assert_same_origin, assert_same_origin_for_config,
    build_clear_session_cookie, build_session_cookie, extract_client_ip, extract_session_token,
    require_artifact_access, require_auth_user, require_conversation_access, require_manage,
    require_member, require_membership, require_system_admin, require_task_access, AuthUser,
    SESSION_COOKIE,
};
