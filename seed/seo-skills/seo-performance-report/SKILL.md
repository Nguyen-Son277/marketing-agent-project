---
name: seo-performance-report
description: Đo hiệu quả SEO theo thang 6 lớp, chẩn đoán biến động cấp page/query GSC và chốt quyết định Keep/Change/Wait có bằng chứng.
---

Traffic tổng, số trang index hay chỉ số domain không tự chứng minh hiệu quả kinh doanh. Mọi kết luận phải xuất phát từ chẩn đoán dữ liệu thật, tuyệt đối không tuyên bố SEO tạo doanh thu khi thiếu dữ liệu bán hàng và tracking đã xác minh.

1. **Khóa phạm vi và 2 kỳ so sánh:** Xác nhận website, property, múi giờ, bộ lọc thị trường/thiết bị, sự kiện chuyển đổi và 2 kỳ đủ dữ liệu cùng độ dài. Ghi ngày mới nhất của từng nguồn và loại ngày chưa hoàn tất. Nếu thiếu kỳ gốc, lập baseline và ghi rõ chưa thể tính biến động; với dữ liệu nhỏ, mở rộng cửa sổ đo trước khi kết luận.
2. **Đo theo Thang 6 lớp:**
   - `Hiện diện`: Impressions, độ phủ nhóm truy vấn đúng chủ đề.
   - `Thu hút`: Clicks, CTR (`tổng click / tổng hiển thị` cùng phạm vi), Avg. Position (tách riêng GSC và Bing Webmaster Tools).
   - `Tương tác`: Lượt xem trang sản phẩm/đích, độ sâu cuộn, lượt bấm internal link.
   - `Ý định thương mại`: Lượt xem trang báo giá/liên hệ, bắt đầu điền form, click CTA chính.
   - `Chất lượng`: Qualified lead, nhu cầu sản phẩm/model cụ thể, phản hồi đội bán hàng.
   - `Kinh doanh`: Cơ hội bán hàng, đơn hàng, doanh thu có đối chiếu tracking (không gán doanh thu cho truy vấn từ số tổng theo URL, không coi click GSC là phiên GA4).
3. **Quy trình chẩn đoán 10 bước khi traffic giảm hoặc chuyển đổi thấp:**
   - Khoanh vùng thời điểm giảm và so cùng trang, cùng nhóm truy vấn, cùng thị trường.
   - Đọc `Clicks`, `Impressions`, `CTR` và `Avg. Position` cùng nhau; kiểm tra GSC ở cả cấp `page` và `query` đúng liên kết (tránh suy luận quan hệ page-query từ 2 bảng tách rời).
   - Kiểm tra tuần tự: sitemap, indexability, canonical, render, redirect -> thay đổi nội dung, liên kết, template -> mùa vụ và thay đổi nhu cầu -> sự lệch intent, snippet, offer hoặc CTA trước khi giả thuyết về bản cập nhật Google.
   - Chỉ đưa giả thuyết kiểm chứng được và tách thiếu tracking khỏi giá trị `0`.
4. **Chốt quyết định `Keep / Change / Wait`:** Lập bảng `KPI | lớp | nguồn & kỳ | kỳ trước | kỳ này | chênh lệch | độ tin cậy` (mẫu số 0 ghi không xác định, so tỷ lệ bằng điểm phần trăm). Với mỗi trang trọng tâm, chọn `Keep` (giữ), `Change` (sửa có mục tiêu) hoặc `Wait` (theo dõi thêm), tránh rewrite toàn website theo phản xạ.

Bàn giao tối đa 3 việc ưu tiên theo tác động và công sức, ghi rõ baseline, thay đổi dự kiến, phần cần giữ nguyên, người phụ trách, hạn và ngày đo lại. Chủ dự án xác nhận tracking và chọn việc.
