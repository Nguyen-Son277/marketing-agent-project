---
name: seo-editorial-tracker
description: Vận hành bảng theo dõi biên tập đa tab chuẩn SEO 7 bước theo khung Decision-First (DLN/OCPRA), bảo vệ cột công thức, kiểm cổng SERP/AI Pilot/YMYL và lọc Backlink Checklist.
---

Áp dụng khi rà soát, lập kế hoạch hoặc chuẩn bị dữ liệu điền vào bảng theo dõi nội dung (Google Sheets) của một website. Luôn gọi `content_tracker_read` (`list`, `audit`, `entry`, `tabs`) để đọc snapshot thật trước khi nhận xét hoặc đề xuất dòng mới. Đánh dấu `chưa xác minh` nếu `volume`, `KD`, `trend`, `ranking` thiếu nguồn/công cụ/ngày kiểm; tránh tạo hay sửa URL chỉ vì điểm công cụ thấp.

## Giai đoạn 0 - Dữ liệu nền & Khóa công thức
- Xác nhận SSOT công ty cùng 4 tab nền: `Authors` (bắt buộc đủ tác giả & người rà soát chuyên môn/pháp lý khi nguồn bật `ymyl`), `Audience Personas` (tách giả thuyết khỏi bằng chứng, 1 persona chính/bài), `Categories` (6-8 Topic Hub), `Tag` (tối thiểu 3 bài/tag, `kebab-case`).
- Tạo `Post ID` tuần tự (không tái sử dụng mã đã hủy) ở `Blog Master` trước rồi mới tạo dòng ở các tab con.
- Tuyệt đối không ghi đè cột `ARRAYFORMULA` (`Blog Master!Từ khóa chính` kéo từ `SEO & Keywords`; `Tiêu đề / Category / Tags` ở `Content Briefs` và `SEO & Keywords` kéo từ `Blog Master`).
- Dùng đúng giá trị dropdown (`Category`, `Tags`, `Đối tượng đọc`, `Post ID`) và chuẩn ngày `YYYY-MM-DD`.

## Quy trình 7 bước theo khung Decision-First (DLN / OCPRA)
1. **Quyết định trước từ khóa & SERP:** Trả lời 4 câu hỏi (`Persona + JTBD`, `Intent + O/C/P/R/A`, `Offer`, `CTA khớp trạng thái`), kiểm URL hiện có và trùng `Từ khóa chính` theo Quy tắc 1 URL, kiểm Top 10 Google đúng quốc gia/tài phán và PAA. Chặn duyệt brief khi `SERP đã kiểm tra?` còn `Chưa`.
2. **Khởi tạo `Blog Master`:** Điền `Post ID`, tiêu đề làm việc, 1 `Category`, 2-3 `Tags`, 1 persona chính (phụ ghi note), giai đoạn 7 bước, phụ trách, ngày dự kiến và link bản nháp gắn mã `Post ID`.
3. **On-page phi máy móc trên `SEO & Keywords`:** Điền `Từ khóa chính`, 3-6 từ khóa phụ, `Search intent` (và `OCPRA` nếu có), đồng nhất 1 intent cho `Title tag` (50-60 ký tự), `Meta description` (140-155 ký tự) và `H1`; `Slug` `kebab-case` 3-6 từ tránh gắn năm (giữ slug cũ đang sống nếu chưa duyệt redirect); DLN `Internal links` theo câu hỏi kế tiếp (8 trường: `Source URL | Source Role | Current Intent | Next Intent | Destination URL | Destination Role | Anchor Text | Link Context`); ghi `Tool | Vol | KD | Top 3 SERP | Schema`.
4. **`Content Briefs` & Cổng AI Pilot:** Dựng H2/H3 theo 3 câu hỏi đọc hiểu (bỏ tỷ lệ exact-match), ghi rõ ví dụ giả định, phạm vi, guardrails theo SSOT, `CTA` khớp `O/C/P/R/A`, ảnh tách 4 trường. Trước khi nhân rộng mẫu AI, bắt buộc duyệt 1 URL Pilot và phân loại claim theo 6 nhãn (`Đúng & có nguồn`, `Đúng nhưng thiếu nguồn`, `Chưa xác minh`, `Sai / lỗi thời`, `Không khớp persona`, `Không có giá trị riêng`).
5. **Duyệt đa lớp (`Review & Approvals`):** Ghi 1 dòng cho từng vòng (`Duyệt brief` -> `Duyệt nội dung & SEO` kèm Checklist 16 điểm -> `Duyệt pháp lý` khi bật `ymyl` -> `Duyệt trước đăng`), giữ lịch sử cũ.
6. **Xuất bản (`Publishing & Distribution`):** Soát Slug, Title, Meta, Canonical, Schema, Byline, render thực tế; Request Indexing trên GSC; chèn DLN internal link từ bài cũ; gắn UTM cho link social.
7. **Đo 6 lớp & `Keep / Change / Wait` (`Performance`):** Ghi mốc 14/30/90 ngày theo 6 lớp (Hiện diện -> Kinh doanh). Đọc GSC cấp page và query cùng nhau, loại trừ mùa vụ/kỹ thuật/CTA rồi chốt `Keep`, `Change` hoặc `Wait` kèm baseline, phần giữ nguyên và ngày đo lại.

## Lọc `Backlink Checklist` & Đầu ra
Loại nhóm trái ngành (`Design`, `Developer Tools`, `Jobs` khi không phù hợp), sửa URL cắt cụt, giữ Brand Kit nhất quán và rải đều 5-10 hồ sơ/tuần. Bàn giao blocker theo bước, bảng đề xuất đúng cột và khối TSV bỏ trống cột công thức.
