# Quy trình chuẩn vận hành & điền dữ liệu SEO Editorial Tracker (DLN / OCPRA)

Tài liệu này mô tả chuẩn vận hành bảng theo dõi nội dung đa tab (Google Sheets) kết hợp khung **Decision-First (DLN / OCPRA)**, kiểm soát **AI 1-URL Pilot**, đo lường **6 lớp** và chẩn đoán **`Keep / Change / Wait`**, tích hợp trực tiếp vào màn hình **Quản lý nội dung (`#/noi-dung`)** và đội AI Agent (`seo-editorial-tracker` + `content_tracker_read`) trong `marketing-agent`.

## 1. Cách tích hợp trong `marketing-agent`

- **Màn hình Quản lý nội dung (`#/noi-dung`):**
  - Kết nối bảng Google Sheets chia sẻ công khai ở chế độ chỉ đọc; bật/tắt **Chế độ YMYL / Pháp lý** cho từng nguồn (`PATCH /api/companies/:id/content-sources/:sourceId`).
  - Tự động kiểm tra sức khỏe workbook (Giai đoạn 0: `Authors`, khoảng trắng thừa tên tab, lệch định dạng ngày, thiếu cột GSC trên `Performance`, trùng `Từ khóa chính` / Keyword Cannibalization, tồn đọng & URL bị cắt cụt trên `Backlink Checklist`).
  - Chấm điểm và kiểm soát cổng SEO 7 bước cho từng bài trong ngăn **Xem chi tiết**, tự nhận diện cột tùy chọn `OCPRA / Decision State` (hoặc suy luận mềm để tương thích ngược 100% với bảng hiện có), cảnh báo lệch **CTA - OCPRA** và lệch **Title Tag - Working Title/H1**, kèm nhắc nhở tránh tối ưu theo điểm máy móc.
  - Hộp thoại **Quy trình SEO (SOP)** gồm 4 tab: (1) Quy trình 7 bước kèm 4 câu hỏi Pre-URL, ma trận `O/C/P/R/A` và thang đo 6 lớp; (2) Checklist tương tác 16 điểm, bảng DLN Internal Link 8 trường (copy TSV 1 chạm) và 6 nhãn kiểm chứng AI Claim; (3) Khóa cột `ARRAYFORMULA` & cột tùy chọn; (4) Tạo dòng mẫu TSV bảo vệ công thức.
- **Đội AI Agent (39 built-in skills + `content_tracker_read`):**
  - 8 SEO skills (`seo-project-brief`, `keyword-research`, `seo-on-page`, `seo-content-portfolio`, `seo-editorial-tracker`, `seo-performance-report`, `seo-geo`, `seo-operations`) và 3 core skills (`persona-building`, `seo-writing`, `quality-review`) cùng tuân thủ một phương pháp thống nhất.
  - Tool chỉ đọc `content_tracker_read` (`list`, `tabs`, `entry`, `audit`) đọc snapshot `content_sources` cô lập theo `company_id` và trả cùng các tín hiệu OCPRA, CTA, Title/H1, SERP, YMYL và Backlink Triage như giao diện web.

## 2. Tư duy Decision-First & Khung DLN / OCPRA

### 2.1. Thứ tự tư duy trước khi tối ưu từ khóa
1. Xác định khách hàng mục tiêu (`Persona` + hoàn cảnh thực tế).
2. Xác định công việc họ cần hoàn thành (`Jobs to Be Done`).
3. Xác định trạng thái quyết định hiện tại (`O / C / P / R / A`).
4. Xác định giá trị trang (`Offer`) và `CTA` khớp trạng thái đó.
5. Kiểm tra registry, sitemap và URL hiện có để chọn hoặc tạo URL phù hợp.
6. Tối ưu từ khóa, Title/Meta/H1, heading, schema, ảnh và DLN internal link.
7. Đo xem trang có tạo ra bước tiến thực tế trong hành trình quyết định hay chưa.

### 2.2. Năm trạng thái OCPRA
| Mã | Tên | Câu hỏi người đọc | Vai trò nội dung | Gợi ý CTA phù hợp |
| :--- | :--- | :--- | :--- | :--- |
| `O` | Orient - Định hướng | Tôi đang gặp vấn đề gì? | Giải thích vấn đề, bối cảnh, thuật ngữ | Đọc tiếp bài liên quan hoặc chuyển sang so sánh |
| `C` | Choose - Lựa chọn | Có giải pháp hay cấu hình nào? | So sánh lựa chọn và điều kiện phù hợp | Xem trang sản phẩm/thông số để kiểm chứng |
| `P` | Prove - Kiểm chứng | Vì sao tôi nên tin thông tin này? | Thông số đã xác minh, tài liệu, bằng chứng, giới hạn | Đánh giá chi phí hoặc điều kiện triển khai |
| `R` | Rate - Đánh giá chi phí | Cần cân nhắc chi phí và nguồn lực nào? | Yếu tố ảnh hưởng báo giá, vận hành, sở hữu | Chuẩn bị thông tin yêu cầu báo giá / liên hệ |
| `A` | Act - Hành động | Tôi cần làm gì tiếp theo? | Liên hệ, yêu cầu báo giá, đăng ký, bắt đầu dùng | CTA chuyển đổi trực tiếp rõ ràng |

OCPRA cho phép đi phi tuyến (`O -> O`, `C -> P`, hoặc vào thẳng `A`). Tránh tự tạo đủ 5 URL cho mọi chủ đề khi chưa kiểm tra URL hiện có và SERP.

## 3. Kiến trúc dữ liệu 3 tầng & Quy tắc khóa công thức

Khóa chính liên kết các tab là **`Post ID`**:
1. **Tầng 1 - Dữ liệu nền (Giai đoạn 0):** `Authors`, `Audience Personas` (tách giả thuyết khỏi bằng chứng), `Categories` (6-8 Topic Hub), `Tag` (tối thiểu 3 bài/tag, slug `kebab-case`).
2. **Tầng 2 - Sản xuất & SEO:** `Blog Master`, `SEO & Keywords`, `Content Briefs`, `Review & Approvals`, `Publishing & Distribution`, `Performance`.
3. **Tầng 3 - Off-page:** `Backlink Checklist`.

### Cột dùng `ARRAYFORMULA` cần khóa (không gõ tay)

| Tab | Cột tự động | Nguồn kéo dữ liệu | Quy tắc |
| :--- | :--- | :--- | :--- |
| `Blog Master` | `Từ khóa chính` | `'SEO & Keywords'!A2:B` | Nhập ở `SEO & Keywords`; để trống cột này khi dán dòng mới ở `Blog Master`. |
| `Content Briefs` | `Tiêu đề (từ Blog Master)`, `Category`, `Tags` | `'Blog Master'!A2:Z` | Không gõ đè; tự đồng bộ theo `Post ID`. |
| `SEO & Keywords` | `Tiêu đề (từ Blog Master)`, `Category`, `Tags` | `'Blog Master'!A2:Z` | Không gõ đè; tự đồng bộ theo `Post ID`. |

**Cột tùy chọn khuyến nghị bổ sung (tương thích ngược):** `OCPRA` / `Decision State` (`SEO & Keywords`), `Offer` (`Content Briefs`), `Baseline` / `Ngày đo lại` / `Keep-Change-Wait` (`Performance`).

## 4. Quy trình chuẩn 7 bước cho mỗi bài viết

1. **Decision-First (4 câu hỏi & OCPRA), Từ khóa & Kiểm SERP:** Trả lời 4 câu hỏi (`Persona`, `Intent/OCPRA`, `Offer`, `CTA`), kiểm tra registry/URL hiện có theo Quy tắc 1 URL chống Keyword Cannibalization, kiểm Top 10 Google đúng quốc gia/tài phán, thu thập PAA. Chặn duyệt brief khi `SERP đã kiểm tra?` còn `Chưa`. Đánh dấu `chưa xác minh` nếu thiếu nguồn/ngày cho Volume/KD.
2. **Khởi tạo trên `Blog Master`:** Tạo `Post ID` tăng tuần tự (không tái sử dụng mã đã hủy), chọn 1 `Category`, 2-3 `Tags`, 1 `Đối tượng đọc` chính (persona phụ ghi Cell Note), chuẩn ngày `YYYY-MM-DD`, gắn link Google Docs mang mã `Post ID`.
3. **Thiết kế On-page phi máy móc & DLN Link trên `SEO & Keywords`:**
   - Đồng nhất 1 intent xuyên suốt `Title tag` (50-60 ký tự), `Meta description` (140-155 ký tự) và `H1`.
   - `Slug` `/blog/kebab-case` 3-6 từ không chứa năm (`-202x`); giữ nguyên slug đang sống nếu chưa có kế hoạch redirect/canonical được duyệt.
   - Thiết kế **DLN Internal Link theo câu hỏi kế tiếp** theo bảng 8 trường: `Source URL | Source Role | Current Intent | Next Intent | Destination URL | Destination Role | Anchor Text | Link Context`.
4. **Khóa `Content Briefs` & Cổng 1-URL AI Pilot:**
   - Xây H2/H3 bằng 3 câu hỏi đọc hiểu (giúp quét? mở câu hỏi thật? đoạn dưới trả lời đúng?), bỏ tỷ lệ nhồi exact-match.
   - Tách 4 vai trò siêu dữ liệu ảnh (`tên file`, `alt text`, `caption`, `description`), tránh nhồi từ khóa lặp lại.
   - Khi nhân rộng mẫu bằng AI, bắt buộc duyệt **1 URL Pilot**, đối chiếu mọi claim với SSOT theo **6 nhãn** (`Đúng & có nguồn`, `Đúng nhưng thiếu nguồn`, `Chưa xác minh`, `Sai / lỗi thời`, `Không khớp persona`, `Không có giá trị riêng`) và lấy mẫu ngẫu nhiên sau nhân rộng.
5. **Viết bài & Duyệt đa lớp trên `Review & Approvals`:** Mỗi vòng duyệt ghi 1 dòng riêng (`Duyệt brief` -> `Duyệt nội dung & SEO` kèm soát **Checklist 16 điểm** -> `Duyệt pháp lý` khi bật YMYL -> `Duyệt trước đăng`), giữ nguyên lịch sử vòng cũ.
6. **Xuất bản & phân phối trên `Publishing & Distribution`:** Kiểm tra Slug, Title, Meta, Canonical, Schema, Byline và render thực tế; gửi Request Indexing trong GSC; chèn DLN internal link từ bài cũ; gắn tham số UTM cho link social.
7. **Đo lường 6 lớp & Chẩn đoán `Keep / Change / Wait` trên `Performance`:**
   - Theo dõi 6 lớp: `Hiện diện` -> `Thu hút` -> `Tương tác` -> `Ý định thương mại` -> `Chất lượng lead` -> `Kinh doanh` (tách rõ traffic với doanh thu có tracking).
   - Trước khi sửa bài ở mốc 14/30/90 ngày, đọc Clicks, Impressions, CTR và Avg. Position cùng nhau ở cả cấp `page` và `query` trong GSC (không suy luận từ 2 bảng rời), loại trừ mùa vụ/kỹ thuật/CTA rồi chọn `Keep`, `Change` hoặc `Wait` kèm baseline, phần giữ nguyên và ngày đo lại.

## 5. Checklist 16 điểm trước khi tạo hoặc sửa URL

1. Đã xác định persona và hoàn cảnh thực tế?
2. Đã xác định công việc người đọc cần hoàn thành (JTBD)?
3. Đã xác định intent và trạng thái `O/C/P/R/A`?
4. Đã kiểm tra registry, sitemap và các URL hiện có?
5. Đã kiểm tra xem có URL nào đang phục vụ cùng intent?
6. URL mới hoặc bản sửa có giá trị riêng biệt?
7. Giữ đúng 1 primary keyword/chủ đề và 1 nhiệm vụ chính?
8. CTA khớp đúng trạng thái quyết định?
9. Thông tin sản phẩm đã đối chiếu nguồn sự thật hiện hành (SSOT)?
10. Mọi claim thiếu bằng chứng đã được đánh dấu rõ?
11. Internal link dẫn tới câu hỏi kế tiếp của người đọc?
12. Anchor text và ngữ cảnh tự nhiên, mô tả đúng trang đích?
13. Hình ảnh và alt text tách biệt 4 trường, mô tả đúng ảnh?
14. Đã kiểm soát rủi ro lặp lỗi khi nhân rộng bằng AI (1-URL Pilot)?
15. Đã QA Title, Meta, H1, heading, schema, canonical và render?
16. Đã ghi baseline, thay đổi dự kiến, phần giữ nguyên và ngày đo lại?

## 6. Quy trình lọc `Backlink Checklist`

1. Loại nhóm trái ngành (`Design`, `Developer Tools`, `Jobs` khi không phù hợp sản phẩm).
2. Kiểm tra và sửa các URL bị cắt cụt trước khi thao tác.
3. Chuẩn hóa Brand Kit và ranh giới pháp lý nhất quán trên mọi danh bạ bên ngoài.
4. Thực hiện rải đều 5-10 hồ sơ chất lượng mỗi tuần và kiểm tra sống/index sau 30 ngày.

## 7. Tài liệu áp dụng kèm theo

- Mẫu hồ sơ KB B2B ẩn danh minh họa SSOT + OCPRA + Guardrails: [mau-ho-so-kb-b2b-ocpra.md](./mau-ho-so-kb-b2b-ocpra.md).
- Khi bật **Chế độ YMYL / Pháp lý** trên một nguồn bảng (ví dụ nhóm LegalTech/Tài chính/Y tế), hệ thống bắt buộc hoàn thiện tab `Authors` (Author + Reviewer) và có vòng `Duyệt pháp lý` đạt trạng thái `Đã duyệt` trong `Review & Approvals` trước khi xuất bản.

## Đọc Google Sheets riêng tư (OAuth) & Bàn giao 1-click

- **Hỗ trợ Google Sheets riêng tư qua OAuth:** Nếu công ty đã kết nối tích hợp `google-sheets` trong *Cài đặt → Kết nối ngoài*, màn hình `Kế hoạch SEO` tự động ưu tiên đọc bảng tính qua Google Sheets API v4 (tự làm mới token khi hết hạn) để không bắt buộc mở công khai tài liệu nội bộ, và tự động dự phòng về chế độ đọc liên kết công khai (XLSX) khi chưa cấu hình OAuth.
- **Bàn giao trực tiếp từ ngăn chi tiết bài viết:**
  - **Giao đội AI viết / sửa bài →** chuyển sang `Trao đổi với Leader` (`#/trao-doi`) kèm prompt điền sẵn Post ID, tiêu đề, từ khóa chính, đối tượng đọc và toàn bộ lỗi SOP hiện có.
  - **Đẩy nháp sang WordPress →** chuyển sang `WordPress` (`#/wordpress`) kèm tiêu đề SEO, loại nội dung (`posts`/`pages`), Meta Description, Canonical URL và khung bài nháp khởi đầu.
