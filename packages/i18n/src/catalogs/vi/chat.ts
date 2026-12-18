/**
 * Namespace `chat` cho catalog tiếng Việt.
 *
 * Tách riêng một file cho mỗi màn hình vì lý do phối hợp: nhiều người cùng bổ sung
 * chuỗi dịch, và nếu tất cả sửa chung một file thì mỗi lần gộp là một lần xung đột.
 * Một file một màn hình làm cho phạm vi sửa của mỗi người là rời nhau.
 *
 * Khoá trong file này PHẢI có tiền tố `chat.` để không đụng namespace khác.
 */
export const vi_chat = {
  'chat.composerLabel': 'Tin nhắn gửi Leader',
  'chat.composerHint': 'Enter để gửi · Shift+Enter để xuống dòng',
  'chat.sending': 'Đang gửi tin nhắn',
  'chat.addFiles': 'Đính kèm',
  'chat.attachments': 'Tệp đính kèm',
  'chat.attachmentFormats': 'Định dạng và giới hạn tệp',
  'chat.attachmentHint': 'Dán ảnh bằng Ctrl+V hoặc kéo thả file · PDF, DOCX, TXT, MD, CSV, JSON, PNG, JPG, WebP · Tối đa 5 tệp, 10 MiB/tệp (ảnh 5 MiB), tổng 20 MiB.',
  'chat.attachmentUploading': 'Đang tải và đọc tệp…',
  'chat.removeAttachment': 'Xoá tệp {{name}}',
  'chat.openAttachment': 'Mở / tải tệp gốc',
  'chat.attachmentsAnalyzed': 'Leader đã phân tích nội dung đính kèm.',
  'chat.attachmentsCount': 'Mỗi tin nhắn tối đa 5 tệp đính kèm.',
  'chat.attachmentsType': 'Hỗ trợ PDF, DOCX, TXT, MD, CSV, JSON và ảnh PNG, JPG, WebP.',
  'chat.attachmentsSize': 'Tệp phải có nội dung và không quá 10 MiB; ảnh không quá 5 MiB.',
  'chat.attachmentsTotal': 'Tổng dung lượng đính kèm không được quá 20 MiB.',
  /* ------------------------------------------------- khung màn hình */
  'chat.loadingList': 'Đang tải cuộc trao đổi…',
  'chat.conversations': 'Cuộc trao đổi',
  'chat.newConversation': 'Tạo cuộc trao đổi mới',
  // Tiêu đề mặc định của cuộc mới nằm trong catalog vì nó được lưu xuống máy chủ:
  // nếu hard-code tiếng Việt thì cuộc tạo lúc dùng tiếng Anh vẫn mang tên tiếng Việt.
  'chat.newConversationTitle': 'Cuộc trao đổi mới',
  // Danh sách cuộc trao đổi giờ mở ra khi cần, nên có nút riêng để mở và nút để đóng.
  'chat.listConversations': 'Danh sách cuộc trao đổi',
  'chat.closeList': 'Đóng danh sách',
  // Câu này phải nhắc ĐÚNG tên nút đang có trên màn hình. Trước đây nó nói "Bấm +" nhưng nút
  // "+" đã bị thay bằng nút "Tạo cuộc trao đổi mới" — hướng dẫn sai chỗ thì người dùng đi tìm
  // một thứ không tồn tại.
  'chat.emptyList': 'Chưa có cuộc trao đổi nào. Bấm "Tạo cuộc trao đổi mới" để bắt đầu.',
  'chat.listMeta': '{{phase}} · {{date}}',
  'chat.chooseConversation': 'Chọn hoặc tạo một cuộc trao đổi để bắt đầu.',
  'chat.emptyChat':
    'Hãy mô tả mục tiêu marketing của bạn. Leader sẽ hỏi thêm cho tới khi đủ thông tin để lập kế hoạch.',
  'chat.metaLine': 'Giai đoạn {{phase}} · chi phí {{cost}} · {{runs}} lượt chạy',
  'chat.authorYou': 'Bạn',
  'chat.authorSystem': 'Hệ thống',
  'chat.placeholder': 'Ví dụ: Lập kế hoạch content tháng 11 cho sản phẩm Sapa POS, mục tiêu 50 lead',
  'chat.send': 'Gửi',

  /* ------------------------------------------- ba hành động không hoàn tác */
  'chat.plan': 'Lập kế hoạch',
  'chat.planHint': 'Leader chia công việc từ brief đã chốt',
  'chat.run': 'Chạy kế hoạch',
  'chat.runNeedsPlan': 'Cần lập kế hoạch trước',
  'chat.runHint': 'Các agent chuyên môn bắt đầu làm việc',
  'chat.report': 'Viết báo cáo',
  'chat.reportHint': 'Tổng hợp báo cáo cuối cùng',

  /* ------------------------------------------------------ tình trạng brief */
  'chat.briefMissingPrefix': 'Leader chưa đủ thông tin để lập kế hoạch. Còn thiếu:',
  'chat.briefMissingSuffix': '. Hãy trả lời các câu hỏi của Leader ở khung bên dưới.',
  'chat.briefMissingUnknown': 'chưa xác định',
  'chat.briefCompleteHint': 'Đã đủ thông tin để lập kế hoạch. Bấm “Lập kế hoạch” ở trên.',
  'chat.leaderNeedsMore': 'Leader cần thêm: {{fields}}',
  // Nhãn trường brief do giao diện quyết định (khác BRIEF_FIELD_LABELS của orchestrator
  // vốn là câu hỏi dài): ở đây chỉ cần một từ để ghép vào danh sách còn thiếu.
  'chat.briefField.objective': 'Mục tiêu',
  'chat.briefField.kpi': 'KPI',
  'chat.briefField.scope': 'Phạm vi',
  'chat.briefField.deadline': 'Thời hạn',
  'chat.briefField.budget': 'Ngân sách',
  'chat.briefField.constraints': 'Ràng buộc',

  /* ----------------------------------------------------------- bảng kế hoạch */
  'chat.planTitle': 'Kế hoạch',
  'chat.viewPlan': 'Xem kế hoạch ({{count}})',
  'chat.viewPlanHint': 'Mở danh sách công việc trong hộp thoại',
  'chat.planSubtitle': 'Bấm tab Công việc để xem chi tiết từng việc.',
  'chat.tableTask': 'Công việc',
  'chat.tableSpecialist': 'Chuyên môn',
  'chat.tableDependsOn': 'Phụ thuộc',

  /* ------------------------------------------------------- kết quả hành động */
  'chat.planCreated': 'Đã lập kế hoạch {{count}} công việc. Bấm “Chạy kế hoạch” để đội bắt đầu làm.',
  'chat.runFinished': 'Đội đã chạy xong kế hoạch. Xem tab Công việc để biết chi tiết từng việc.',
  'chat.reportCreated': 'Đã tạo báo cáo (tài sản {{artifactId}}).',

  /* ---------------------------------------------------------------- lỗi */
  'chat.errorLoadList': 'Không tải được danh sách trao đổi.',
  'chat.errorLoadConversation': 'Không tải được cuộc trao đổi.',
  'chat.errorCreateConversation': 'Không tạo được cuộc trao đổi.',
  'chat.errorSendMessage': 'Không gửi được tin nhắn.',
  'chat.errorStep': 'Không thực hiện được bước này.',
  'chat.rename': 'Đổi tên',
  'chat.renameTitle': 'Đổi tên cuộc trao đổi',
  'chat.renameLabel': 'Tên cuộc trao đổi',
  'chat.renameSuccess': 'Đã đổi tên cuộc trao đổi.',
  'chat.delete': 'Xoá cuộc trao đổi',
  'chat.deleteTitle': 'Xoá cuộc trao đổi',
  'chat.deleteConfirm': 'Bạn có chắc chắn muốn xoá cuộc trao đổi “{{title}}”? Toàn bộ tin nhắn và tệp đính kèm trong cuộc trao đổi này sẽ bị xoá vĩnh viễn.',
  'chat.deleteTasksOption': 'Xoá các công việc liên quan đến cuộc trao đổi này',
  'chat.deleteTasksOptionHint': 'Nếu không chọn, các công việc đã lập vẫn được giữ lại trong danh sách công việc.',
  'chat.deleteSuccess': 'Đã xoá cuộc trao đổi.',
  'chat.errorDeleteConversation': 'Không xoá được cuộc trao đổi.',
  'chat.errorUpdateConversation': 'Không đổi được tên cuộc trao đổi.',

  /* --------------------------------------------------- nhật ký sự kiện SSE */
  'chat.event.leaderThinking': '🎯 Leader đang phân tích yêu cầu…',
  'chat.event.leaderReplied': '🎯 Leader đã trả lời.',
  'chat.event.planCreated': '🗂️ Đã tạo kế hoạch gồm {{count}} công việc.',
  'chat.event.agentStarted': '▶️ {{role}} bắt đầu: {{title}}',
  'chat.event.toolCalled': '🔧 {{role}} gọi {{tool}}',
  // Tách khỏi `chat.event.toolCalled` thay vì ghép hậu tố tại chỗ: tiếng Anh có thể cần
  // trật tự từ khác, và ghép chuỗi trong mã là chỗ hay quên dịch.
  'chat.event.toolCalledFailed': '🔧 {{role}} gọi {{tool}} (lỗi)',
  'chat.event.taskUpdated': '📌 {{title}} → {{status}}',
  'chat.event.taskUpdatedReason': '📌 {{title}} → {{status}}: {{reason}}',
  'chat.event.artifactCreated': '📄 Có tài sản đầu ra mới.',
  'chat.event.agentMessage': '💬 {{from}} → {{to}} ({{kind}})',
  'chat.event.reviewPassed': '🔍 Kiểm tra chất lượng: đạt',
  'chat.event.reviewNeedsFix': '🔍 Kiểm tra chất lượng: cần sửa',
  'chat.event.reportCreated': '📊 Báo cáo cuối cùng đã sẵn sàng.',
  'chat.event.briefComplete': '✅ Đã chốt đủ thông tin brief.',
  'chat.event.briefIncomplete': '❓ Cần bổ sung thông tin cho brief.',
  'chat.event.warning': '⚠️ {{message}}',
  'chat.event.systemWarning': 'Có cảnh báo từ hệ thống.',

  /* -------------------------------------------- thẻ chọn phương án */
  // Câu hỏi và nhãn phương án đến từ server (đã dịch theo ngôn ngữ cuộc trao đổi) nên
  // không nằm ở đây; các khoá dưới chỉ là câu chữ cố định của khung thẻ.
  'chat.scrollToLatest': 'Xuống tin mới nhất',
  'chat.exclusiveTag': 'không làm',
  // Đếm dạng nhãn thay vì câu đầy đủ: catalog phẳng không có dạng số nhiều, nên viết
  // "Câu hỏi: 3" để tiếng Anh không bao giờ ra "1 questions".
  'chat.questionCount': 'Câu hỏi: {{count}}',
  'chat.sendAnswers': 'Gửi câu trả lời',
  'chat.skipAnswers': 'Bỏ qua, tôi trả lời tự do',
  // Nội dung gửi thay khi người dùng bấm bỏ qua mà chưa gõ gì vào ô nhập chính.
  'chat.skipAnswersMessage': 'Tôi sẽ trả lời tự do.',
  'chat.answersSent': 'Bạn đã trả lời câu hỏi này.',
  // Nói rõ vì sao nút gửi đang khoá: nút chết không lời giải thích là trải nghiệm tệ.
  'chat.answersRequired': 'Chọn ít nhất một phương án hoặc ghi ý kiến riêng để gửi.',
  'chat.startFirst': 'Bắt đầu cuộc trao đổi mới',
  'chat.planNeedsBrief': 'Hãy chốt đủ 6 trường Brief trước khi lập kế hoạch.',
  'chat.briefProgress': 'Tiến độ Brief: {{done}}/{{total}} trường',
  'chat.openTasks': 'Mở Công việc →',
  'chat.openWorkflow': 'Xem Workflow trực tiếp →',
  'chat.cardDismissed': 'Đã chuyển sang trả lời tự do trong khung nhập tin bên dưới.',

  /* -------------------------------------------- chế độ brainstorm / tư vấn */
  'chat.mode.label': 'Chế độ trò chuyện với Leader',
  'chat.mode.campaign': '🎯 Lập chiến dịch',
  'chat.mode.brainstorm': '💡 Brainstorm / Tư vấn',
  'chat.mode.campaignHint': 'Chốt đủ 6 trường Brief rồi lập kế hoạch & giao đội chạy',
  'chat.mode.brainstormHint': 'Trao đổi tự do, Leader tự đọc dữ liệu & hỏi chéo chuyên môn mà không cần chốt 6 trường Brief',
  'chat.brainstormEmpty':
    'Chế độ Brainstorm / Tư vấn đang bật. Hỏi tự do mọi câu hỏi về nội dung, sản phẩm/offer hay chiến lược tăng trưởng — Leader sẽ tự đọc Kho tri thức, Email khách hàng, Search Console và hỏi chéo chuyên môn.',
  'chat.brainstormPrompt1':
    'Dựa trên Kho tri thức, Search Console và email khách hàng, gợi ý 5 ý tưởng nội dung và 3 ý tưởng phát triển dịch vụ/offer mới.',
  'chat.brainstormPrompt2':
    'Khách hàng đang hỏi lặp lại điều gì trong email gần đây và chúng ta nên tạo bài viết hay ưu đãi gì để chốt nhanh hơn?',
  'chat.brainstormPrompt3':
    'Hỏi chéo Nghiên cứu thị trường và SEO để tìm 3 khoảng trống đối thủ chưa khai thác tốt trong quý này.',
  'chat.brainstormReplied': 'Leader đã trả lời ở chế độ Brainstorm / Tư vấn.',
  'chat.brainstormBadge': '💡 Brainstorm',
  'chat.brainstormConsulted': 'Đã hỏi chéo: {{roles}}',
  'chat.brainstormToolCalls': 'Đã tra cứu {{count}} lượt dữ liệu',
  'chat.saveAsIdea': '💾 Lưu thành ý tưởng',
  'chat.saveIdeaTitle': 'Lưu câu trả lời vào Kho Ý tưởng',
  'chat.saveIdeaSaved': 'Đã lưu ý tưởng vào Kho Ý tưởng (/y-tuong).',
  'chat.saveIdeaError': 'Không lưu được ý tưởng.',
  'chat.openIdeasHub': 'Mở Kho Ý tưởng →',

  /* -------------------------------------------- quy trình 4 bước & đầu ra */
  'chat.stepper.label': 'Tiến trình làm việc với Leader',
  'chat.stepper.step1': '1. Chốt yêu cầu',
  'chat.stepper.step2': '2. Duyệt kế hoạch',
  'chat.stepper.step3': '3. Đội AI thực thi',
  'chat.stepper.step4': '4. Kết quả & Hành động',
  'chat.stepper.brainstormHint': 'Đang ở chế độ Brainstorm / Tư vấn — không khoá theo quy trình 4 bước chiến dịch.',
  'chat.stepper.cta.plan': '📋 Lập kế hoạch',
  'chat.stepper.cta.replan': '🔄 Lập lại kế hoạch',
  'chat.stepper.cta.run': '▶️ Chạy kế hoạch ngay',
  'chat.stepper.cta.running': '⚡ Đang thực thi…',
  'chat.stepper.cta.report': '📊 Tổng hợp báo cáo cuối',
  'chat.stepper.cta.viewReport': '📊 Xem báo cáo cuối',
  'chat.stepper.cta.regenerateReport': '🔄 Tổng hợp lại báo cáo',
  'chat.stepper.cta.reportNeedsRun': 'Hãy chạy kế hoạch để có kết quả công việc trước khi tổng hợp báo cáo cuối.',
  'chat.stepper.cta.continue': '💬 Sửa yêu cầu',

  'chat.deliverable.content_post': 'Nội dung & Lịch đăng',
  'chat.deliverable.performance_report': 'Báo cáo hiệu suất',
  'chat.deliverable.seo_audit': 'Kiểm tra SEO / Kỹ thuật',
  'chat.deliverable.market_research': 'Nghiên cứu thị trường',
  'chat.deliverable.email_campaign': 'Chiến dịch Email / CRM',
  'chat.deliverable.campaign_plan': 'Kế hoạch chiến dịch',

  'chat.inlinePlan.title': 'Kế hoạch thực thi ({{count}} đầu việc)',
  'chat.inlinePlan.subtitle': 'Kiểm tra từng đầu việc và loại đầu ra dự kiến bên dưới. Bạn có thể chạy ngay hoặc nhắn thêm để Leader điều chỉnh trước khi giao đội.',
  'chat.inlinePlan.runNow': '▶️ Chạy kế hoạch ngay',
  'chat.inlinePlan.continueEdit': '💬 Tiếp tục trao đổi / Sửa kế hoạch',
  'chat.inlinePlan.replan': '🔄 Lập lại kế hoạch mới',
  'chat.inlinePlan.alreadyStarted': 'Kế hoạch này đã bắt đầu thực thi — theo dõi tiến độ bên dưới.',
  'chat.inlinePlan.dependsOn': 'Phụ thuộc: {{deps}}',
  'chat.inlinePlan.expectedOutput': 'Đầu ra: {{output}}',
  'chat.inlinePlan.editPrompt': 'Hãy điều chỉnh lại kế hoạch trên như sau: ',

  'chat.inlineExec.title': 'Đội AI đang thực thi kế hoạch',
  'chat.inlineExec.progress': 'Hoàn tất {{done}}/{{total}} công việc ({{percent}}%)',
  'chat.inlineExec.runningNow': 'Đang chạy',
  'chat.inlineExec.waiting': 'Chờ tới lượt',
  'chat.inlineExec.callingTool': 'Đang dùng {{tool}}',
  'chat.inlineExec.thinking': 'Đang xử lý yêu cầu…',
  'chat.inlineExec.openOffice': '🏢 Xem trực tiếp tại Văn phòng AI',
  'chat.inlineExec.started': 'Đã phát lệnh chạy kế hoạch — bạn có thể theo dõi tiến độ từng agent ngay tại đây.',
  'chat.inlineExec.completed': 'Đội AI đã hoàn tất lượt chạy kế hoạch.',
  'chat.inlineExec.failed': 'Lượt chạy kế hoạch gặp lỗi: {{error}}',

  'chat.inlineResult.title': 'Kết quả thực thi & Bước tiếp theo',
  'chat.inlineResult.summary': '{{done}}/{{total}} việc đã hoàn tất',
  'chat.inlineResult.summaryWithUnstarted': '{{done}}/{{total}} việc đã hoàn tất · {{unstarted}} việc chưa chạy',
  'chat.inlineResult.summaryWithIssues': '{{done}}/{{total}} hoàn tất · {{blocked}} bị chặn · {{failed}} thất bại',
  'chat.inlineResult.unstartedWarning': 'Còn {{unstarted}}/{{total}} công việc ở trạng thái Đã giao chưa được đội AI thực thi nên chưa có nội dung kết quả. Bấm "Chạy kế hoạch ngay" để đội AI thực hiện các việc còn lại.',
  'chat.inlineResult.runRemaining': '▶️ Chạy kế hoạch ngay',
  'chat.inlineResult.notExecutedYet': 'Chưa được thực thi — bấm Chạy kế hoạch hoặc mở để chạy riêng việc này.',
  'chat.inlineResult.viewBrief': '📄 Xem mô tả / Chạy việc',
  'chat.inlineResult.viewFull': '👁️ Xem kết quả đầy đủ',
  'chat.inlineResult.viewFinalReport': '📊 Xem báo cáo cuối',
  'chat.inlineResult.unblock': '💬 Trả lời để gỡ chặn',
  'chat.inlineResult.noResultYet': 'Chưa có nội dung đầu ra.',
  'chat.inlineResult.nextActions': 'Bạn muốn làm gì tiếp theo với kết quả này?',
  'chat.inlineResult.generateReport': '📊 Tạo báo cáo tổng hợp 7 mục',
  'chat.inlineResult.downloadAllMd': '📥 Tải toàn bộ (.md)',
  'chat.inlineResult.printPdf': '🖨️ In / Xuất PDF',
  'chat.inlineResult.copyMd': '📋 Sao chép Markdown',
  'chat.inlineResult.copied': 'Đã sao chép nội dung Markdown.',
  'chat.inlineResult.saveKb': '📚 Lưu vào Kho tri thức',
  'chat.inlineResult.savedKb': 'Đã lưu vào Kho tri thức (90-ket-qua).',
  'chat.inlineResult.saveKbError': 'Không thể lưu vào Kho tri thức.',
  'chat.inlineResult.pushWordpress': '📝 Đẩy nháp WordPress',
  'chat.inlineResult.openContentSchedule': '📅 Mở Lịch Nội dung',
  'chat.inlineResult.openSocialPublish': '🌐 Đăng Mạng xã hội',
  'chat.inlineResult.openWordpress': '🌍 Mở WordPress',
  'chat.inlineResult.openCampaignLoop': '📧 Mở CampaignLoop',
  'chat.inlineResult.saveIdea': '💡 Lưu vào Kho Ý tưởng',
  'chat.inlineResult.requestRevision': '🔁 Yêu cầu Leader chỉnh sửa thêm',
  'chat.inlineResult.revisionPrompt': 'Dựa trên kết quả vừa hoàn tất, hãy chỉnh sửa bổ sung: ',

  'chat.taskModal.title': 'Kết quả công việc',
  'chat.taskModal.loading': 'Đang tải chi tiết kết quả công việc…',
  'chat.taskModal.loadError': 'Không tải được chi tiết công việc.',
  'chat.taskModal.assignee': 'Phụ trách',
  'chat.taskModal.deliverableType': 'Loại đầu ra',
  'chat.taskModal.expectedOutput': 'Đầu ra dự kiến',
  'chat.taskModal.resultHeading': 'Nội dung kết quả',
  'chat.taskModal.emptyResult': 'Công việc này chưa có nội dung kết quả đầu ra.',
  'chat.taskModal.artifactsHeading': 'Tài sản đính kèm ({{count}})',
  'chat.taskModal.messagesHeading': 'Trao đổi giữa các agent ({{count}})',
  'chat.taskModal.reviewHeading': 'Duyệt kết quả công việc',
  'chat.taskModal.reviewNotePlaceholder': 'Ghi chú góp ý (nếu yêu cầu chỉnh sửa)…',
  'chat.taskModal.approve': '✅ Duyệt hoàn tất',
  'chat.taskModal.requestChanges': '🔁 Yêu cầu sửa',
  'chat.taskModal.reviewSaved': 'Đã cập nhật trạng thái duyệt công việc.',
  'chat.taskModal.blockedHeading': 'Agent đang cần bạn trả lời để tiếp tục',
  'chat.taskModal.blockedPlaceholder': 'Nhập thông tin bổ sung hoặc quyết định của bạn…',
  'chat.taskModal.unblockSubmit': 'Gửi câu trả lời & Chạy tiếp',
  'chat.taskModal.unblockSaved': 'Đã gửi câu trả lời — công việc đã được đưa lại vào hàng đợi chạy.',
  'chat.taskModal.openInBoard': '🗂️ Mở trên bảng Công việc',
  'chat.taskModal.nextActionsHeading': 'Hành động tiếp theo',
  'chat.taskModal.briefHeading': 'Mô tả đầu việc đã giao',
  'chat.taskModal.notRunHint': 'Công việc này mới ở trạng thái đã giao và chưa được AI chạy nên chưa có kết quả đầu ra.',
  'chat.taskModal.runNow': '▶️ Chạy việc này ngay',
  'chat.taskModal.runQueued': 'Đã đưa công việc vào hàng đợi chạy — kết quả sẽ hiển thị sau khi agent hoàn tất.',
  'chat.taskModal.downloadMd': '📥 Tải .md',
  'chat.taskModal.printPdf': '🖨️ In / PDF',
  'chat.taskModal.copyMd': '📋 Sao chép',

  'chat.finalReport.badge': '📊 Báo cáo tổng hợp cuối',
  'chat.finalReport.modalTitle': 'Báo cáo tổng hợp cuối cùng',
  'chat.finalReport.viewFull': '👁️ Xem báo cáo đầy đủ',
  'chat.finalReport.downloadMd': '📥 Tải báo cáo (.md)',
  'chat.finalReport.printPdf': '🖨️ In / Xuất PDF',
  'chat.finalReport.copyMd': '📋 Sao chép báo cáo',
  'chat.finalReport.saveKb': '📚 Lưu báo cáo vào Kho tri thức',
  'chat.finalReport.savedKb': 'Đã lưu báo cáo cuối vào Kho tri thức (90-ket-qua).',
  'chat.finalReport.emptyTasksWarning': 'Chưa có công việc nào được thực thi. Hãy bấm "Chạy kế hoạch ngay" để đội AI tạo kết quả trước khi tổng hợp báo cáo cuối.',
} as const
