# Hướng dẫn Triển khai Production trên VPS cá nhân qua Coolify

Tài liệu này hướng dẫn từng bước triển khai **Marketing Agent** (Rust Axum API + React/Vite SPA + SQLite WAL) lên VPS cá nhân sử dụng **Coolify**.

---

## 1. Kiến trúc & Yêu cầu tài nguyên VPS

- **Container chính (`Dockerfile`):** Đóng gói cả máy chủ API Rust (`marketing-agent`) và giao diện React đã build (`/app/web-dist`) trong **1 container duy nhất** (~100 MB RAM khi nhàn rỗi).
- **Yêu cầu VPS khuyến nghị:**
  - Tối thiểu: **1 vCPU / 2 GB RAM / 20 GB SSD** (lúc build Rust lần đầu cần ~2 GB RAM hoặc swap 2 GB; sau khi build xong chạy rất nhẹ).
  - Khuyến nghị nếu bật thêm `browser-worker` (Playwright): **2 vCPU / 4 GB RAM**.
- **Lưu trữ bền vững (bắt buộc):** Toàn bộ cơ sở dữ liệu SQLite (`marketing.db`), kho kiến thức tải lên và tệp agent tạo ra đều nằm trong **`/data`**. Nếu không gắn Persistent Volume vào `/data`, mọi dữ liệu sẽ mất sau mỗi lần Redeploy.

---

## 2. Triển khai trên Coolify với Cloudflare Tunnel (`https://marketing.nguyenminhson.me`) — Khuyên dùng

Khi dùng Cloudflare Tunnel (`cloudflared`), VPS của bạn **không cần mở cổng 80/443 công khai** và không cần cấu hình Traefik/Let's Encrypt trong Coolify. Toàn bộ lưu lượng đi qua:

`Trình duyệt / MCP Client` → `Cloudflare Edge (HTTPS)` → `container cloudflared` → `http://marketing-agent:3000`

### Bước 1 — Tạo Tunnel trên Cloudflare Zero Trust
1. Vào **Cloudflare Zero Trust** → **Networks** → **Tunnels** → **+ Create a tunnel** → chọn **Cloudflared**.
2. Đặt tên tunnel (ví dụ `marketing-agent-prod`), bấm **Save tunnel**, sau đó copy chuỗi **Tunnel Token** (chuỗi dài bắt đầu bằng `eyJ...`).
3. Chuyển sang tab **Public Hostname** → **+ Add a public hostname**:
   - **Subdomain:** `marketing`
   - **Domain:** `nguyenminhson.me`
   - **Service Type:** `HTTP`
   - **URL:** `marketing-agent:3000`
4. Lưu hostname. Cloudflare sẽ tự tạo bản ghi CNAME `marketing.nguyenminhson.me` trỏ vào tunnel.

> [!TIP]
> Trong Cloudflare Dashboard của domain `nguyenminhson.me`:
> - Tắt **Speed → Optimization → Rocket Loader** và **Scrape Shield → Email Address Obfuscation** (hoặc tạo Configuration Rule tắt riêng cho `marketing.nguyenminhson.me`) để Cloudflare không chèn script inline làm vi phạm `Content-Security-Policy: default-src 'self'`.
> - Backend đã tự động gắn `Cache-Control: no-cache, no-transform`, `X-Accel-Buffering: no`, heartbeat SSE mỗi 20 giây và đọc IP thực từ header `CF-Connecting-IP` khi `TRUST_PROXY_HEADERS=true`.

### Bước 2 — Tạo Resource trong Coolify bằng `docker-compose.coolify.yml`
1. Mở Coolify → chọn Project & Environment → **+ Add New Resource** → **GitHub Repository** (`marketing-agent`, nhánh `master`).
2. Ở mục **Build Pack**, chọn **`Docker Compose`**, đặt **Docker Compose Location** là:
   ```
   /docker-compose.coolify.yml
   ```
3. **Quan trọng:** Để trống ô **Domains** của service `marketing-agent` trong Coolify (vì Cloudflare Tunnel đã phụ trách HTTPS cho `https://marketing.nguyenminhson.me`).
4. Vào tab **Environment Variables** của Coolify và điền:
   - `APP_SECRET` — sinh bằng `openssl rand -hex 32` (**bắt buộc ≥ 32 ký tự ngẫu nhiên**, sao lưu cùng DB)
   - `CLOUDFLARE_TUNNEL_TOKEN` — dán Tunnel Token đã copy ở Bước 1 (**không commit lên Git**)
   - `PUBLIC_BASE_URL` — `https://marketing.nguyenminhson.me`
   - `ADMIN_EMAIL` — email quản trị của bạn (tùy chọn nhưng nên đặt)
5. Volume bền vững `marketing_agent_data:/data` và healthcheck `/readyz` đã khai báo sẵn trong `docker-compose.coolify.yml` (`cloudflared` chỉ kết nối sau khi `marketing-agent` vượt qua `/readyz`).
6. Bấm **Deploy** và kiểm tra `https://marketing.nguyenminhson.me/readyz`.

> [!NOTE]
> Nếu bạn muốn chạy tunnel cấu hình file cục bộ thay vì Token trên Dashboard, xem mẫu tham khảo tại `docker/cloudflared/config.example.yml`.

---

## 3. Phương án thay thế: Triển khai 1 Container qua Coolify Traefik (Không dùng Cloudflare Tunnel)

### Bước 1 — Tạo Application mới
1. Mở bảng điều khiển Coolify → chọn Project & Environment → **+ Add New Resource** → **Public / Private Repository (GitHub)**.
2. Chọn repository `marketing-agent`, branch `master`.
3. Ở mục **Build Pack**, chọn **`Dockerfile`** (Coolify sẽ tự dùng tệp `Dockerfile` ở thư mục gốc).
4. Cấu hình cổng:
   - **Ports Exposes:** `3000`
   - **Domains:** nhập domain HTTPS của bạn, ví dụ `https://marketing.nguyenminhson.me` (Coolify Traefik tự cấp chứng chỉ Let's Encrypt).

### Bước 2 — Gắn Persistent Storage `/data` (Rất quan trọng)
Vào tab **Storages** của Application → **+ Add** → chọn **Volume Mount**:
- **Name:** `marketing-agent-data`
- **Destination Path:** `/data`

> [!NOTE]
> Container chạy bằng user non-root `app` (`UID 10001`, `GID 10001`). Với **Volume Mount** (Docker Named Volume), Docker tự động khởi tạo quyền `10001:10001` từ image. Nếu bạn chọn **Bind Mount** tới một thư mục trên host VPS (ví dụ `/srv/marketing-agent/data`), hãy chạy một lần trên VPS:
> ```bash
> sudo mkdir -p /srv/marketing-agent/data/companies /srv/marketing-agent/data/company-files
> sudo chown -R 10001:10001 /srv/marketing-agent/data
> ```

### Bước 3 — Khai báo Environment Variables
Vào tab **Environment Variables** trong Coolify và thiết lập:

| Biến môi trường | Bắt buộc | Ví dụ / Giá trị | Ghi chú |
|---|---|---|---|
| `APP_SECRET` | **Bắt buộc** | Sinh bằng `openssl rand -hex 32` | Tối thiểu 32 ký tự ngẫu nhiên, **không dùng chuỗi mẫu**. Mã hóa mọi API key LLM, OAuth token và GSC Service Account. **Phải sao lưu cùng DB.** |
| `CLOUDFLARE_TUNNEL_TOKEN` | **Bắt buộc (Compose)** | Token `eyJ...` từ Cloudflare Zero Trust | Chỉ cần khi dùng `docker-compose.coolify.yml` với Cloudflare Tunnel. Không commit lên Git. |
| `PUBLIC_BASE_URL` | **Bắt buộc** | `https://marketing.nguyenminhson.me` | Không có dấu `/` ở cuối. Bắt buộc cho Google OAuth/GSC callback, MCP endpoint snippet và link hủy đăng ký email chiến dịch. |
| `ADMIN_EMAIL` | **Khuyên dùng** | `admin@yourdomain.com` | Tài khoản đăng ký đúng email này sẽ tự động thành Admin hệ thống ngay lần đăng nhập đầu tiên. |
| `EMBEDDING_PROVIDER` | Tùy chọn | `hash` *(mặc định trong image)* hoặc `remote` | Dùng `hash` để chạy nhẹ 0 phụ thuộc; đổi sang `remote` + điền `EMBEDDING_BASE_URL`, `EMBEDDING_API_KEY`, `EMBEDDING_MODEL` nếu muốn tìm kiếm ngữ nghĩa sâu qua OpenAI/OpenRouter/vLLM. |
| `SESSION_TTL_DAYS` | Tùy chọn | `30` | Thời hạn cookie phiên đăng nhập (`1..=365`). |
| `LLM_ALLOWED_PRIVATE_ORIGINS` | Tùy chọn | `http://ollama:11434` | Chỉ đặt nếu bạn nối tới model LLM nội bộ trên mạng Docker/VPS. |
| `RUST_LOG` | Tùy chọn | `info` | Mức log (`info`, `warn`, `debug`). |

> [!TIP]
> Các biến `NODE_ENV=production`, `HOST=0.0.0.0`, `PORT=3000`, `TRUST_PROXY_HEADERS=true`, `WEB_DIST=/app/web-dist`, `DATABASE_PATH=/data/marketing.db`, `COMPANIES_ROOT=/data/company-files`, `KB_ROOT=/data/companies` đã được đặt sẵn trong `Dockerfile` — bạn không cần nhập lại trừ khi muốn ghi đè.

### Bước 4 — Cấu hình Healthcheck trên Coolify
Vào tab **Healthcheck** trong Coolify và bật **Enable Healthcheck**:
- **Method:** `GET`
- **Scheme:** `http`
- **Host:** `127.0.0.1`
- **Port:** `3000`
- **Path:** `/readyz`
- **Return Code:** `200`
- **Interval:** `30` giây | **Timeout:** `5` giây | **Start Period:** `15` giây | **Retries:** `3`

Bấm **Deploy** và theo dõi log build. Lần build Rust đầu tiên thường mất 3–6 phút tùy CPU VPS; các lần sau có cache nhanh hơn nhiều.

---

## 4. Khởi tạo Lần đầu sau khi Deploy thành công

1. Truy cập `https://marketing.nguyenminhson.me/readyz` — xác nhận trả về `{"ready":true,"status":"ready","agentDefs":11,"skills":39}`.
2. Truy cập `https://marketing.nguyenminhson.me`:
   - Đăng ký tài khoản với đúng email đã đặt ở `ADMIN_EMAIL`.
   - Đăng xuất và đăng nhập lại (hoặc chạy lệnh trong Coolify Terminal):
     ```bash
     marketing-agent grant-admin admin@yourdomain.com
     ```
   - Tài khoản `ADMIN_EMAIL` dành riêng để **duyệt tài khoản thành viên**. Tiếp theo đăng ký tài khoản làm việc thường ngày của bạn và dùng tài khoản Admin để duyệt, sau đó tạo công ty đầu tiên.
3. Trong không gian công ty:
   - **Cài đặt → Nhà cung cấp LLM:** thêm URL & API key (OpenAI, Anthropic, Gemini OpenAI-compatible, OpenRouter...) rồi bấm **Tải model**.
   - **Google OAuth / Search Console (`#/search-console`):** thêm Redirect URI vào Google Cloud Console:
     ```
     https://marketing.nguyenminhson.me/oauth/google/callback
     ```
     (Hoặc dán JSON khóa Google Service Account trực tiếp trong màn hình Search Console mà không cần cấu hình OAuth).
   - **Inbound MCP (`Cài đặt → MCP Server`):** tạo Access Token có phạm vi rõ ràng và tải `SKILL.md` / `.zip` cho Claude Code, Codex, Antigravity, Hermes... Endpoint tự động trỏ tới `https://marketing.nguyenminhson.me/mcp/<company_id>`.

---

## 5. Tùy chọn: Bật kèm Sidecar `browser-worker` (Playwright)

Nếu bạn cần tính năng tự động hóa trình duyệt mạng xã hội (`#/trinh-duyet-mang-xa-hoi`), khi dùng `docker-compose.coolify.yml` hãy bổ sung thêm 3 biến môi trường trong Coolify:
- `COMPOSE_PROFILES=browser-worker`
- `BROWSER_WORKER_TOKEN=<chuỗi-ngẫu-nhiên-tối-thiểu-32-ký-tự>`
- `BROWSER_WORKER_ALLOWED_ORIGINS=http://browser-worker:4090`

Không expose cổng `4090` ra Internet — `marketing-agent` sẽ giao tiếp với `browser-worker` hoàn toàn qua mạng Docker nội bộ.

---

## 6. Nâng cấp (Redeploy) & Sao lưu / Phục hồi SQLite

### Nâng cấp Zero-Touch
Khi bạn push phiên bản mới lên `master` và bấm **Redeploy** trong Coolify:
1. Container cũ nhận tín hiệu `SIGTERM`, dừng nhận request mới, chờ các background worker dừng gọn (tối đa 10 giây) và chạy `PRAGMA wal_checkpoint(TRUNCATE)` để gộp toàn bộ WAL vào `/data/marketing.db`.
2. Container mới khởi động, tự động chạy migration SQLite mới nhất, cập nhật danh mục agent/skill built-in và tự đồng bộ bổ sung các công cụ mới cho những công ty hiện có mà không ghi đè tùy chỉnh của bạn.

### Sao lưu nóng an toàn (Cron hằng ngày trên VPS hoặc Coolify Scheduled Task)
Không copy trực tiếp file `marketing.db` bằng `cp` khi ứng dụng đang ghi. Hãy dùng `sqlite3 .backup` có sẵn bên trong container:

```bash
# Chạy trong Coolify Terminal hoặc Scheduled Task của container marketing-agent:
mkdir -p /data/backups
sqlite3 /data/marketing.db ".backup '/data/backups/marketing-$(date +%Y%m%d-%H%M%S).db'"
# Giữ lại 14 bản sao lưu gần nhất:
ls -1t /data/backups/marketing-*.db | tail -n +15 | xargs -r rm -f
```

Đồng thời sao lưu định kỳ:
- Giá trị `APP_SECRET` (lưu trong Password Manager an toàn — mất `APP_SECRET` sẽ không giải mã được API key trong DB).
- Thư mục `/data/companies` và `/data/company-files`.

### Phục hồi từ bản sao lưu
1. Tạm dừng container `marketing-agent` trên Coolify.
2. Xóa các tệp WAL cũ (`/data/marketing.db-wal`, `/data/marketing.db-shm`) và thay `/data/marketing.db` bằng tệp backup đã kiểm tra.
3. Đảm bảo quyền sở hữu là `10001:10001` và `APP_SECRET` khớp với thời điểm sao lưu, rồi bật lại container.
