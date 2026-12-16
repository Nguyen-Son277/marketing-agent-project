# MCP Server & MCP Skill cho External Agents

Tài liệu này mô tả cách **Đội Agent Marketing** mở cổng **Inbound MCP Server (Streamable HTTP)** và cung cấp gói **MCP Skill (`SKILL.md` + `references/tools-reference.md`)** để các AI agent bên ngoài như **Claude Code, Google Antigravity, OpenAI Codex, Claude Desktop, Hermes, Cursor…** có thể trực tiếp:

1. Đọc, tìm kiếm, tạo mới, cập nhật và xoá tài liệu trong **Kho tri thức (`00-cong-ty` .. `90-ket-qua`)**.
2. Tạo cuộc trao đổi, gửi yêu cầu theo chuẩn **BriefGate 6 trường** cho **Trưởng nhóm Marketing**, lập kế hoạch DAG, chạy kế hoạch ở chế độ nền và xuất báo cáo 7 mục.
3. Tra cứu 11 chuyên viên trong công ty và giao việc trực tiếp qua **Văn phòng AI** (`office_dispatch_task`).
4. Theo dõi tiến độ (`dashboard_summary`, `workflow_status`, `task_list`, `task_get`), duyệt kết quả (`task_review`) và **trả lời gỡ chặn** (`task_respond`) khi agent cần người dùng bổ sung thông tin.

---

## 1. Kiến trúc & Bảo mật

| Thành phần | Vị trí / Đường dẫn | Ghi chú |
|---|---|---|
| Endpoint MCP | `POST /mcp/{companyId}` (cùng alias `/mcp/{companyId}/sse`) | Hỗ trợ chuẩn MCP Streamable HTTP `2025-03-26` và `2024-11-05`. `POST` xử lý JSON-RPC 2.0 (notification trả `202 Accepted`), `GET` với `Accept: text/event-stream` giữ kênh SSE keep-alive (không thì `405`), `DELETE` trả `204`. |
| Quản lý Token | `GET/POST /api/companies/{companyId}/mcp-tokens`, `POST .../revoke`, `DELETE .../{tokenId}` | Chỉ `owner` / `admin` của công ty mới được tạo, thu hồi hoặc xoá token. Plaintext (`ma_mcp_...`) chỉ trả về **duy nhất 1 lần** khi tạo; DB (`mcp_access_tokens`, migration `0035_mcp_access_tokens`) chỉ lưu mã băm `SHA-256`. |
| Cài đặt & Skill | `GET /api/companies/{companyId}/mcp/setup`, `/skill.md`, `/skill.zip` | Thành viên công ty (`owner`/`admin`/`member`/`viewer`) đều xem được cấu hình và tải gói Skill đã điền sẵn tên công ty, URL endpoint và danh sách vai trò đang bật. |
| Giao diện quản trị | `#/cai-dat?tab=mcp` | Tab **MCP & External Agents** gom Inbound MCP, Access Tokens, nút Kiểm tra MCP trực tiếp, cấu hình mẫu cho 5 nhóm agent, tải Skill và Outbound MCP Servers. |

### Quy tắc phân quyền & cô lập tenant

- **Gắn cứng theo công ty:** Mỗi token chỉ có hiệu lực cho đúng `companyId` được cấp. Gọi sang `/mcp/{otherCompanyId}` luôn trả `401 Unauthorized`.
- **Kiểm tra trạng thái thực ở mỗi request:** Mọi yêu cầu MCP đều xác minh lại `actor_user_id` vẫn đang `approved` và còn thành viên hợp lệ trong công ty (hoặc quyền agency tương ứng). Nếu tài khoản bị hạ quyền xuống `viewer`, hệ thống tự động giới hạn phạm vi về tối đa `kb:read` + `tasks:read` bất kể token được cấp trước đó ghi gì.
- **5 Scope tối thiểu quyền:**
  - `kb:read` — Đọc & tìm kiếm Kho tri thức, đọc `marketing://kb/{path}`.
  - `kb:write` — Thêm, cập nhật, xoá tài liệu Kho tri thức.
  - `leader:chat` — Tạo cuộc hội thoại, chat với Trưởng nhóm, lập kế hoạch, chạy kế hoạch và tạo báo cáo.
  - `tasks:read` — Xem tổng quan công ty, đội ngũ, tiến độ workflow, chi tiết công việc, Editorial SEO Tracker và danh sách site WordPress.
  - `tasks:manage` — Giao việc nhanh qua Văn phòng AI, duyệt/yêu cầu sửa/huỷ việc, trả lời gỡ chặn (`task_respond`) và chạy lại việc (`task_run`).

---

## 2. Danh mục 23 MCP Tools, 5 Resources & 4 Prompts

### 23 Tools theo nhóm

| Nhóm | Tools | Scope |
|---|---|---|
| **Kho tri thức (5)** | `kb_list`, `kb_search`, `kb_read` | `kb:read` |
| | `kb_upsert`, `kb_delete` | `kb:write` |
| **Trưởng nhóm Marketing (6)** | `conversation_list`, `conversation_get` | `tasks:read` |
| | `conversation_create`, `leader_send_message`, `leader_plan`, `leader_run_plan`, `leader_report` | `leader:chat` |
| **Đội ngũ & Văn phòng AI (2)** | `team_list_agents` | `tasks:read` |
| | `office_dispatch_task` | `tasks:manage` |
| **Theo dõi & Quản lý công việc (7)** | `dashboard_summary`, `workflow_status`, `task_list`, `task_get` | `tasks:read` |
| | `task_review`, `task_respond`, `task_run` | `tasks:manage` |
| **Nội dung & Kênh xuất bản (2)** | `content_tracker_read`, `wordpress_sites` | `tasks:read` |

> **Lưu ý về `leader_run_plan`:** Mặc định `wait: false` (chạy nền và trả về ngay `{ queued: true, taskIds }`) để tránh lỗi timeout HTTP 60 giây trên các MCP client. Sau đó agent theo dõi tiến độ bằng `workflow_status` hoặc `task_get`.

### 5 MCP Resources

- `marketing://skill` — Nội dung `SKILL.md` đã điền sẵn ngữ cảnh công ty (mọi token hợp lệ đều đọc được).
- `marketing://status` — Tổng quan trạng thái công ty, số việc theo trạng thái, ngân sách và việc đang bị chặn (`tasks:read`).
- `marketing://team` — Danh sách 11 agent, trạng thái bật/tắt và model đang gán (`tasks:read`).
- `marketing://tasks` — 50 công việc gần nhất kèm thống kê trạng thái (`tasks:read`).
- `marketing://kb/{path}` — Template đọc trực tiếp nội dung Markdown của một tài liệu trong Kho tri thức (`kb:read`).

### 4 MCP Prompts

- `marketing_brief` — Khởi tạo yêu cầu chiến dịch chuẩn 6 trường gửi Trưởng nhóm.
- `delegate_specialist_task` — Giao trực tiếp một đầu việc cho 1 chuyên viên cụ thể.
- `kb_sync_document` — Quy trình đọc kiểm tra trước khi cập nhật tài liệu vào Kho tri thức.
- `monitor_and_unblock_work` — Kiểm tra tiến độ, duyệt đầu ra và trả lời gỡ chặn các việc `blocked`.

---

## 3. Hướng dẫn kết nối nhanh

1. Mở giao diện web tại `#/cai-dat?tab=mcp`.
2. Tạo một **MCP Access Token** (chọn **Toàn quyền** hoặc **Chỉ đọc** tuỳ nhu cầu) và bấm **Kiểm tra MCP** để xác nhận bắt tay thành công.
3. Chọn tab client bạn đang dùng và sao chép đoạn cấu hình (token mới tạo đã được điền sẵn tạm thời trong phiên):
   - **Claude Code:** chạy lệnh `claude mcp add --transport http ...`
   - **Google Antigravity:** dán khối `mcpServers` (`serverUrl` + `headers`) vào cấu hình MCP.
   - **OpenAI Codex:** dán mục `[mcp_servers."..."]` vào `~/.codex/config.toml`.
   - **Claude Desktop / Hermes / Generic HTTP MCP:** dán JSON `mcpServers` tương ứng.
4. Tải **Gói Skill (.zip)** (`marketing-agent-mcp.zip`) hoặc `SKILL.md` và đặt vào thư mục skill của agent (ví dụ `~/.claude/skills/marketing-agent-mcp/`, `~/.gemini/config/skills/marketing-agent-mcp/`, `~/.codex/skills/marketing-agent-mcp/`).

### Môi trường phát triển (Dev)

- Vite dev server (`apps/web/vite.config.ts`) đã cấu hình proxy `/mcp` về backend Rust (`BACKEND_URL`), nên bạn có thể kết nối trực tiếp qua cả `http://localhost:5173/mcp/{companyId}` hoặc `http://127.0.0.1:4010/mcp/{companyId}`.
- Khi triển khai production phía sau reverse proxy, hãy đặt biến môi trường `PUBLIC_BASE_URL` để URL trong tab Cài đặt và trong file `SKILL.md` sinh ra đúng domain công khai.
