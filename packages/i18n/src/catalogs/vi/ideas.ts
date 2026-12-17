/**
 * Namespace `ideas` (và khóa điều hướng `nav.ideas`) cho catalog tiếng Việt.
 */
export const vi_ideas = {
  'nav.ideas': 'Kho Ý tưởng',

  'ideas.title': 'Kho Ý tưởng Tăng trưởng',
  'ideas.subtitle':
    'AI tổng hợp dữ liệu thật từ Kho tri thức, Email khách hàng, Search Console, Kế hoạch SEO và Đối thủ để gợi ý ý tưởng nội dung, sản phẩm/offer và kênh tăng trưởng.',
  'ideas.generateButton': '✨ AI gợi ý ý tưởng mới',
  'ideas.addManualButton': '+ Thêm ý tưởng thủ công',
  'ideas.loading': 'Đang tải danh sách ý tưởng…',
  'ideas.emptyTitle': 'Chưa có ý tưởng nào trong kho.',
  'ideas.emptyHint':
    'Bấm "✨ AI gợi ý ý tưởng mới" để đội AI tự quét Kho tri thức, Email khách hàng và Search Console rồi đề xuất ý tưởng có bằng chứng thật.',
  'ideas.emptyFiltered': 'Không tìm thấy ý tưởng nào khớp bộ lọc hiện tại.',

  /* ------------------------------------------------------------- danh mục */
  'ideas.category.all': 'Tất cả nhóm',
  'ideas.category.content': 'Ý tưởng nội dung',
  'ideas.category.product_offer': 'Sản phẩm / Dịch vụ / Offer',
  'ideas.category.growth_channel': 'Kênh & Tăng trưởng khác',

  /* ----------------------------------------------------------- trạng thái */
  'ideas.status.all': 'Tất cả trạng thái',
  'ideas.status.new': 'Mới',
  'ideas.status.approved': 'Đã duyệt',
  'ideas.status.in_progress': 'Đang triển khai',
  'ideas.status.done': 'Hoàn tất',
  'ideas.status.archived': 'Lưu trữ',

  /* --------------------------------------------------------- mức đánh giá */
  'ideas.level.all': 'Mọi mức tác động',
  'ideas.level.high': 'Cao',
  'ideas.level.medium': 'Trung bình',
  'ideas.level.low': 'Thấp',
  'ideas.impactLabel': 'Tác động: {{level}}',
  'ideas.effortLabel': 'Độ khó: {{level}}',

  /* ---------------------------------------------------------- thống kê & lọc */
  'ideas.stat.total': 'Tổng ý tưởng',
  'ideas.stat.content': 'Nội dung',
  'ideas.stat.productOffer': 'Sản phẩm / Offer',
  'ideas.stat.growthChannel': 'Kênh & Tăng trưởng',
  'ideas.stat.approved': 'Đã duyệt',
  'ideas.searchPlaceholder': 'Tìm theo tiêu đề, lý do, nguồn dữ liệu…',
  'ideas.filterCategory': 'Lọc theo nhóm ý tưởng',
  'ideas.filterStatus': 'Lọc theo trạng thái',
  'ideas.filterImpact': 'Lọc theo mức tác động',
  'ideas.clearFilters': 'Xoá bộ lọc',
  'ideas.loadMore': 'Tải thêm ({{shown}}/{{total}})',

  /* ------------------------------------------------------------- thẻ ý tưởng */
  'ideas.card.rationale': 'Lý do từ dữ liệu thật',
  'ideas.card.evidence': 'Nguồn bằng chứng',
  'ideas.card.audience': 'Khách hàng mục tiêu',
  'ideas.card.firstStep': 'Bước triển khai đầu tiên',
  'ideas.card.generatedBy': 'Đề xuất bởi {{role}}',
  'ideas.card.toCampaign': '🎯 Chuyển thành kế hoạch với Leader',
  'ideas.card.brainstormDeep': '💬 Brainstorm sâu thêm',
  'ideas.card.quickDispatch': '🏢 Giao nhanh chuyên môn',
  'ideas.card.approve': '✅ Duyệt',
  'ideas.card.edit': '✏️ Sửa',
  'ideas.card.delete': '🗑️ Xoá',
  'ideas.card.markDone': 'Đánh dấu hoàn tất',
  'ideas.card.archive': 'Lưu trữ',

  /* ------------------------------------------------------- hộp thoại tạo AI */
  'ideas.generate.title': 'AI gợi ý ý tưởng tăng trưởng mới',
  'ideas.generate.description':
    'Agent Nghiên cứu thị trường (hoặc Leader) sẽ đọc Kho tri thức, Email khách hàng, Search Console và Kế hoạch SEO để đề xuất ý tưởng có bằng chứng thật.',
  'ideas.generate.focusLabel': 'Trọng tâm / Chủ đề ưu tiên (tuỳ chọn)',
  'ideas.generate.focusPlaceholder':
    'Ví dụ: Tăng lead cho gói dịch vụ doanh nghiệp SME, khai thác câu hỏi khách hàng trong email, cải thiện chuyển đổi trang báo giá…',
  'ideas.generate.categoryLabel': 'Nhóm ý tưởng muốn gợi ý',
  'ideas.generate.countLabel': 'Số lượng ý tưởng',
  'ideas.generate.countOption': '{{count}} ý tưởng',
  'ideas.generate.submit': '✨ Bắt đầu quét & gợi ý',
  'ideas.generate.running': 'Agent đang đọc dữ liệu thật & tổng hợp ý tưởng…',
  'ideas.generate.success': 'Đã tạo {{count}} ý tưởng mới bởi {{role}} (chi phí {{cost}}).',
  'ideas.generate.error': 'Không thể tạo ý tưởng bằng AI.',

  /* ---------------------------------------------------- hộp thoại thêm / sửa */
  'ideas.form.createTitle': 'Thêm ý tưởng mới',
  'ideas.form.editTitle': 'Chỉnh sửa ý tưởng',
  'ideas.form.titleLabel': 'Tiêu đề ý tưởng',
  'ideas.form.titlePlaceholder': 'Ví dụ: Ra mắt gói Onboarding 7 ngày trọn gói cho SME',
  'ideas.form.categoryLabel': 'Nhóm ý tưởng',
  'ideas.form.statusLabel': 'Trạng thái',
  'ideas.form.impactLabel': 'Tác động dự kiến',
  'ideas.form.effortLabel': 'Độ khó triển khai',
  'ideas.form.summaryLabel': 'Tóm tắt ý tưởng',
  'ideas.form.summaryPlaceholder': 'Mô tả ngắn gọn ý tưởng này làm gì và mang lại giá trị gì.',
  'ideas.form.rationaleLabel': 'Lý do & bằng chứng thật',
  'ideas.form.rationalePlaceholder': 'Xuất phát từ tài liệu KB, email khách hàng, truy vấn GSC hay khoảng trống đối thủ nào?',
  'ideas.form.evidenceLabel': 'Nguồn bằng chứng (mỗi dòng một nguồn)',
  'ideas.form.evidencePlaceholder': '00-cong-ty/company.md\nGSC: từ khoá ...\nEmail: phản hồi khách hàng ...',
  'ideas.form.audienceLabel': 'Khách hàng mục tiêu',
  'ideas.form.audiencePlaceholder': 'Ví dụ: Chủ doanh nghiệp bán lẻ 10-50 nhân sự',
  'ideas.form.firstStepLabel': 'Bước triển khai đầu tiên',
  'ideas.form.firstStepPlaceholder': 'Ví dụ: Dựng dàn ý 3 bài so sánh giá và gửi team duyệt',
  'ideas.form.briefLabel': 'Bản nháp Brief cho Leader (tuỳ chọn)',
  'ideas.form.briefPlaceholder': 'Mục tiêu, KPI, phạm vi, thời hạn, ngân sách, ràng buộc…',
  'ideas.form.created': 'Đã lưu ý tưởng mới vào Kho Ý tưởng.',
  'ideas.form.updated': 'Đã cập nhật ý tưởng.',
  'ideas.form.errorSave': 'Không lưu được ý tưởng.',

  /* ---------------------------------------------------- giao nhanh chuyên môn */
  'ideas.dispatch.title': 'Giao nhanh cho Agent chuyên môn',
  'ideas.dispatch.description':
    'Tạo và chạy ngay một đầu việc chuyên môn từ ý tưởng này trong Văn phòng AI mà không cần lập chiến dịch đầy đủ.',
  'ideas.dispatch.roleLabel': 'Chọn chuyên môn thực hiện',
  'ideas.dispatch.taskTitleLabel': 'Tên công việc',
  'ideas.dispatch.briefLabel': 'Mô tả & yêu cầu đầu ra',
  'ideas.dispatch.submit': '🚀 Giao việc ngay',
  'ideas.dispatch.success': 'Đã giao việc cho {{role}}. Mở Công việc hoặc Văn phòng AI để theo dõi.',
  'ideas.dispatch.error': 'Không giao được công việc cho chuyên môn.',

  /* ---------------------------------------------------------- xoá & quyền */
  'ideas.delete.title': 'Xoá ý tưởng',
  'ideas.delete.confirm': 'Bạn có chắc chắn muốn xoá ý tưởng “{{title}}”? Thao tác này không thể hoàn tác.',
  'ideas.delete.success': 'Đã xoá ý tưởng.',
  'ideas.delete.error': 'Không xoá được ý tưởng.',
  'ideas.loadError': 'Không tải được Kho Ý tưởng.',
  'ideas.readOnlyHint': 'Vai trò hiện tại của bạn chỉ có quyền xem Kho Ý tưởng.',
  'ideas.handoffCampaignTitle': 'Chuyển ý tưởng thành chiến dịch với Leader:',
  'ideas.handoffBrainstormTitle': 'Hãy cùng tôi brainstorm sâu hơn về ý tưởng này (kiểm tra thêm dữ liệu thật và đề xuất góc triển khai khả thi nhất):',
} as const
