/**
 * Namespace `emailInbox` cho catalog tiếng Việt — Hộp thư IMAP phản hồi khách hàng & phân tích AI.
 */
export const vi_emailInbox = {
  'nav.emailInbox': 'Hộp thư email',

  'emailInbox.title': 'Hộp thư phản hồi khách hàng (IMAP)',
  'emailInbox.subtitle':
    'Đồng bộ an toàn email phản hồi từ hộp thư IMAP ở chế độ chỉ-đọc, phân tích cảm xúc & ý định bằng AI, và soạn trả lời gửi qua SMTP khi bạn xác nhận.',

  'emailInbox.status.imapConnected': 'IMAP đã kết nối',
  'emailInbox.status.imapDisconnected': 'Chưa kết nối IMAP',
  'emailInbox.status.smtpConnected': 'SMTP sẵn sàng gửi',
  'emailInbox.status.smtpDisconnected': 'Chưa cấu hình SMTP',
  'emailInbox.status.lastSynced': 'Đồng bộ gần nhất: {{time}}',
  'emailInbox.status.neverSynced': 'Chưa đồng bộ lần nào',

  'emailInbox.kpi.total': 'Tổng thư đã đồng bộ',
  'emailInbox.kpi.unread': 'Chưa đọc',
  'emailInbox.kpi.new': 'Mới chờ xử lý',
  'emailInbox.kpi.highPriority': 'Ưu tiên cao',
  'emailInbox.kpi.replied': 'Đã trả lời',

  'emailInbox.actions.sync': 'Đồng bộ ngay',
  'emailInbox.actions.syncing': 'Đang đồng bộ…',
  'emailInbox.actions.openSettings': 'Cấu hình IMAP / SMTP →',
  'emailInbox.actions.analyze': 'Phân tích bằng AI',
  'emailInbox.actions.analyzing': 'Đang phân tích…',
  'emailInbox.actions.reanalyze': 'Phân tích lại',
  'emailInbox.actions.markRead': 'Đánh dấu đã đọc',
  'emailInbox.actions.markUnread': 'Đánh dấu chưa đọc',
  'emailInbox.actions.markReviewed': 'Đánh dấu đã xem xét',
  'emailInbox.actions.archive': 'Lưu trữ',
  'emailInbox.actions.restoreNew': 'Chuyển lại Mới',
  'emailInbox.actions.handoffLeader': 'Đưa sang Leader',
  'emailInbox.actions.dispatchCare': 'Giao Chăm sóc KH',
  'emailInbox.actions.dispatchCrm': 'Giao Email & CRM',
  'emailInbox.actions.dispatched': 'Đã giao việc phân tích/phản hồi cho {{role}} trong Văn phòng AI.',
  'emailInbox.actions.sendReply': 'Gửi phản hồi qua SMTP',
  'emailInbox.actions.sendingReply': 'Đang gửi…',
  'emailInbox.actions.useSuggestedReply': 'Chèn gợi ý AI',
  'emailInbox.actions.copyDraft': 'Sao chép nháp',

  'emailInbox.sync.done': 'Đã đồng bộ xong: {{count}} email mới.',
  'emailInbox.sync.partialError': 'Đồng bộ hoàn tất ({{count}} thư mới) nhưng có lỗi: {{error}}',

  'emailInbox.filter.searchPlaceholder': 'Tìm người gửi, email, tiêu đề, nội dung…',
  'emailInbox.filter.allStatuses': 'Tất cả trạng thái',
  'emailInbox.filter.unreadOnly': 'Chỉ chưa đọc',
  'emailInbox.filter.hideAutoReply': 'Ẩn thư tự động',
  'emailInbox.filter.allSentiments': 'Tất cả cảm xúc',
  'emailInbox.filter.allIntents': 'Tất cả ý định',

  'emailInbox.status.new': 'Mới',
  'emailInbox.status.reviewed': 'Đã xem xét',
  'emailInbox.status.replied': 'Đã trả lời',
  'emailInbox.status.archived': 'Lưu trữ',

  'emailInbox.sentiment.positive': 'Tích cực',
  'emailInbox.sentiment.neutral': 'Trung lập',
  'emailInbox.sentiment.negative': 'Tiêu cực',
  'emailInbox.sentiment.urgent': 'Khẩn cấp',

  'emailInbox.intent.interested': 'Quan tâm / Mua hàng',
  'emailInbox.intent.question': 'Hỏi thông tin',
  'emailInbox.intent.pricing': 'Hỏi báo giá',
  'emailInbox.intent.complaint': 'Khiếu nại',
  'emailInbox.intent.unsubscribe': 'Huỷ đăng ký',
  'emailInbox.intent.out_of_office': 'Trả lời tự động',
  'emailInbox.intent.other': 'Khác',

  'emailInbox.priority.high': 'Ưu tiên cao',
  'emailInbox.priority.medium': 'Ưu tiên vừa',
  'emailInbox.priority.low': 'Ưu tiên thấp',

  'emailInbox.badge.autoReply': 'Tự động',
  'emailInbox.badge.campaignContact': 'Khách CampaignLoop',
  'emailInbox.badge.unread': 'Chưa đọc',
  'emailInbox.badge.attachments': '{{n}} tệp đính kèm',

  'emailInbox.empty.notConfigured':
    'Chưa có kết nối Email IMAP nào cho công ty này. Hãy thêm kết nối Email IMAP trong Cài đặt → Kết nối ngoài để bắt đầu nhận và phân tích phản hồi khách hàng.',
  'emailInbox.empty.noMessages':
    'Chưa có email nào khớp bộ lọc hiện tại. Bấm "Đồng bộ ngay" để kéo thư mới nhất từ hộp thư IMAP.',
  'emailInbox.empty.selectMessage': 'Chọn một email ở danh sách bên trái để xem nội dung đầy đủ và phân tích AI.',

  'emailInbox.detail.from': 'Người gửi',
  'emailInbox.detail.to': 'Người nhận',
  'emailInbox.detail.receivedAt': 'Nhận lúc',
  'emailInbox.detail.folder': 'Thư mục',
  'emailInbox.detail.attachments': 'Tệp đính kèm (chỉ lưu tên tệp, không tự mở)',
  'emailInbox.detail.bodyTitle': 'Nội dung email (văn bản thuần an toàn)',
  'emailInbox.detail.emptyBody': '(Email không có nội dung văn bản.)',
  'emailInbox.detail.threadTitle': 'Các thư khác trong cùng chuỗi hội thoại ({{n}})',
  'emailInbox.detail.contactMatched': 'Khớp danh bạ CampaignLoop: {{name}} ({{consent}})',

  'emailInbox.analysis.title': 'Phân tích phản hồi bằng AI',
  'emailInbox.analysis.empty':
    'Chưa có phân tích AI cho thư này. Bấm "Phân tích bằng AI" để tóm tắt, nhận diện cảm xúc/ý định và gợi ý câu trả lời đúng giọng thương hiệu.',
  'emailInbox.analysis.summary': 'Tóm tắt',
  'emailInbox.analysis.suggestedReply': 'Gợi ý phản hồi từ AI',
  'emailInbox.analysis.meta': 'Phân tích bởi {{by}} lúc {{time}}',

  'emailInbox.reply.title': 'Soạn & gửi phản hồi khách hàng',
  'emailInbox.reply.subjectLabel': 'Tiêu đề trả lời',
  'emailInbox.reply.bodyLabel': 'Nội dung trả lời',
  'emailInbox.reply.bodyPlaceholder': 'Nhập nội dung phản hồi khách hàng hoặc bấm "Phân tích bằng AI" để tạo bản nháp gợi ý…',
  'emailInbox.reply.needSmtp':
    'Cần cấu hình kết nối Email SMTP ở Cài đặt → Kết nối ngoài mới có thể gửi trả lời trực tiếp. Bạn vẫn có thể sao chép bản nháp để gửi ngoài.',
  'emailInbox.reply.sentBanner': 'Đã gửi phản hồi qua SMTP lúc {{time}}.',
  'emailInbox.reply.confirmTitle': 'Xác nhận gửi email tới khách hàng',
  'emailInbox.reply.confirmBody':
    'Bạn chắc chắn muốn gửi email trả lời tới "{{to}}" với tiêu đề "{{subject}}" qua máy chủ SMTP ngay bây giờ?',
  'emailInbox.reply.sentSuccess': 'Đã gửi email phản hồi tới {{to}} thành công.',
  'emailInbox.reply.readOnlyHint': 'Chỉ Chủ sở hữu, Quản trị viên hoặc Thành viên mới có quyền đồng bộ, phân tích và gửi phản hồi.',
} as const
