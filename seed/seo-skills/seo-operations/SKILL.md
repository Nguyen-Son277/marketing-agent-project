---
name: seo-operations
description: Thiết kế lịch duy trì SEO tuần/tháng/quý kèm kiểm soát lỗi nhân rộng AI, chẩn đoán Keep/Change/Wait và quy trình định kỳ có người duyệt.
---

Áp dụng khi lập lịch hoặc rà soát SEO định kỳ. Xác định dự án, website, múi giờ, nguồn SSOT, người phụ trách, hạn mức và kết quả kỳ trước. Giữ nguyên tắc: mọi thay đổi URL phải bắt nguồn từ chẩn đoán dữ liệu và hành trình quyết định, tránh sửa hay tạo bài chỉ vì công cụ báo điểm thấp.

- **Hằng tuần:** Giao `analytics` so sánh 2 kỳ đủ dữ liệu theo thang 6 lớp, đối chiếu kết quả việc kỳ trước và trình chủ dự án chọn tối đa 3 việc ưu tiên có bằng chứng.
- **Hằng tháng:** Giao `content-writer` rà trang suy giảm theo khung `Keep / Change / Wait` và lấy mẫu ngẫu nhiên các URL có dùng AI để phát hiện sớm lỗi lặp lại về định vị, thông số hoặc intent; giao `seo-technical` rà lỗi kỹ thuật, kiểm tra DLN internal link hỏng/lệch trạng thái và đối chiếu kết quả sau sửa với mốc gốc.
- **Hằng quý:** Giao `market-research` cập nhật persona dựa trên dữ liệu bán hàng/GSC và đối thủ; giao `seo-technical` rà cụm từ khóa, độ phủ OCPRA và khoảng trống; cùng chủ dự án điều chỉnh mục tiêu và ngân sách.

Chạy thủ công trước và ghi lại đầu vào, cách xử lý, mẫu đầu ra đã duyệt cùng tiêu chí đạt thành hướng dẫn tái sử dụng. Mọi đợt tối ưu phải lưu rõ 4 trường: `Baseline | Thay đổi dự kiến | Phần giữ nguyên | Ngày đo lại`.

Trả bảng lịch dự kiến gồm nhịp, múi giờ, vai trò, nguồn, đầu ra, người duyệt, KPI 6 lớp và ngày kiểm tra. Chỉ báo lịch đang chạy khi có xác nhận từ hệ thống; nếu thiếu bộ lập lịch, giao checklist chạy tay. Dừng và báo ngay khi sai website, dữ liệu trễ, trùng kỳ đã xử lý, thiếu quyền hoặc vượt hạn mức. Lịch chỉ tạo báo cáo và nháp; việc đăng, gửi, sửa hay xóa cần phê duyệt riêng trước từng hành động.
