/**
 * Namespace `knowledgeProfile` cho catalog tiếng Việt.
 *
 * Màn hình Hồ sơ kiến thức dự án (`/ho-so-kien-thuc`) giúp người quản lý quan sát
 * toàn cảnh kiến thức hiện tại dự án đã thu được, kiểm tra truy xuất thực tế của
 * đội AI Agent và sửa nhanh thông tin sai lệch tại chỗ.
 *
 * Quy ước: mọi khoá mang tiền tố `knowledgeProfile.` và tham số đếm dùng `{{n}}`.
 */
export const vi_knowledgeProfile = {
  'knowledgeProfile.title': 'Hồ sơ kiến thức dự án',
  'knowledgeProfile.subtitle':
    'Toàn cảnh kiến thức hiện tại dự án đang sở hữu theo 6 trụ cột, bản tổng hợp có trích dẫn của AI và công cụ kiểm tra truy xuất — giúp kiểm soát độ chính xác và sửa chữa kịp thời.',
  'knowledgeProfile.loading': 'Đang tổng hợp hồ sơ kiến thức dự án…',
  'knowledgeProfile.openLibrary': 'Quản lý & Tải tài liệu',
  'knowledgeProfile.addKnowledge': 'Thêm kiến thức',
  'knowledgeProfile.generateDigest': 'Tổng hợp hồ sơ bằng AI',
  'knowledgeProfile.refreshDigest': 'Cập nhật bản tổng hợp AI',
  'knowledgeProfile.generatingDigest': 'AI đang đọc & tổng hợp kiến thức…',
  'knowledgeProfile.digestGenerated': 'Đã cập nhật bản tổng hợp kiến thức dự án.',
  'knowledgeProfile.digestError': 'Không tạo được bản tổng hợp AI.',
  'knowledgeProfile.linkFromKnowledge': 'Xem Hồ sơ kiến thức',

  // KPIs
  'knowledgeProfile.kpi.coverage': 'Độ phủ trụ cột',
  'knowledgeProfile.kpi.coverageValue': '{{covered}}/{{total}} nhóm',
  'knowledgeProfile.kpi.coverageHint': '{{percent}}% trụ cột đã có dữ liệu sẵn sàng',
  'knowledgeProfile.kpi.readyDocs': 'Tài liệu sẵn sàng AI',
  'knowledgeProfile.kpi.readyHint': '{{sections}} phân đoạn · {{chunks}} chunks · ~{{tokens}} token',
  'knowledgeProfile.kpi.attention': 'Cần kiểm tra / xử lý',
  'knowledgeProfile.kpi.attentionHint': 'Lỗi phân loại, chưa có vector hoặc cũ quá {{days}} ngày',
  'knowledgeProfile.kpi.attentionClean': 'Tất cả tài liệu đang ở trạng thái tốt',
  'knowledgeProfile.kpi.agentDocs': 'AI Agent tự ghi nhận',
  'knowledgeProfile.kpi.agentDocsHint': 'Kiến thức do agent tạo qua kb_write — bấm để rà soát',
  'knowledgeProfile.kpi.images': 'Ảnh sản phẩm AI hiểu',
  'knowledgeProfile.kpi.imagesHint': '{{ready}}/{{total}} ảnh đã có mô tả nhận diện',

  // Provenance summary chips
  'knowledgeProfile.source.all': 'Tất cả nguồn',
  'knowledgeProfile.source.upload': 'File tải lên',
  'knowledgeProfile.source.manual': 'Soạn tay',
  'knowledgeProfile.source.agent': 'AI Agent ghi',
  'knowledgeProfile.source.seed': 'Tài liệu nền',
  'knowledgeProfile.source.agentBy': 'Agent: {{role}}',

  // Health statuses
  'knowledgeProfile.health.all': 'Tất cả trạng thái',
  'knowledgeProfile.health.ready': 'Sẵn sàng (Vector + Từ khoá)',
  'knowledgeProfile.health.keyword_only': 'Chỉ từ khoá (chưa có vector)',
  'knowledgeProfile.health.processing': 'Đang phân loại',
  'knowledgeProfile.health.failed': 'Phân loại thất bại',
  'knowledgeProfile.health.empty': 'Chưa có nội dung',
  'knowledgeProfile.health.superseded': 'Đã bị thay thế',
  'knowledgeProfile.health.stale': 'Cũ quá {{days}} ngày',
  'knowledgeProfile.health.staleOnly': 'Chỉ tài liệu cũ (> {{days}} ngày)',
  'knowledgeProfile.newestBadge': 'Mới nhất',
  'knowledgeProfile.supersededByBadge': 'Đã bị thay thế bởi “{{title}}”',
  'knowledgeProfile.supersedesNote': 'Thay thế: {{titles}}',
  'knowledgeProfile.sortNewest': 'Sắp xếp: Mới cập nhật trước',
  'knowledgeProfile.sortTitle': 'Sắp xếp: Theo tên (A–Z)',
  'knowledgeProfile.showSuperseded': 'Hiện cả bản đã bị thay thế ({{n}})',
  'knowledgeProfile.markSuperseded': 'Đánh dấu bị thay thế',
  'knowledgeProfile.markSupersededTitle': 'Đánh dấu tài liệu đã bị thay thế',
  'knowledgeProfile.markSupersededHint': 'Chọn bản kiến thức mới hơn sẽ thay thế tài liệu này. Bản cũ vẫn được giữ lại để tra cứu hoặc khôi phục, nhưng bị loại khỏi tìm kiếm của AI.',
  'knowledgeProfile.replacementLabel': 'Tài liệu mới thay thế',
  'knowledgeProfile.replacementConfirm': 'Xác nhận thay thế',
  'knowledgeProfile.noReplacementCandidates': 'Chưa có tài liệu hiện hành nào khác để chọn làm bản thay thế.',
  'knowledgeProfile.supersededSuccess': 'Đã đánh dấu “{{title}}” là bản cũ bị thay thế.',
  'knowledgeProfile.restoreActive': 'Khôi phục làm bản hiện hành',
  'knowledgeProfile.restoredSuccess': 'Đã khôi phục “{{title}}” trở lại bản hiện hành.',
  'knowledgeProfile.supersedesFieldLabel': 'Tài liệu này thay thế bản cũ nào? (tuỳ chọn)',
  'knowledgeProfile.supersedesFieldHint': 'Các tài liệu được chọn sẽ chuyển sang nhãn “Đã bị thay thế” và bị loại khỏi kết quả tìm kiếm của AI.',
  'knowledgeProfile.sim.newestBadge': 'Mới nhất',
  'knowledgeProfile.sim.updatedAt': 'Nội dung cập nhật: {{time}}',

  // Coverage statuses
  'knowledgeProfile.coverage.rich': 'Đầy đủ',
  'knowledgeProfile.coverage.partial': 'Còn mỏng',
  'knowledgeProfile.coverage.empty': 'Chưa có',
  'knowledgeProfile.pillarsTitle': 'Bản đồ độ phủ 6 trụ cột kiến thức',
  'knowledgeProfile.pillarsHint': 'Bấm vào một trụ cột để xem toàn bộ kiến thức hiện có trong nhóm đó.',
  'knowledgeProfile.pillarMeta': '{{items}} mục · ~{{tokens}} token',
  'knowledgeProfile.pillarReaders': '{{n}} agent đọc',
  'knowledgeProfile.pillarUpdated': 'Cập nhật {{time}}',
  'knowledgeProfile.pillarNoData': 'Chưa có dữ liệu tìm kiếm được',

  // Health Alerts
  'knowledgeProfile.alertsTitle': 'Điểm cần người quản lý lưu ý',
  'knowledgeProfile.alert.emptyCategories': 'Trụ cột chưa có kiến thức: {{categories}}.',
  'knowledgeProfile.alert.failedDocs': 'Có {{n}} tài liệu phân loại thất bại (AI chưa đọc được).',
  'knowledgeProfile.alert.emptyContent': 'Có {{n}} tài liệu chưa trích xuất được nội dung văn bản.',
  'knowledgeProfile.alert.unembedded': 'Có {{n}} tài liệu chưa tạo vector ngữ nghĩa (chỉ tìm theo từ khoá).',
  'knowledgeProfile.alert.staleDocs': 'Có {{n}} tài liệu đã hơn {{days}} ngày chưa cập nhật — nên rà soát lại độ chính xác.',
  'knowledgeProfile.alert.fillGap': 'Bổ sung ngay',
  'knowledgeProfile.alert.filterStale': 'Xem tài liệu cũ',
  'knowledgeProfile.alert.filterFailed': 'Xem tài liệu lỗi',
  'knowledgeProfile.alert.goReindex': 'Mở Kho kiến thức để Reindex',

  // Tabs
  'knowledgeProfile.tab.explorer': 'Chi tiết kiến thức hiện tại ({{n}})',
  'knowledgeProfile.tab.digest': 'Bản tổng hợp AI',
  'knowledgeProfile.tab.simulator': 'Kiểm tra AI đọc được gì',

  // Explorer
  'knowledgeProfile.explorer.searchPlaceholder': 'Lọc nhanh theo tiêu đề, đường dẫn, tag, mục lục hoặc nội dung…',
  'knowledgeProfile.explorer.allCategories': 'Tất cả trụ cột',
  'knowledgeProfile.explorer.productImagesTab': 'Ảnh sản phẩm ({{n}})',
  'knowledgeProfile.explorer.emptyProject': 'Dự án chưa có kiến thức nào. Hãy thêm kiến thức trực tiếp hoặc tải tài liệu lên tại Kho kiến thức.',
  'knowledgeProfile.explorer.noMatch': 'Không có mục kiến thức nào khớp bộ lọc hiện tại.',
  'knowledgeProfile.explorer.clearFilters': 'Xoá bộ lọc',
  'knowledgeProfile.explorer.readersLabel': 'Agent được đọc:',
  'knowledgeProfile.explorer.writersLabel': 'Agent được ghi:',
  'knowledgeProfile.explorer.noAgents': 'Chưa phân quyền agent',
  'knowledgeProfile.explorer.sectionOf': 'Trích từ tệp: {{file}}',
  'knowledgeProfile.explorer.confidenceAi': 'AI phân loại ({{percent}}%)',
  'knowledgeProfile.explorer.confidenceManual': 'Đã chỉnh thủ công',
  'knowledgeProfile.explorer.expandContent': 'Đọc toàn bộ nội dung',
  'knowledgeProfile.explorer.collapseContent': 'Thu gọn',
  'knowledgeProfile.explorer.truncatedNotice': 'Đang hiện {{shown}} / {{total}} ký tự đầu. Bấm “Sửa nội dung” để xem và chỉnh sửa trọn vẹn.',
  'knowledgeProfile.explorer.editContent': 'Sửa nội dung',
  'knowledgeProfile.explorer.editSection': 'Đổi danh mục / Tag đoạn',
  'knowledgeProfile.explorer.hideSectionEdit': 'Ẩn sửa phân đoạn',
  'knowledgeProfile.explorer.saveSection': 'Lưu phân đoạn',
  'knowledgeProfile.explorer.sectionUpdated': 'Đã cập nhật danh mục và thẻ phân đoạn.',
  'knowledgeProfile.explorer.retryClassify': 'Phân loại lại',
  'knowledgeProfile.explorer.retryingClassify': 'Đã xếp hàng phân loại lại tài liệu.',
  'knowledgeProfile.explorer.addForCategory': 'Bổ sung vào nhóm này',
  'knowledgeProfile.explorer.imagesTitle': 'Kiến thức hình ảnh sản phẩm ({{n}})',
  'knowledgeProfile.explorer.imagesHint': 'Mô tả và thông tin sản phẩm AI đang dùng khi ghép ảnh vào nội dung marketing.',
  'knowledgeProfile.explorer.editImage': 'Sửa thông tin ảnh',
  'knowledgeProfile.explorer.noImageDesc': 'Chưa có mô tả nhận diện ảnh.',

  // AI Digest
  'knowledgeProfile.digest.emptyTitle': 'Chưa có bản tổng hợp Hồ sơ kiến thức bằng AI',
  'knowledgeProfile.digest.emptyDesc':
    'AI sẽ đọc toàn bộ tài liệu, phân đoạn và ảnh sản phẩm hiện có để tóm tắt thành hồ sơ súc tích theo 6 trụ cột kèm trích dẫn nguồn, tự động chỉ ra mâu thuẫn thông tin và các khoảng trống dữ liệu cần bổ sung.',
  'knowledgeProfile.digest.staleWarning':
    'Kho kiến thức đã có thay đổi sau lần tổng hợp gần nhất. Bấm “Cập nhật bản tổng hợp AI” để đồng bộ lại thông tin mới nhất.',
  'knowledgeProfile.digest.metaLine': 'Tổng hợp từ {{docs}} tài liệu lúc {{time}} · Model: {{model}}',
  'knowledgeProfile.digest.summaryTitle': 'Tóm tắt bức tranh kiến thức hiện tại',
  'knowledgeProfile.digest.conflictsTitle': 'Cảnh báo mâu thuẫn / lệch thông tin ({{n}})',
  'knowledgeProfile.digest.noConflicts': 'Không phát hiện mâu thuẫn đáng kể giữa các tài liệu hiện tại.',
  'knowledgeProfile.digest.gapsTitle': 'Khoảng trống dữ liệu nên bổ sung ({{n}})',
  'knowledgeProfile.digest.noGaps': 'Chưa ghi nhận khoảng trống dữ liệu nổi bật.',
  'knowledgeProfile.digest.pillarsTitle': 'Các sự thật chính đang lưu theo 6 trụ cột',
  'knowledgeProfile.digest.noFacts': 'Chưa có sự thật nổi bật nào được trích xuất cho nhóm này.',
  'knowledgeProfile.digest.openSource': 'Mở & sửa nguồn',
  'knowledgeProfile.digest.deletedSource': 'Tài liệu không còn tồn tại',
  'knowledgeProfile.digest.addFromGap': 'Bổ sung kiến thức này',
  'knowledgeProfile.severity.high': 'Mức cao',
  'knowledgeProfile.severity.medium': 'Mức trung bình',
  'knowledgeProfile.severity.low': 'Mức thấp',

  // Retrieval Simulator
  'knowledgeProfile.sim.title': 'Kiểm tra thực tế AI Agent sẽ truy xuất ra gì',
  'knowledgeProfile.sim.subtitle':
    'Chạy đúng bộ tìm kiếm hỗn hợp (FTS5 từ khoá + Vector ngữ nghĩa RRF) mà đội Agent dùng trong tool kb_search để kiểm chứng thông tin AI nhận được.',
  'knowledgeProfile.sim.queryPlaceholder': 'Nhập câu hỏi hoặc từ khoá kiểm tra (ví dụ: bảng giá, định vị thương hiệu, KPI 2027)…',
  'knowledgeProfile.sim.agentLabel': 'Góc nhìn quyền đọc (ACL)',
  'knowledgeProfile.sim.allCategories': 'Tất cả 6 danh mục (Toàn quyền)',
  'knowledgeProfile.sim.topKLabel': 'Số đoạn trả về',
  'knowledgeProfile.sim.runButton': 'Kiểm tra truy xuất',
  'knowledgeProfile.sim.running': 'Đang truy xuất…',
  'knowledgeProfile.sim.allowedScope': 'Danh mục được phép đọc:',
  'knowledgeProfile.sim.noAccess': 'Vai trò này hiện chưa được cấp quyền đọc danh mục nào.',
  'knowledgeProfile.sim.emptyPrompt': 'Nhập một câu hỏi hoặc từ khoá ở trên để kiểm tra những đoạn kiến thức AI sẽ nhận được.',
  'knowledgeProfile.sim.noHits': 'Không tìm thấy đoạn kiến thức nào khớp trong phạm vi quyền đọc đã chọn.',
  'knowledgeProfile.sim.resultsSummary': 'Tìm thấy {{n}} đoạn kiến thức phù hợp (model embedding: {{model}}).',
  'knowledgeProfile.sim.score': 'Điểm RRF: {{score}}',
  'knowledgeProfile.sim.lexicalRank': 'Từ khoá #{{rank}}',
  'knowledgeProfile.sim.vectorRank': 'Ngữ nghĩa #{{rank}}',
  'knowledgeProfile.sim.fixSource': 'Sửa tài liệu nguồn',

  // Inline Edit & Create Dialogs
  'knowledgeProfile.edit.title': 'Sửa nhanh kiến thức',
  'knowledgeProfile.edit.loading': 'Đang tải toàn bộ nội dung tài liệu…',
  'knowledgeProfile.edit.uploadBanner':
    'Đây là nội dung văn bản trích xuất từ tệp tải lên “{{name}}”. Tệp gốc vẫn được giữ nguyên để tải về; mọi chỉnh sửa dưới đây sẽ cập nhật ngay dữ liệu AI dùng để tìm kiếm.',
  'knowledgeProfile.edit.reclassifyLabel': 'Chạy lại AI tự phân đoạn sau khi lưu (nếu bỏ chọn, nội dung mới sẽ có hiệu lực tìm kiếm ngay lập tức)',
  'knowledgeProfile.edit.titleLabel': 'Tiêu đề tài liệu',
  'knowledgeProfile.edit.categoryLabel': 'Danh mục chính',
  'knowledgeProfile.edit.tagsLabel': 'Nhãn (cách nhau bằng dấu phẩy)',
  'knowledgeProfile.edit.contentLabel': 'Nội dung Markdown (AI sẽ đọc nội dung này)',
  'knowledgeProfile.edit.previewLabel': 'Xem trước hiển thị',
  'knowledgeProfile.edit.saveSuccess': 'Đã lưu chỉnh sửa và cập nhật chỉ mục tìm kiếm cho AI.',
  'knowledgeProfile.edit.saveError': 'Không lưu được chỉnh sửa tài liệu.',

  'knowledgeProfile.create.title': 'Thêm nhanh kiến thức mới',
  'knowledgeProfile.create.pathLabel': 'Đường dẫn lưu trữ',
  'knowledgeProfile.create.pathHint': 'Tự gợi ý từ danh mục và tiêu đề, ví dụ: 20-thi-truong/ho-so-doi-thu.md',
  'knowledgeProfile.create.saveSuccess': 'Đã bổ sung tài liệu mới vào kho kiến thức dự án.',

  'knowledgeProfile.delete.title': 'Xoá tài liệu khỏi kho kiến thức?',
  'knowledgeProfile.delete.description':
    'Xoá tài liệu “{{title}}”? Tất cả các đoạn tìm kiếm (chunks) và vector của tài liệu này sẽ bị gỡ bỏ và không thể hoàn tác.',
  'knowledgeProfile.delete.confirm': 'Xoá tài liệu',
  'knowledgeProfile.delete.success': 'Đã xoá tài liệu “{{title}}”.',
  'knowledgeProfile.viewerHint': 'Tài khoản của bạn đang ở quyền chỉ xem (Viewer), chỉ có thể đọc và kiểm tra truy xuất.',
} as const
