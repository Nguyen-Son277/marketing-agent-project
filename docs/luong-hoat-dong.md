# Luồng hoạt động

Tài liệu này mô tả hệ thống chạy như thế nào khi người dùng đặt một yêu cầu
marketing: từ câu chat đầu tiên tới báo cáo cuối cùng, kèm các trạng thái và
điểm kiểm soát.

---

## 1. Luồng end-to-end

```mermaid
sequenceDiagram
    autonumber
    actor U as Người dùng
    participant S as Server<br/>(auth · tenancy · SSE)
    participant L as Leader Agent
    participant P as Planner + Dispatcher
    participant W as Worker pool<br/>(3–5 slot song song)
    participant X as Agent chuyên môn
    participant K as Kho kiến thức
    participant T as Tool Registry
    participant EXT as API ngoài

    U->>S: Đăng nhập, chọn công ty
    U->>L: "Lập kế hoạch content tháng 11 cho Sapa POS"
    Note over L: <b>BriefGate</b> — kiểm tra 6 trường
    L-->>U: Hỏi làm rõ (tối đa 3 câu): mục tiêu? KPI? ngân sách?
    U->>L: Trả lời + chốt phạm vi
    Note over L: Brief đủ 6 trường → lưu conversations.brief_json
    L->>P: brief có cấu trúc
    P->>P: Sinh DAG · kiểm tra chu trình · kiểm tra role hợp lệ
    P-->>L: DAG hợp lệ (5 việc, 3 mức phụ thuộc)
    L-->>U: Trình kế hoạch — chờ phê duyệt
    U->>L: Duyệt

    loop Theo topological order (việc cùng mức chạy song song)
        P->>W: Phát task
        W->>X: Chạy run (model theo preset của agent)
        Note over X: buildSystemPrompt(role + skills + tools + ACL)
        X->>K: kb_search(query) — <b>ACL lọc trước khi xếp hạng</b>
        K-->>X: chunk + path + heading (có nguồn để trích dẫn)
        X->>T: Gọi tool (kiểm tra quyền ở registry)
        T->>EXT: Firecrawl / GSC / GA4 / Meta / LinkedIn
        EXT-->>T: Dữ liệu hoặc lỗi có cấu trúc
        T-->>X: ToolResult
        alt Thiếu dữ liệu doanh nghiệp / cần quyết định (agent_escalate)
            X->>L: Tầng 1: Leader kiểm tra Brief + toàn bộ KB [*]
            alt Leader tìm thấy thông tin (RESOLVED)
                L-->>X: Trả lời kèm nguồn (agent_messages kind=reply)
            else Thông tin chưa có (NEED_USER)
                L-->>X: Dừng task ở trạng thái blocked + bật chuông thông báo
                U->>S: Trả lời qua POST /api/tasks/:id/respond
                S->>W: Chạy lại task + tự mở khoá các việc phụ thuộc phía sau
            end
        else Cần thông tin từ chuyên môn khác (agent_ask)
            X->>X: Chạy sub-agent chỉ đọc (depth=1, tối đa maxPeerRounds vòng)
        end
        X->>K: artifact_publish + result_md
        X->>L: handoff — kết quả + nguồn + chi phí
        W-->>P: task done
    end

    Note over L: <b>ReviewGate</b> — checklist 6 mục
    alt Không đạt
        L->>X: Yêu cầu sửa kèm lý do (tối đa 2 vòng)
    end
    L->>L: Tổng hợp báo cáo 7 mục
    L-->>U: 📄 Báo cáo + nguồn + chi phí + rủi ro + đề xuất
    L-->>U: Chờ phê duyệt / chuyển bước tiếp theo
```

---

## 2. State machine của một phiên làm việc

`conversations.phase` đi qua các trạng thái sau. Mỗi bước có điều kiện vào rõ
ràng, nên không có đường nào để một kế hoạch được giao việc khi brief còn thiếu.

```mermaid
stateDiagram-v2
    [*] --> intake: người dùng gửi yêu cầu
    intake --> clarify: thiếu trường trong brief
    clarify --> clarify: hỏi tiếp (tối đa 3 câu/lượt)
    clarify --> brief: đã đủ 6 trường
    intake --> brief: yêu cầu đã đủ rõ
    brief --> plan: Leader sinh DAG
    plan --> assign: DAG hợp lệ + người dùng duyệt
    plan --> clarify: DAG không hợp lệ, cần làm rõ thêm
    assign --> execute: phát task theo topological order
    execute --> execute: task con chạy song song
    execute --> review: mọi task tới trạng thái cuối
    review --> execute: không đạt → yêu cầu sửa (tối đa 2 vòng)
    review --> report: đạt checklist
    report --> closed: người dùng nhận báo cáo
    closed --> [*]

    note right of brief
        BriefGate: 6 trường bắt buộc
        mục tiêu · KPI · phạm vi
        thời hạn · ngân sách · ràng buộc
    end note

    note right of review
        ReviewGate: đủ đầu ra?
        có nguồn? đúng brand?
        đạt KPI? khả thi? an toàn?
    end note
```

---

## 3. Trạng thái của một công việc (task)

```mermaid
stateDiagram-v2
    [*] --> draft: Planner tạo
    draft --> assigned: giao cho chuyên môn
    assigned --> in_progress: worker nhận slot
    in_progress --> blocked: thiếu dữ liệu / tool lỗi / vượt ngân sách
    blocked --> assigned: Người dùng trả lời qua /respond (kèm tự chạy tiếp nhánh phụ thuộc)
    assigned --> in_progress: worker nhận slot chạy lại
    in_progress --> review: chuyên môn bàn giao
    review --> in_progress: yêu cầu sửa (revision_count +1)
    review --> done: Leader duyệt
    in_progress --> failed: hết retry hoặc escalate thất bại
    draft --> cancelled: người dùng huỷ
    assigned --> cancelled: người dùng huỷ
    in_progress --> cancelled: người dùng huỷ
    done --> [*]
    failed --> [*]
    cancelled --> [*]
```

`done`, `failed`, `cancelled` là trạng thái cuối. Lớp repo **từ chối** chuyển một
task đã ở trạng thái cuối sang trạng thái đang chạy — muốn làm lại thì phải tạo
task mới, nhờ vậy lịch sử chi phí và kết quả không bị ghi đè.

---

## 4. Bốn cơ chế kiểm soát

### 4.1 BriefGate — chặn ở đầu vào

Trước khi được phép tạo task, Leader phải chốt đủ 6 trường: **mục tiêu, KPI, phạm
vi, thời hạn, ngân sách, ràng buộc**. Thiếu trường nào thì hỏi đúng trường đó,
tối đa 3 câu một lượt, và **không tự suy diễn**.

*Vì sao:* chi phí sửa sai tăng theo cấp số nhân theo tiến độ. Một KPI mơ hồ được
phát hiện ở bước này tốn một câu hỏi; phát hiện sau khi 8 agent đã chạy tốn cả
lượt làm việc.

### 4.2 DAG validation — chặn kế hoạch sai

Planner kiểm tra trước khi giao việc: mọi `role` tồn tại và đang bật, đồ thị
không có chu trình, mỗi task có ít nhất một đầu ra kiểm chứng được, mọi task đều
có đường tới mục tiêu đã chốt. Không đạt thì trả lỗi cho Leader để sửa kế hoạch,
chứ không giao việc rồi mới phát hiện.

### 4.3 ReviewGate — chặn ở đầu ra

Leader kiểm tra tự động (lỗi kỹ thuật, đầu ra thiếu/quá ngắn, thiếu trích dẫn nguồn) kết hợp đánh giá chất lượng trước khi duyệt. Nếu có lỗi có thể tự khắc phục (`missing_artifact`, `no_sources`, `failed`), hệ thống tự động chạy vòng sửa có mục tiêu kèm ghi chú từ Leader tối đa `min(maxRevisionsPerTask, 2)` vòng (không tự chạy lại các task đang `blocked` chờ người dùng).

### 4.4 Budget guard — chặn chi phí

Ba trần: chi phí một task (cộng gộp cả lượt chạy cha và toàn bộ lượt hỏi-đáp con `agent_ask` / Leader triage trên cùng `task_id`, không ghi trùng vào `usage_daily`), chi phí một công ty mỗi ngày, và số bước model một lượt chạy. Vượt trần thì run dừng ngay với trạng thái `budget_exceeded`, task chuyển `blocked`, và người dùng được thông báo kèm số đã dùng. Không có đường nào để một vòng lặp agent tiêu hết ngân sách trong im lặng.

---

## 5. Khi có sự cố

| Tình huống | Hệ thống làm gì | Người dùng thấy gì |
|---|---|---|
| Provider trả 429 / 5xx | Backoff mũ, retry có giới hạn; hết retry thì thử API key kế tiếp của cùng URL, rồi mới chuyển model dự phòng đã cấu hình | Task chậm hơn; nếu vẫn lỗi thì task `failed` kèm lý do |
| Model không hỗ trợ tool | Capability guard tự chọn model cùng provider có `supports_tools` | Không thấy gì; lý do được ghi vào `runs` |
| Vượt context | Nén phần cũ thành tóm tắt có cấu trúc, thu nhỏ top-K tri thức | Không thấy gì; bản ghi nén lưu trong `messages.meta_json` |
| Vượt ngân sách | Dừng run, task `blocked` | Thông báo kèm số token/chi phí đã dùng và cách tăng trần |
| Tool ngoài chưa kết nối | Trả lỗi cấu trúc `needs_configuration` | Agent đề nghị bạn kết nối; **không** bịa số liệu |
| Agent hỏi agent vô hạn | Khoá cứng độ sâu `call_depth = 1` (sub-agent bị tước `agent_ask`/`agent_escalate` và mọi tool ghi/duyệt ngoài) + giới hạn `maxPeerRounds` cho từng cặp trên mỗi task | Hết lượt hỏi thì hệ thống trả thông báo giới hạn để agent chốt kết quả hoặc leo thang |
| DAG có chu trình | Planner từ chối, trả lỗi cho Leader | Leader trình kế hoạch đã sửa |
| Truy cập chéo công ty | Lớp repo bắt buộc `companyId`; middleware trả 404 | "Không tìm thấy công ty" |
| SQLite bị khoá | WAL + `busy_timeout` 5s + hàng đợi ghi tuần tự | Không thấy gì ở tải bình thường |
| Index tri thức gián đoạn | `kb_index_jobs` ghi `failed`; index lại theo tài liệu | Màn hình Kho kiến thức hiện trạng thái lỗi |
| Mất `APP_SECRET` | Không giải mã được bí mật đã lưu | Lỗi cấu hình rõ ràng, không rò rỉ giá trị |

---

## 6. Trao đổi giữa các agent (Hỏi-Đáp 2 chiều thật & Gỡ chặn 2 tầng)

Hệ thống hỗ trợ trao đổi 2 chiều thực sự giữa các agent, lưu đầy đủ vào bảng `agent_messages` (xem tại chi tiết **Công việc**) và phát sự kiện metadata-only `agent.message` (không kèm nội dung nhạy cảm) cho **Văn phòng AI 3D**:

1. **Hỏi ngang giữa chuyên viên (`agent_ask`):** Khi Agent A cần dữ liệu thuộc phạm vi chuyên môn của Agent B (ví dụ `content-writer` hỏi `seo-technical` từ khóa chính hoặc hỏi `analytics` chỉ số GA4), runtime chạy trực tiếp sub-agent B ở chế độ **chỉ đọc (`read_only_tools = true`, `call_depth = 1`, tối đa 3 bước, timeout 45s)** với đúng ACL Kho kiến thức của B, lưu cặp `request`/`reply` vào `agent_messages` và trả câu trả lời thật ngay trong tool output của A. Giới hạn bởi `maxPeerRounds` (cấu hình trong **Cài đặt → Giới hạn**, mặc định `2` vòng/cặp/task) và ngân sách gộp của task.
2. **Leo thang 2 tầng (`agent_escalate` / `blocker_report`):**
   - **Tầng 1 — Gỡ chặn nội bộ qua Leader:** Hệ thống gọi `marketing-leader` (có quyền đọc toàn bộ Kho kiến thức `["*"]`, Brief đã chốt và lịch sử hội thoại) kiểm tra xem thông tin đã tồn tại trong công ty chưa. Nếu có (`RESOLVED:`), Leader trả lời ngay để chuyên viên tiếp tục làm việc không bị gián đoạn.
   - **Tầng 2 — Chặn thật để hỏi Người dùng (`NEED_USER:`):** Nếu thông tin thực sự thiếu từ phía người dùng hoặc cần quyết định kinh doanh, task chuyển sang trạng thái `blocked` kèm 1–3 câu hỏi cụ thể, bật chuông thông báo `ActionRequired` trên Dashboard và dừng sớm vòng lặp. Người dùng vào màn **Công việc** nhập câu trả lời (`POST /api/tasks/:id/respond`) để bơm thông tin vào prompt chạy lại task và tự động giải tỏa chạy tiếp các task phụ thuộc phía sau.
3. **Handoff (bàn giao dọc):** Khi task hoàn tất hoặc lỗi, kết quả được ghi nhận `handoff`/`blocker` về Leader và truyền vào `## Upstream Task Results` cho các task phụ thuộc ở mức tiếp theo.

---

## 7. Sau khi có báo cáo

Báo cáo có 7 mục cố định, và mục quan trọng nhất là mục đầu:

1. **Tóm tắt điều hành** — 5 dòng cho người bận: đã làm gì, kết quả chính, cần quyết định gì
2. **Kết quả theo mục tiêu** — đối chiếu từng KPI đã chốt
3. **Bằng chứng & nguồn** — tài liệu và tool đã dùng
4. **Chi phí & thời gian** — token/chi phí thật từ `usage_daily`
5. **Rủi ro & giả định** — điều gì có thể làm kết quả sai
6. **Đề xuất bước tiếp theo** — tối đa 3 việc, xếp theo tác động/chi phí
7. **Phụ lục** — liên kết tới artifact đã tạo

Mọi hành vi hướng ra ngoài (đăng bài, gửi email, chạy quảng cáo) mặc định **tạo
bản nháp và chờ bạn phê duyệt**. Đây là lựa chọn có chủ đích: hệ thống chưa đủ
tin cậy để tự phát ngôn thay thương hiệu của bạn, và một bài đăng sai không rút
lại được.

---

## 8. Không gian điều hành hợp nhất & Liên thông kênh xuất bản

Trên giao diện web (`apps/web`), thanh điều hướng được tổ chức theo **4 vòng đời**:

1. **Điều hành:** `Bảng điều khiển` (Setup Readiness Checklist + Hộp thư Hành động), `Trao đổi với Leader`, `Công việc` (gộp 3 tab: **Cần duyệt**, **Bảng Kanban** có lọc + cập nhật trực tiếp qua SSE, và **Sơ đồ chạy trực tiếp DAG**), `Văn phòng AI` (giao việc lẻ bỏ qua BriefGate, dùng chung thang ưu tiên `1..4` và preflight model/ngân sách; task bị yêu cầu sửa có thể chạy lại ngay trên màn Công việc qua `POST /api/tasks/:id/run`).
2. **Nội dung & Kênh:** `Kế hoạch SEO` (`#/noi-dung`) có 2 nút bàn giao 1-click sang `Trao đổi với Leader` (điền sẵn Post ID, từ khóa & lỗi SOP) và `WordPress` (điền sẵn tiêu đề, khung bài, meta description, canonical); phân định rạch ròi giữa `Chiến dịch Tự động` (API/SMTP theo lịch) và `Trình duyệt Tự động` (Chrome thật cho nền tảng không API & WordPress nâng cao).
3. **Tri thức & Đội AI:** `Kho kiến thức` tách riêng 2 tab *Tài liệu RAG* và *Ảnh sản phẩm*; `Đội Agent` tích hợp tab *Sơ đồ & Phân quyền* (redirect tự động từ bookmark `#/so-do` cũ).
4. **Quản trị:** `Chi phí`, `Công ty & Thành viên` (quản lý thành viên công ty có bảo vệ owner cuối cùng), `Cài đặt`.
