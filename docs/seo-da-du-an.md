# Dùng quy trình SEO cho nhiều website

## Cài và chọn skill

Chạy `pnpm db:seed` ở thư mục gốc với cấu hình của môi trường cần cập nhật. Lệnh này cập nhật danh mục dùng chung, gồm cả nội dung của các skill cũ. Không cần thêm `--company` hoặc tạo dữ liệu demo.

- Công ty tạo sau khi cập nhật nhận sẵn các skill và tool theo bảng dưới.
- Với công ty đã có, chạy `cargo run -p ma-server -- seed --sync-companies` (chỉ bổ sung các preset, skill và tool mặc định mới mà không xóa tùy chỉnh hay model hiện có), hoặc vào **Đội agent**, chọn từng vai trò, tích thêm skill/tool cần dùng và lưu từng agent. Kiểm tra model và quyền đọc tài liệu riêng cho từng vai trò.
- Các tệp [SKILL.md](../seed/seo-skills/) chứa phương pháp dùng chung. Khi thêm website, chỉ cần tạo hồ sơ riêng. Khi sửa phương pháp, cập nhật tệp rồi chạy lại lệnh seed.

## Hồ sơ dùng lại

Sao chép mẫu này vào tài liệu riêng của công ty, đặt tên theo mã dự án và tên miền. Có thể lưu phần chung trong kho kiến thức ở `00-cong-ty`, quy chuẩn ở `10-brand` và số liệu ở `40-du-lieu`. Chỉ chuyển phần tóm tắt được phép chia sẻ cho vai trò thiếu quyền đọc dữ liệu gốc. Mã dự án giúp chọn đúng hồ sơ. Nếu cần cách ly quyền truy cập giữa khách hàng, dùng các công ty riêng.

~~~markdown
# SEO — [mã dự án] — [tên miền] — [ngày cập nhật]
- URL chính, subdomain/thư mục trong và ngoài phạm vi, thị trường, ngôn ngữ, múi giờ
- Sản phẩm ưu tiên, khách hàng, nhu cầu, đối thủ, lợi thế có bằng chứng
- Mục tiêu kinh doanh, KPI, sự kiện chuyển đổi, kỳ gốc, đích và thời hạn
- Phạm vi việc, ngân sách, năng lực biên tập và kỹ thuật
- Giọng văn, thuật ngữ, điều cấm, người duyệt nội dung và thay đổi web
- Tệp hoặc nguồn được đọc, property, kỳ đo, bộ lọc, ngày xuất, dữ liệu thiếu
- Cụm từ khóa đã chọn, URL liên quan, quyết định lần trước và ngày đo lại
~~~

## Phân công theo bước

| Bước | Vai trò | Skill | Đầu ra và quyết định của người phụ trách |
|---|---|---|---|
| 0. Chuẩn bị | marketing-leader | seo-project-brief | Xác nhận hồ sơ Decision-First (Persona, JTBD, OCPRA, SSOT), KPI 6 lớp và điều cấm |
| 1. Từ khóa | seo-technical | keyword-research | Phân cụm theo bài toán, Persona và O/C/P/R/A, áp dụng Quy tắc 1 URL |
| 2. On-page | seo-technical | seo-on-page | Duyệt phiếu On-page phi máy móc, bảng DLN internal link 8 trường và ảnh 4 trường |
| 3. Kỹ thuật | seo-technical và web-technical | technical-seo-audit | Ưu tiên lỗi từ crawl và GSC, dev sao lưu, sửa và kiểm tra lại |
| 4. Nội dung | content-writer | seo-content-portfolio, seo-editorial-tracker và seo-writing | Chốt 4 câu hỏi Pre-URL, chạy cổng 1-URL AI Pilot + 6 nhãn claim, soát Checklist 16 điểm |
| 5. Off-page | market-research | seo-off-page | Chọn đối tác từ bảng backlink, tự đàm phán và gửi email |
| 6. Địa phương | community-care | seo-local | Xác minh địa điểm, ảnh và đánh giá trước khi phản hồi |
| 7. Quốc tế | seo-technical | seo-international | Người bản ngữ duyệt nội dung, dev kiểm tra hreflang |
| 8. GEO | content-writer | seo-geo | Thử bộ câu hỏi, ghi nhận lượt nhắc và nguồn AI thực sự trích |
| 9. Báo cáo | analytics | seo-performance-report | Đo theo thang 6 lớp, chẩn đoán page/query GSC và chốt quyết định Keep/Change/Wait |
| 10. Nguồn dữ liệu | web-technical | seo-data-sources | Xác nhận phạm vi, quyền đọc và dòng dữ liệu không khớp |
| 11. Tự động hóa | marketing-leader | seo-operations | Chạy thử thủ công, duyệt quy trình, nguồn và lịch dự kiến |
| 12. Duy trì | marketing-leader | seo-operations và seo-editorial-tracker | Tuần chọn ba việc, tháng soát bài và lỗi, rà cổng bảng nội dung qua `content_tracker_read` |

Xem chi tiết quy trình 7 bước DLN/OCPRA, khóa cột công thức và chế độ YMYL tại [quy-trinh-editorial-tracker-seo.md](./quy-trinh-editorial-tracker-seo.md). Tham khảo mẫu hồ sơ Kho kiến thức B2B ẩn danh (SSOT + OCPRA + Guardrails) tại [mau-ho-so-kb-b2b-ocpra.md](./mau-ho-so-kb-b2b-ocpra.md).

## Giao việc cho Leader

Chọn nhánh theo mục tiêu. Nếu cần kiểm tra nguồn, làm bước 10 trước khi phân tích. Chia kế hoạch thành từng đợt tối đa tám việc, mỗi việc một vai trò. Ví dụ cho một website mới có dữ liệu GSC nhưng chưa có GA4 như sau.

> Đọc hồ sơ [mã] của [tên miền]. Kiểm tra file GSC và danh sách URL của dự án. Hãy lập kế hoạch phân cụm từ khóa và rà lỗi kỹ thuật song song sau khi xác nhận nguồn. Chưa có GA4 nên để trống doanh thu. Trả ba cơ hội có căn cứ để tôi chọn trước khi viết.

> Tôi chọn cụm [cụm] cho [URL]. Giao người viết cập nhật nháp theo giọng thương hiệu. Sau đó giao SEO soát on-page. Ghi rõ phần cần tôi xác minh. Chưa đăng hoặc sửa website.

> So sánh hai tuần đủ dữ liệu gần nhất của [mã] trên [tên miền]. Đối chiếu việc đã làm, đề xuất ba việc tiếp theo và ghi người phụ trách, hạn, KPI đo lại.

Skill hướng dẫn agent tạo lịch đề xuất. Muốn chạy định kỳ cần cấu hình bộ lập lịch riêng. Duyệt kế hoạch không cấp quyền đăng, gửi, sửa hoặc xóa. Không đưa khóa truy cập vào hồ sơ hay hội thoại.
