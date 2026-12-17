//! Server-side locale resolution and error message catalog (`vi` and `en`).
//!
//! Mirrors `packages/i18n/src/catalogs/{vi,en}/errors.ts` so HTTP error responses
//! translate identically when `Accept-Language` is supplied by the browser.

use std::collections::BTreeMap;

use serde_json::Value;

/// Supported backend localization languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    /// Vietnamese (default locale of the application).
    #[default]
    Vi,
    /// English.
    En,
}

impl Locale {
    /// Parses a locale code string (`"en"` or `"vi"`).
    pub fn from_code(code: &str) -> Self {
        let lower = code.trim().to_ascii_lowercase();
        if lower == "en" || lower.starts_with("en-") || lower.starts_with("en_") {
            Self::En
        } else {
            Self::Vi
        }
    }

    /// Returns the short ISO language code (`"vi"` or `"en"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
        }
    }
}

/// Resolves the preferred locale from an HTTP `Accept-Language` header,
/// defaulting to Vietnamese when absent or unrecognized.
pub fn resolve_locale(accept_language: Option<&str>) -> Locale {
    let Some(header) = accept_language else {
        return Locale::Vi;
    };
    for part in header.split(',') {
        let lang = part
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if lang.starts_with("en") {
            return Locale::En;
        }
        if lang.starts_with("vi") {
            return Locale::Vi;
        }
    }
    Locale::Vi
}

/// Translates a known backend catalog key and interpolates `{{param}}` placeholders.
///
/// Returns `None` when the key does not exist in the server error catalog so the
/// caller preserves the fallback message.
pub fn translate_key(
    locale: Locale,
    key: &str,
    params: Option<&BTreeMap<String, Value>>,
) -> Option<String> {
    let template = match locale {
        Locale::Vi => lookup_vi(key),
        Locale::En => lookup_en(key),
    }?;
    let mut rendered = template.to_string();
    if let Some(map) = params {
        for (name, val) in map {
            let replacement = match val {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            rendered = rendered.replace(&format!("{{{{{name}}}}}"), &replacement);
        }
    }
    Some(rendered)
}

fn lookup_vi(key: &str) -> Option<&'static str> {
    Some(match key {
        "errors.auth.accountPending" => "Tài khoản đang chờ admin duyệt.",
        "errors.auth.adminOnlyApproval" => "Tài khoản admin chỉ sử dụng chức năng duyệt tài khoản.",
        "errors.generic.internal" => "Lỗi hệ thống. Vui lòng thử lại.",
        "errors.generic.validation" => "Dữ liệu gửi lên không hợp lệ.",
        "errors.generic.notFound" => "Không tìm thấy tài nguyên yêu cầu.",
        "errors.generic.forbidden" => "Bạn không có quyền thực hiện thao tác này.",
        "errors.generic.unauthorized" => "Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.",
        "errors.generic.conflict" => "Thao tác xung đột với trạng thái hiện tại.",
        "errors.generic.rateLimited" => "Quá nhiều yêu cầu. Vui lòng thử lại sau.",
        "errors.generic.badJson" => "Nội dung gửi lên không phải JSON hợp lệ.",
        "errors.generic.bodyTooLarge" => "Nội dung gửi lên quá lớn.",
        "errors.generic.endpointNotFound" => "Điểm cuối không tồn tại.",
        "errors.generic.cannotConnectServer" => "Không kết nối được máy chủ.",
        "errors.generic.methodNotAllowed" => "Phương thức không được hỗ trợ.",
        "errors.generic.methodNotAllowedWith" => {
            "Phương thức không được hỗ trợ. Chỉ chấp nhận: {{allowed}}."
        }
        "errors.generic.invalidLanguage" => {
            "Ngôn ngữ không được hỗ trợ. Chỉ hỗ trợ: {{supported}}."
        }
        "errors.auth.invalidCredentials" => "Email hoặc mật khẩu không đúng.",
        "errors.auth.sessionExpired" => "Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.",
        "errors.auth.emailTaken" => "Email này đã được đăng ký.",
        "errors.auth.weakPassword" => "Mật khẩu cần ít nhất 10 ký tự.",
        "errors.auth.emailInvalid" => "Email không hợp lệ.",
        "errors.access.notMember" => "Bạn không thuộc công ty này.",
        "errors.access.roleRequired" => "Vai trò của bạn không được phép thực hiện thao tác này.",
        "errors.budget.dailyExceeded" => {
            "Đã vượt trần chi phí ngày: đã dùng {{used}} / trần {{limit}} USD."
        }
        "errors.budget.monthlyExceeded" => {
            "Đã vượt trần chi phí tháng: đã dùng {{used}} / trần {{limit}} USD."
        }
        "errors.provider.modelMissing" => "Model chưa được cấu hình trong hệ thống.",
        "errors.provider.modelDisabled" => "Model {{label}} đang bị tắt.",
        "errors.provider.noModelForAgent" => {
            "Công ty chưa có model LLM nào khả dụng cho agent {{role}}."
        }
        "errors.provider.apiKeyMissing" => {
            "Provider {{name}} chưa có API key. Vào Cài đặt để thêm."
        }
        "errors.provider.baseUrlInvalid" => "Base URL của provider {{name}} không hợp lệ.",
        "errors.provider.noToolSupport" => "Model {{label}} không hỗ trợ gọi công cụ.",
        "errors.tool.notConfigured" => "Công cụ {{tool}} chưa được cấu hình cho công ty này.",
        "errors.tool.notGranted" => "Agent {{role}} không được cấp công cụ {{tool}}.",
        "errors.tool.hostBlocked" => "Địa chỉ {{host}} bị chặn vì nằm trong dải nội bộ.",
        "errors.kb.readDenied" => {
            "Bạn không có quyền đọc danh mục \"{{category}}\" của kho kiến thức."
        }
        "errors.kb.writeDenied" => {
            "Bạn không có quyền ghi vào danh mục \"{{category}}\". Danh mục được ghi: {{allowed}}."
        }
        _ => return None,
    })
}

fn lookup_en(key: &str) -> Option<&'static str> {
    Some(match key {
        "errors.auth.accountPending" => "Your account is awaiting admin approval.",
        "errors.auth.adminOnlyApproval" => "Admin accounts can only use account approval features.",
        "errors.generic.internal" => "System error. Please try again.",
        "errors.generic.validation" => "The submitted data is not valid.",
        "errors.generic.notFound" => "The requested resource was not found.",
        "errors.generic.forbidden" => "You do not have permission to do this.",
        "errors.generic.unauthorized" => "Your session has expired. Please sign in again.",
        "errors.generic.conflict" => "The action conflicts with the current state.",
        "errors.generic.rateLimited" => "Too many requests. Please try again later.",
        "errors.generic.badJson" => "The request body is not valid JSON.",
        "errors.generic.bodyTooLarge" => "The request body is too large.",
        "errors.generic.endpointNotFound" => "This endpoint does not exist.",
        "errors.generic.cannotConnectServer" => "Could not reach the server.",
        "errors.generic.methodNotAllowed" => "Method not allowed.",
        "errors.generic.methodNotAllowedWith" => "Method not allowed. Accepted: {{allowed}}.",
        "errors.generic.invalidLanguage" => "Unsupported language. Supported: {{supported}}.",
        "errors.auth.invalidCredentials" => "Incorrect email or password.",
        "errors.auth.sessionExpired" => "Your session has expired. Please sign in again.",
        "errors.auth.emailTaken" => "That email is already registered.",
        "errors.auth.weakPassword" => "Password must be at least 10 characters.",
        "errors.auth.emailInvalid" => "That email address is not valid.",
        "errors.access.notMember" => "You are not a member of this company.",
        "errors.access.roleRequired" => "Your role is not allowed to perform this action.",
        "errors.budget.dailyExceeded" => {
            "Daily cost limit exceeded: used {{used}} of {{limit}} USD."
        }
        "errors.budget.monthlyExceeded" => {
            "Monthly cost limit exceeded: used {{used}} of {{limit}} USD."
        }
        "errors.provider.modelMissing" => "No model is configured in the system.",
        "errors.provider.modelDisabled" => "Model {{label}} is disabled.",
        "errors.provider.noModelForAgent" => {
            "This company has no usable LLM model for agent {{role}}."
        }
        "errors.provider.apiKeyMissing" => "Provider {{name}} has no API key. Add one in Settings.",
        "errors.provider.baseUrlInvalid" => "The base URL for provider {{name}} is not valid.",
        "errors.provider.noToolSupport" => "Model {{label}} does not support tool calling.",
        "errors.tool.notConfigured" => "Tool {{tool}} is not configured for this company.",
        "errors.tool.notGranted" => "Agent {{role}} has not been granted tool {{tool}}.",
        "errors.tool.hostBlocked" => {
            "Address {{host}} is blocked because it is in a private range."
        }
        "errors.kb.readDenied" => {
            "You do not have permission to read the \"{{category}}\" knowledge category."
        }
        "errors.kb.writeDenied" => {
            "You do not have permission to write to \"{{category}}\". Writable: {{allowed}}."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_accept_language_and_interpolates_params() {
        assert_eq!(resolve_locale(Some("en-US,en;q=0.9")), Locale::En);
        assert_eq!(resolve_locale(Some("vi-VN,vi;q=0.9")), Locale::Vi);
        assert_eq!(resolve_locale(None), Locale::Vi);

        let mut params = BTreeMap::new();
        params.insert("used".to_string(), Value::String("12.50".to_string()));
        params.insert("limit".to_string(), Value::String("10.00".to_string()));
        assert_eq!(
            translate_key(Locale::En, "errors.budget.dailyExceeded", Some(&params)),
            Some("Daily cost limit exceeded: used 12.50 of 10.00 USD.".to_string())
        );
    }
}
