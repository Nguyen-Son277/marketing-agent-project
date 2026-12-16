# Google Search Console đa dự án & Tối ưu Nội dung SEO

Tài liệu này hướng dẫn cách kết nối **Google Search Console (GSC)** cho từng dự án/website trong **Đội Agent Marketing**, theo dõi hiệu quả từ khoá/pages/posts đối chiếu 2 kỳ, và biến dữ liệu thành hành động **cập nhật bài cũ** hoặc **viết nội dung mới**.

---

## 1. Hai cách kết nối Google Search Console

Mở màn hình **📈 Search Console** (`#/search-console`) → tab **🔌 Kết nối & Dự án**. Chỉ `owner` hoặc `admin` của công ty mới được thay đổi kết nối.

### Cách 1: Google Cloud Service Account JSON (Khuyên dùng cho self-host / localhost)

1. Vào [Google Cloud Console](https://console.cloud.google.com/) → chọn hoặc tạo project → bật **Google Search Console API**.
2. Vào **IAM & Admin → Service Accounts** → tạo Service Account → tab **Keys** → **Add Key → Create new key (JSON)**.
3. Mở **Google Search Console** của từng website cần theo dõi → **Cài đặt (Settings) → Người dùng và quyền (Users and permissions)** → thêm địa chỉ `client_email` của Service Account với quyền **Restricted** (chỉ đọc) hoặc **Full**.
4. Quay lại `#/search-console?tab=setup`, chọn file `.json` (hoặc dán nội dung JSON) rồi bấm **Xác thực & Lưu Service Account**.
   - Hệ thống ký JWT `RS256` bằng khoá PKCS#8 ngay trên backend Rust, đổi token tại `https://oauth2.googleapis.com/token` (cố định endpoint Google, chống SSRF), xác thực thành công rồi mới mã hoá AES-256-GCM lưu vào SQLite.

### Cách 2: Google OAuth 2.0

1. Khai báo `PUBLIC_BASE_URL` (hoặc `OAUTH_CALLBACK_BASE_URL`) và thêm Google OAuth Client ID + Client Secret ở **Cài đặt → Kết nối ngoài**.
2. Bấm **Kết nối qua Google OAuth** từ `#/search-console?tab=setup` (Vite dev đã proxy `/oauth` về Rust server).
3. Sau khi cấp quyền, hệ thống tự động nạp toàn bộ property GSC bạn quản lý và tự động làm mới `access_token` bằng `refresh_token` khi hết hạn.

---

## 2. Quản lý đa dự án / website

- Trong cùng một công ty, bạn có thể thêm nhiều property GSC (`sc-domain:example.com`, `https://example.com/`, `https://blog.example.com/`).
- Mỗi property trong bảng `gsc_properties` (migration `0036_gsc_properties_and_snapshots`) có thể liên kết trực tiếp với:
  - Một **WordPress site** (`wordpress_sites`) để bấm 1-click **Tạo nháp WordPress** mở đúng site đích.
  - Một **Website trong Kế hoạch SEO** (`content_sources`) để hệ thống tự đánh dấu trang nào đã có trong bảng biên tập và trang nào chưa theo dõi.

---

## 3. Phân tích 2 kỳ & 5 nhóm Cơ hội nội dung

Khi bấm **↻ Đồng bộ GSC** (kỳ `7`, `28` hoặc `90` ngày):

- Cửa sổ đo tự động lùi **3 ngày** (loại bỏ dữ liệu GSC mới nhất chưa ổn định) và chia 2 kỳ dài bằng nhau để tính Δ Clicks, Δ Impressions, Δ CTR (điểm phần trăm) và Δ Vị trí.
- Hệ thống truy vấn đồng thời `date`, `query`, `page`, `["query", "page"]` (bảo đảm ánh xạ đúng từ khoá thuộc trang nào) và `device`, rồi tính toán tự động **5 nhóm cơ hội** không tốn chi phí LLM:

| Nhóm cơ hội | Điều kiện phát hiện | Hành động đề xuất |
|---|---|---|
| **Cận Top 4–15 (`striking_distance`)** | Từ khoá ở vị trí `4..15` có lượt hiển thị đáng kể | Cập nhật độ sâu nội dung, heading & internal link để bứt lên Top 3 |
| **CTR thấp (`low_ctr`)** | Trang nằm Top 10 nhưng CTR thấp hơn chuẩn theo vị trí (`< 8%` Top 1–3, `< 3.5%` Top 4–6, `< 1.8%` Top 7–10) | Viết lại Title tag, Meta Description và chỉnh đoạn mở đầu khớp Search Intent |
| **Nội dung suy giảm (`content_decay`)** | Click giảm `≥ 20%` (từ nền ≥ 5 click) hoặc tụt `≥ 2.0` bậc so với kỳ trước | Làm mới số liệu cũ, kiểm tra thay đổi SERP và bổ sung bằng chứng |
| **Viết nội dung mới (`content_gap`)** | Từ khoá có lượt hiển thị tốt nhưng đang xếp sau Top 12 hoặc trỏ về trang chủ/danh mục chung | Lập dàn ý và viết bài viết chuyên biệt nhắm đúng cụm từ khoá |
| **Ăn thịt từ khoá (`cannibalization`)** | Cùng một từ khoá phân tán trên `≥ 2` URL khác nhau (URL thứ 2 chiếm `≥ 15%` hiển thị) | Gộp bài, chỉnh canonical hoặc tách bạch rõ ý định tìm kiếm giữa các trang |

Từ mỗi cơ hội, từ khoá hoặc trang, người dùng có thể bấm:
- **Giao Leader cập nhật / viết mới** → mở `#/trao-doi` với brief định lượng có sẵn số liệu GSC.
- **Giao nhanh SEO Agent / Writer** → tạo việc trực tiếp trong **Văn phòng AI**.
- **Tạo nháp WordPress** → mở `#/wordpress` dựng bản nháp chờ duyệt (không tự đăng live).
- **Kiểm tra Index** → gọi trực tiếp **Google URL Inspection API** kiểm tra `verdict`, `coverageState`, `googleCanonical`, `lastCrawlTime`.
- **Lưu báo cáo vào Kho tri thức** → xuất báo cáo Markdown vào danh mục `40-du-lieu` (tự chunk & embed để mọi agent đọc lại).

---

## 4. Công cụ Agent nội bộ & Inbound MCP

- **Agent nội bộ (`crates/ma-tools/src/gsc.rs`):**
  - `gsc_query` — cấp cho `marketing-leader`, `seo-technical`, `analytics`.
  - `gsc_inspect_url` — cấp cho `seo-technical`.
  - `gsc_opportunities` — cấp cho `marketing-leader`, `seo-technical`, `analytics`, `content-writer`.
- **External Agents qua Inbound MCP (`/mcp/{companyId}`, scope `tasks:read`):**
  - `gsc_list_properties`, `gsc_query`, `gsc_opportunities` — đã bổ sung vào gói Skill chuẩn tại [SKILL.md](../skills/marketing-agent-mcp/SKILL.md).
