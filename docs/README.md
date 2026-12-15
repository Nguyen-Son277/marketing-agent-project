# Tài liệu dự án

Điểm vào cho mọi tài liệu của **Đội Agent Marketing**. Nếu bạn mới vào repo, đọc
theo thứ tự ở §4 — nó được xếp để bạn hiểu hệ thống trước khi chạy nó.

---

## 1. Mục lục tài liệu

| Tài liệu | Trả lời câu hỏi | Đối tượng |
|---|---|---|
| [van-hanh.md](./van-hanh.md) | Cài, chạy, sao lưu, xử lý sự cố thế nào? | Người vận hành / DevOps |
| [kien-truc.md](./kien-truc.md) | Vì sao thiết kế như vậy? Schema, ranh giới tin cậy, ngưỡng nâng cấp | Kỹ sư, người đánh giá |
| [so-do-doi-agent.md](./so-do-doi-agent.md) | Đội có ai, làm gì, đọc được tri thức nào, dùng model nào? | Người dùng, quản trị |
| [luong-hoat-dong.md](./luong-hoat-dong.md) | Một yêu cầu chạy qua những bước nào, khi nào bị chặn? | Người dùng, kỹ sư |
| [seo-da-du-an.md](./seo-da-du-an.md) | Tạo hồ sơ website, gán skill và giao việc SEO thế nào? | Người dùng, quản trị |
| [quy-trinh-editorial-tracker-seo.md](./quy-trinh-editorial-tracker-seo.md) | Quy trình chuẩn 7 bước (DLN/OCPRA), Checklist 16 điểm, khóa cột công thức và chế độ YMYL cho Google Sheets Editorial Tracker | Người dùng, SEO Lead |
| [mau-ho-so-kb-b2b-ocpra.md](./mau-ho-so-kb-b2b-ocpra.md) | Mẫu hồ sơ Kho kiến thức B2B ẩn danh minh họa SSOT, OCPRA, DLN Internal Link 8 trường và cổng AI Pilot | Người dùng, SEO Lead |
| [api.md](./api.md) | Có endpoint nào, quyền gì, trả về hình dạng gì, SSE ra sao? | Lập trình viên tích hợp |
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

### 2.2 Quan hệ phụ thuộc (đọc từ `packages/*/package.json`)

Quy tắc bất biến: **tầng trên chỉ được import tầng dưới.** `shared` không import gì
trong repo; `db` chỉ import `shared`. Không có import ngược.

```
                         apps/web ──────────────► shared
                                                     ▲
   apps/server ─────────► shared, db ───────────────┤
        │  (import động, tuỳ chọn)                   │
        ├──► orchestrator ──► shared, db, llm, agent-runtime, kb, tools
        │                          │         │         ▲       │
        │                          ▼         ▼         │       ▼
        ├──► kb ──────────► shared, db        │    agent-runtime ──► db, llm, shared
        │                                     │         ▲
        └──► tools ───────► shared, db        └── llm ──┘
                                              llm ──► db, shared
   seed ────────────────► shared, db
```

Bảng phụ thuộc trực tiếp (chính xác theo `package.json`):

| Package | Phụ thuộc workspace | Phụ thuộc ngoài |
|---|---|---|
| `shared` | — | `zod` |
| `db` | `shared` | `better-sqlite3`, `zod` |
| `llm` | `shared`, `db` | `zod` |
| `kb` | `shared`, `db` | `zod` |
| `tools` | `shared`, `db` | `zod` |
| `agent-runtime` | `shared`, `db`, `llm` | — |
| `orchestrator` | `shared`, `db`, `llm`, `agent-runtime`, `kb`, `tools` | `zod` |
| `apps/server` | `shared`, `db` | `zod` |
| `apps/web` | `shared` | `react`, `react-dom` (dev: `vite`, `@vitejs/plugin-react`) |
| `seed` | `shared`, `db` | — |

**Lưu ý về `apps/server`:** `package.json` hiện chỉ khai báo `shared`, `db`, `zod`.
`main.ts` nạp các module route và `@marketing-agent/tools` bằng `import()` **động,
bọc `try/catch`** — cố ý, để một package chưa xong không làm sập boot. Nhờ vậy
server vẫn khởi động được trong checkout từng phần. Giao diện dùng alias Vite trỏ
thẳng vào `packages/shared/src/index.ts` (`vite.config.ts`), nên không cần build
package trước khi chạy dev.

### 2.3 Vòng đời một request (đường ngắn nhất để định vị mã)

```
apps/web (fetch, cookie ma_session)
  → apps/server/src/app.ts         định tuyến + error boundary
  → http/middleware.ts             session → requireMembership → requireManage|requireWork
  → routes/*.ts                    validate body (packages/shared/schemas.ts)
  → packages/orchestrator          Leader / Planner / Dispatcher / Review / Report
  → packages/agent-runtime         vòng lặp tool
  → packages/llm + packages/tools + packages/kb
  → packages/db (SQLite)           repos, companyId bắt buộc
  → SSE: ctx.events → `event: <type>` + `data: <json>`
```

---

## 3. Trạng thái hiện tại — cái gì đã có, cái gì chưa

Nói thẳng để người mới không mất thời gian đi tìm thứ chưa tồn tại:

**Đã xong và đã commit**
- Pha 0: `shared`, schema SQLite + repos, crypto, seed catalog 10 agent.
- Pha 1: `llm`, `agent-runtime`, `kb`, `tools`, lõi `apps/server` (auth, tenancy,
  health, phục vụ SPA).
- Pha 2: `orchestrator` (Leader, Planner, DAG, ReviewGate, Reporter).

**Đang hoàn thiện**
- CampaignLoop (`packages/campaign-domain`, `packages/db/src/repos/campaign.ts`,
  `apps/server/src/routes/campaign-loop-routes.ts`) đã có agency/client access,
  consent, policy, durable jobs và giao diện. Connector metrics ngoài snapshot
  thực thi vẫn là bước tiếp theo.
- `apps/server/src/routes/*` và `apps/web/src/screens/*` đã có các module chính;
  khi tài liệu cũ lệch với mã, mã nguồn và test là nguồn sự thật.

**Chưa có trong repo**
- `Dockerfile` / `docker-compose.yml` — tài liệu [van-hanh.md](./van-hanh.md) §6 mô
  tả thiết kế và ghi rõ file chưa tồn tại.
- Render ảnh/video thật; ads thật (Google/Meta mới ở mức khuôn, mặc định chỉ trả
  kế hoạch); billing nhiều tổ chức.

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
4. `packages/db/src/migrations.ts` + `database.ts` — hình dạng dữ liệu và ràng buộc
   vận hành (append-only, WAL, một writer).
5. [luong-hoat-dong.md](./luong-hoat-dong.md) — state machine và 4 cơ chế kiểm soát.
6. `packages/orchestrator/src/service.ts` rồi `planner.ts` → `dispatcher.ts` →
   `agent-runner.ts` → `review.ts` → `reporter.ts` — theo đúng thứ tự một lượt chạy.
7. `packages/agent-runtime/src/tool-loop.ts` + `packages/llm/src/router.ts` — chỗ
   dễ sai nhất: vòng lặp, ngân sách, chọn model.
8. `apps/server/src/app.ts` + `http/middleware.ts` + `routes/` — ranh giới tin cậy.
9. `packages/kb/src/retriever.ts` — lọc ACL **trước** khi xếp hạng; đọc kỹ trước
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
  - Schema DB → `packages/db/src/migrations.ts`
  - Cấu hình và biến môi trường → `apps/server/src/config.ts`, `.env.example`
  - Lệnh chạy → `package.json` (scripts)

Quản trị website: [WordPress — cài bridge, kết nối, job, backup và kiểm thử](wordpress.md).
