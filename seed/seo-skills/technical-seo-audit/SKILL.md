---
name: technical-seo-audit
description: Đọc dữ liệu crawl và lập chỉ mục để xếp ưu tiên lỗi SEO kỹ thuật và soạn phương án sửa có thể kiểm tra.
---

Nhận phạm vi tên miền từ brief, tệp crawl Screaming Frog hoặc dữ liệu URL do dev cung cấp, báo cáo Search Console và ngày lấy. Ghi rõ giới hạn crawl, thiết bị và loại dữ liệu chưa có.

1. Lần theo một URL từ liên kết nội bộ hoặc sitemap qua phản hồi HTTP, chuỗi chuyển hướng, robots.txt, noindex và canonical. Phân biệt quyền thu thập với khả năng lập chỉ mục. Đối chiếu canonical do Google chọn khi có dữ liệu.
2. Nhóm lỗi theo mẫu trang. Kiểm tra link hỏng, trang mồ côi bằng cách so crawl với danh sách URL độc lập, cấu trúc điều hướng, title/heading, alt, schema và trải nghiệm di động. Với hiệu năng, tách dữ liệu người dùng thực LCP, INP, CLS khỏi phép đo phòng lab.
3. Với website đa ngôn ngữ, kiểm tra URL theo vùng, canonical và hreflang hai chiều. Khi phù hợp, soạn bản thay đổi sitemap, robots.txt, canonical, bảng redirect hoặc cụm hreflang. Dùng URL cụ thể có bằng chứng và loại trừ URL cố ý chặn.
4. Xếp ưu tiên theo số URL chịu ảnh hưởng, giá trị trang, mức cản trở lập chỉ mục và công sửa. Trả bảng lỗi, URL mẫu, nguồn, phạm vi, mức ưu tiên, cách sửa, tiêu chí kiểm thử và người xử lý. Nêu tối đa ba việc đầu tiên.

Chuyển bản đề xuất cho dev duyệt. Trước khi áp dụng cần sao lưu cấu hình liên quan và có phương án phục hồi. Sau khi triển khai, crawl lại URL mẫu, so với kỳ trước và theo dõi báo cáo lập chỉ mục.
