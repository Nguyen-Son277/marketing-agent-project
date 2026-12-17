# Tài liệu dự án

Điểm vào cho mọi tài liệu của **Đội Agent Marketing**. Nếu bạn mới vào repo, đọc
theo thứ tự ở §4 — nó được xếp để bạn hiểu hệ thống trước khi chạy nó.

---

## 1. Mục lục tài liệu

| Tài liệu | Trả lời câu hỏi | Đối tượng |
|---|---|---|
| [deploy-coolify.md](./deploy-coolify.md) | Triển khai production lên Coolify (Cloudflare Tunnel hoặc Traefik), persistent volume `/data`, sao lưu nóng SQLite ra sao? | Người vận hành / DevOps |
| [van-hanh.md](./van-hanh.md) | Cài, chạy, sao lưu, xử lý sự cố thế nào? | Người vận hành / DevOps |
| [kien-truc.md](./kien-truc.md) | Vì sao thiết kế như vậy? Schema, ranh giới tin cậy, ngưỡng nâng cấp | Kỹ sư, người đánh giá |
| [so-do-doi-agent.md](./so-do-doi-agent.md) | Đội có ai, làm gì, đọc được tri thức nào, dùng model nào? | Người dùng, quản trị |
| [luong-hoat-dong.md](./luong-hoat-dong.md) | Một yêu cầu chạy qua những bước nào, khi nào bị chặn? | Người dùng, kỹ sư |
| [seo-da-du-an.md](./seo-da-du-an.md) | Tạo hồ sơ website, gán skill và giao việc SEO thế nào? | Người dùng, quản trị |
| [quy-trinh-editorial-tracker-seo.md](./quy-trinh-editorial-tracker-seo.md) | Quy trình chuẩn 7 bước (DLN/OCPRA), Checklist 16 điểm, khóa cột công thức và chế độ YMYL cho Google Sheets Editorial Tracker | Người dùng, SEO Lead |
| [mau-ho-so-kb-b2b-ocpra.md](./mau-ho-so-kb-b2b-ocpra.md) | Mẫu hồ sơ Kho kiến thức B2B ẩn danh minh họa SSOT, OCPRA, DLN Internal Link 8 trường và cổng AI Pilot | Người dùng, SEO Lead |
| [api.md](./api.md) | Có endpoint nào, quyền gì, trả về hình dạng gì, SSE ra sao? | Lập trình viên tích hợp |
| [mcp-va-skill.md](./mcp-va-skill.md) | Kết nối external agent (Claude Code, Antigravity, Codex, Hermes…) qua Inbound MCP & gói Skill ra sao? | Người dùng, kỹ sư tích hợp |
| [google-search-console.md](./google-search-console.md) | Kết nối Google Search Console đa dự án (Service Account / OAuth), xem hiệu quả từ khoá/pages và tối ưu nội dung ra sao? | Người dùng, SEO Lead |
| [thong-bao.md](./thong-bao.md) | Chuông thông báo, trạng thái đọc, cảnh báo chi phí và quyền trình duyệt hoạt động thế nào? | Người dùng, lập trình viên |
| [phan-loai-model-chat.md](./phan-loai-model-chat.md) | Model chat, ChatCompletion và lỗi JSON phân loại được xử lý thế nào? | Người dùng, lập trình viên |
| [../README.md](../README.md) | Đây là sản phẩm gì, chạy thử trong 5 lệnh | Mọi người |

---

## 2. Bản đồ mã nguồn

Repo là một **hybrid Rust Cargo workspace + pnpm workspace**. Backend viết bằng Rust gồm 9 crate trong `crates/`; giao diện web và sidecar trình duyệt viết bằng TypeScript trong `apps/` và `packages/`.

### 2.1 Từng crate và package làm gì

| Crate / Package | Vai trò | Nội dung chính |
|---|---|---|
| `crates/ma-core` | **Lõi dùng chung Rust**, không phụ thuộc crate nào khác | Cấu hình (`config.rs`), danh mục domain (`domain.rs`: 11 role, 6 danh mục KB), mã lỗi (`error.rs`), i18n backend (`i18n.rs`), tiện ích mã hoá & thời gian |
| `crates/ma-db` | **Tầng dữ liệu duy nhất**. Chỉ phụ thuộc `ma-core` | SQLite WAL + FTS5 (`rusqlite` bundled), 32 migration append-only (`migrations.rs`, gồm `0031_drop_daily_reports`), 14 repository theo `company_id`, `SecretBox` AES-256-GCM + scrypt, `password.rs`, `vector.rs` |
| `crates/ma-seed` | Cài catalog & công ty mẫu | 11 agent định nghĩa sẵn, 39 skill (nhúng `seed/seo-skills/*/SKILL.md` lúc biên dịch), hàm seed idempotent |
| `crates/ma-llm` | Nói chuyện với nhà cung cấp LLM | OpenAI-compatible & Anthropic SSE/JSON adapters, model chain router + capability guard, `CostMeter` ghi `runs`/`usage_daily` |
| `crates/ma-kb` | Kho kiến thức công ty | Frontmatter + heading chunker, embedding (`local`/`remote`/`hash`), trích xuất PDF/DOCX/TXT/ảnh, RRF hybrid retriever (**lọc ACL trước khi xếp hạng**), indexer và worker phân loại nền |
| `crates/ma-tools` | Tool & worker tích hợp ngoài | `ToolRegistry`, SSRF guard, SMTP TLS, `BrowserWorkerClient`, WordPress worker, CampaignLoop policy/CSV/worker, outbound MCP client |
| `crates/ma-runtime` | Vòng lặp chạy **một** agent | `build_system_prompt`, context compaction an toàn cho tool-call, vòng lặp model↔tool bất đồng bộ có failover key và budget guard |
| `crates/ma-orchestrator` | **Bộ điều phối**: Leader, Planner, DAG, Dispatcher, ReviewGate, Reporter | `EventBus`, `BriefGate` 6 trường + thẻ hỏi làm rõ, parser kế hoạch Markdown + kiểm DAG, chạy song song có `Semaphore`, `ReviewGate` 6 mục, báo cáo 7 mục |
| `crates/ma-server` | HTTP API + SSE + phục vụ SPA + CLI | Axum 0.8 + Tokio router, session/tenancy middleware, AI Office 3D, Skills versioned, static SPA fallback, CLI `marketing-agent` (`serve`, `seed`, `grant-admin`, `kb-index`) |
| `packages/shared` | Hợp đồng TypeScript dùng chung cho web & browser-worker | Kiểu domain, schema Zod, hằng số AI Office, đường dẫn API |
| `packages/i18n` | Danh mục bản dịch giao diện `vi`/`en` | Catalog i18next và hàm định dạng |
| `apps/web` | Giao diện React + Vite | Mã nguồn chuẩn tiếng Anh + JSDoc, proxy `/api`, `/healthz`, `/readyz` sang Rust server |
| `apps/browser-worker` | Sidecar trình duyệt Playwright | Tự động hoá phiên trình duyệt xã hội & kiểm tra WordPress cô lập |

### 2.2 Quan hệ phụ thuộc (Rust Cargo workspace + pnpm workspace)

Quy tắc bất biến: **tầng trên chỉ được phụ thuộc tầng dưới (đồ thị hoàn toàn không có chu trình).** `ma-core` không phụ thuộc crate nào trong workspace; `ma-db` chỉ phụ thuộc `ma-core`.

```
                         apps/web ──────────────► packages/shared, packages/i18n
                         apps/browser-worker ───► packages/shared

   crates/ma-server ────► ma-core, ma-db, ma-seed, ma-llm, ma-kb, ma-tools, ma-runtime, ma-orchestrator
        ├──► ma-orchestrator ──► ma-core, ma-db, ma-llm, ma-runtime, ma-kb, ma-tools
        ├──► ma-runtime      ──► ma-core, ma-db, ma-llm, ma-tools
        ├──► ma-kb           ──► ma-core, ma-db, ma-llm
        ├──► ma-tools        ──► ma-core, ma-db
        ├──► ma-llm          ──► ma-core, ma-db
        └──► ma-seed         ──► ma-core, ma-db
                                      └─► ma-core
```

Bảng phụ thuộc trực tiếp theo `Cargo.toml` và `package.json`:

| Crate / Package | Phụ thuộc workspace | Công nghệ chính |
|---|---|---|
| `crates/ma-core` | — | Cấu hình, domain (11 role, 6 danh mục KB), crypto, lỗi, i18n backend |
| `crates/ma-db` | `ma-core` | `rusqlite` (SQLite bundled WAL + FTS5), AES-256-GCM, scrypt |
| `crates/ma-seed` | `ma-core`, `ma-db` | Seed 11 agent + 39 skill (`seed/seo-skills/*/SKILL.md`) |
| `crates/ma-llm` | `ma-core`, `ma-db` | Adapter OpenAI-compatible & Anthropic, router + cost meter |
| `crates/ma-kb` | `ma-core`, `ma-db`, `ma-llm` | Chunker, embeddings, RRF hybrid retriever lọc ACL trước xếp hạng |
| `crates/ma-tools` | `ma-core`, `ma-db` | SSRF guard, SMTP TLS, WordPress REST/Bridge, CampaignLoop, Browser worker client, MCP |
| `crates/ma-runtime` | `ma-core`, `ma-db`, `ma-llm`, `ma-tools` | System prompt, compaction, tool-loop & failover key |
| `crates/ma-orchestrator` | `ma-core`, `ma-db`, `ma-llm`, `ma-runtime`, `ma-kb`, `ma-tools` | EventBus, BriefGate 6 trường, Planner DAG, Dispatcher, ReviewGate, Reporter |
| `crates/ma-server` | toàn bộ crate trên | Axum 0.8 + Tokio HTTP/SSE server, SPA fallback, CLI `marketing-agent` |
| `packages/shared` | — | Kiểu API & domain TypeScript dùng chung, `zod` |
| `packages/i18n` | — | Từ điển song ngữ `vi`/`en` (`i18next`) |
| `apps/web` | `shared`, `i18n` | React 19 + Vite SPA |
| `apps/browser-worker` | `shared` | Sidecar Playwright điều khiển Chrome cô lập |

### 2.3 Vòng đời một request (đường ngắn nhất để định vị mã)

```
apps/web (fetch, cookie ma_session)
  → crates/ma-server/src/lib.rs        router Axum + middleware bảo mật + SPA fallback
  → crates/ma-server/src/http.rs       session → require_membership → require_manage|require_member
  → crates/ma-server/src/routes/*.rs   validate JSON/multipart + anti-enumeration 404
  → crates/ma-orchestrator             Leader / Planner / Dispatcher / ReviewGate / Reporter
  → crates/ma-runtime                  vòng lặp model ↔ tool + budget guard
  → crates/ma-llm + ma-tools + ma-kb
  → crates/ma-db (SQLite WAL)          repository cô lập bắt buộc theo company_id
  → SSE: EventBus → `data: <json>`
```

---

## 3. Trạng thái hiện tại — cái gì đã có, cái gì chưa

**Đã hoàn thiện trong workspace hiện hành**
- Kiến trúc Rust 9-crate (`ma-core` … `ma-server`) với 11 agent, 39 SEO skills, SQLite WAL + FTS5 (gồm migration `0031_drop_daily_reports` gỡ bỏ tính năng báo cáo ngày cũ).
- Trải nghiệm điều hành 4 vòng đời trên `apps/web`:
  - **Điều hành:** Trang chủ có Setup Readiness Checklist + Hộp thư Hành động tập trung (Action Inbox), Trao đổi Leader (BriefGate 6 trường + ClarificationCard), Công việc hợp nhất 3 tab (`Cần duyệt`, `Kanban` có lọc + SSE, `Sơ đồ DAG trực tiếp`), Văn phòng AI 3D.
  - **Nội dung & Kênh:** Kế hoạch SEO (đọc Google Sheets công khai lẫn riêng tư qua OAuth, kiểm chuẩn SOP 7 bước, bàn giao 1-click sang Chat Leader & WordPress), WordPress (bộ chọn tài nguyên REST, tối ưu SEO, Lighthouse, duyệt xóa an toàn), Chiến dịch Tự động (CampaignLoop đa mục, DateTime picker, upload CSV), Trình duyệt Tự động (Stepper 4 bước, nhắc bàn giao Agent sau đăng nhập).
  - **Tri thức & Đội AI:** Kho kiến thức tách sạch 2 tab (Tài liệu RAG & Ảnh sản phẩm), Đội Agent tích hợp Sơ đồ 5 lớp & Ma trận phân quyền, Thư viện Kỹ năng có phiên bản.
  - **Quản trị:** Chi phí & Lượt chạy (lọc ngày đầy đủ, hạn mức ngân sách), Công ty & Thành viên (mời/đổi vai trò/gỡ an toàn), Cài đặt 8 tab (gồm tab **MCP & External Agents** cho Inbound MCP + gói Skill + Outbound MCP).

**Chưa có trong repo**
- Render ảnh/video thật; ads thật (Google/Meta mới ở mức khuôn, mặc định chỉ trả kế hoạch); billing nhiều tổ chức.

---

## 4. Thứ tự đọc đề xuất cho người mới

**Nếu bạn sẽ vận hành (không viết mã):**

1. [../README.md](../README.md) — sản phẩm là gì, quick start 5 lệnh.
2. [van-hanh.md](./van-hanh.md) §1–§5 — cài, biến môi trường, chạy dev/production.
3. [van-hanh.md](./van-hanh.md) §7–§9 — sức khoẻ, **sao lưu**, `APP_SECRET`. Ba mục
   này quyết định bạn có mất dữ liệu hay không.
4. [so-do-doi-agent.md](./so-do-doi-agent.md) — biết đội có ai, ai đọc được gì.
5. [van-hanh.md](./van-hanh.md) §11–§13 — xử lý sự cố và giới hạn.

**Nếu bạn sẽ đọc/sửa mã:**

1. [kien-truc.md](./kien-truc.md) — bài toán, 5 quyết định kiến trúc, và **vì sao**
   mỗi quyết định. Đọc hết; mọi thứ khác suy ra từ đây.
2. `packages/shared/src/types.ts` + `domain.ts` — vốn từ của toàn hệ thống.
3. `packages/shared/src/api.ts` — hợp đồng giữa web và server.
4. `crates/ma-db/src/migrations.rs` + `database.rs` — hình dạng dữ liệu và ràng buộc
   vận hành (append-only, WAL, một writer).
5. [luong-hoat-dong.md](./luong-hoat-dong.md) — state machine và 4 cơ chế kiểm soát.
6. `crates/ma-orchestrator/src/service.rs` rồi `planner.ts` / `planner.rs` → `dispatcher.rs` →
   `review.rs` → `reporter.rs` — theo đúng thứ tự một lượt chạy.
7. `crates/ma-runtime/src/runner.rs` + `crates/ma-llm/src/router.rs` — chỗ
   dễ sai nhất: vòng lặp, ngân sách, chọn model.
8. `crates/ma-server/src/lib.rs` + `http.rs` + `routes/` — ranh giới tin cậy.
9. `crates/ma-kb/src/retriever.rs` — lọc ACL **trước** khi xếp hạng; đọc kỹ trước
   khi sửa bất cứ thứ gì trong kho kiến thức.
10. [api.md](./api.md) — khi cần đụng vào route hoặc giao diện.

**Nếu bạn là kỹ sư đánh giá thiết kế:** đọc [kien-truc.md](./kien-truc.md) §1 (ràng
buộc đã kiểm chứng), §6 (ranh giới tin cậy), §7 (ngưỡng nâng cấp) — đó là phần trả
lời "vì sao không phải X".

---

## 5. Quy ước tài liệu

- Viết tiếng Việt, câu ngắn, ưu tiên **vì sao** và **cạm bẫy** hơn danh sách lệnh.
- Mọi thông tin kỹ thuật (lệnh, biến môi trường, đường dẫn, endpoint) phải kiểm
  chứng được từ mã nguồn. Khi tài liệu và mã lệch nhau, **mã nguồn là nguồn chân lý**
  — và chỗ lệch được ghi rõ trong tài liệu thay vì bỏ qua.
- Nguồn chân lý theo loại thông tin:
  - Hợp đồng API và hình dạng phản hồi → `packages/shared/src/api.ts`
  - Kiểu domain và danh mục → `packages/shared/src/domain.ts`, `types.ts`
  - Schema DB → `crates/ma-db/src/migrations.rs`
  - Cấu hình và biến môi trường → `crates/ma-core/src/config.rs`, `.env.example`
  - Lệnh chạy → `package.json` (scripts)

Quản trị website: [WordPress — cài bridge, kết nối, job, backup và kiểm thử](wordpress.md).
