/**
 * Namespace `settings` cho catalog tiếng Việt.
 *
 * Tách riêng một file cho mỗi màn hình vì lý do phối hợp: nhiều người cùng bổ sung
 * chuỗi dịch, và nếu tất cả sửa chung một file thì mỗi lần gộp là một lần xung đột.
 * Một file một màn hình làm cho phạm vi sửa của mỗi người là rời nhau.
 *
 * Khoá trong file này PHẢI có tiền tố `settings.` để không đụng namespace khác.
 *
 * Vài câu dùng chung với màn Bảng điều khiển (`dashboard.*`) nằm ở `vi.ts` vì đó là
 * nguồn sự thật của catalog; file này chỉ chứa khoá riêng của màn Cài đặt.
 */
export const vi_settings = {
  /* ---------------------------------------------------------- trang */
  'settings.title': 'Cài đặt',
  'settings.tabs.providers': 'Nhà cung cấp & API key',
  'settings.tabs.models': 'Model',
  'settings.tabs.routes': 'Phân công model',
  'settings.tabs.knowledge': 'Phân loại tri thức',
  'settings.tabs.integrations': 'Kết nối ngoài',
  'settings.tabs.wordpress': 'WordPress',
  'settings.tabs.limits': 'Giới hạn chi phí',
  'settings.subtitle':
    'Khai báo nhà cung cấp (URL + nhiều API key), lấy danh sách model, chọn model và model dự phòng cho từng agent, cùng kết nối ngoài và giới hạn chi phí.',
  'settings.needsConfigurationHint': 'Kiểm tra lại nhà cung cấp và API key ngay tại màn hình này.',
  'settings.readOnlyNotice': 'Bạn đang xem ở chế độ chỉ đọc. Chỉ chủ sở hữu hoặc quản trị viên công ty mới được thay đổi Cài đặt.',

  /* ------------------------------------------------- nhà cung cấp */
  'settings.providers.title': 'Nhà cung cấp model',
  'settings.providers.subtitle':
    'Mỗi URL là một nhà cung cấp và có thể có nhiều API key, dùng theo chế độ dự phòng hoặc luân phiên. API key là chỉ-ghi, server mã hoá và không bao giờ trả lại giá trị gốc.',
  'settings.providers.empty':
    'Chưa có nhà cung cấp nào. Thêm một nhà cung cấp OpenAI-compatible để agent gọi được model.',
  'settings.providers.table.name': 'Tên',
  'settings.providers.table.kind': 'Loại',
  'settings.providers.table.baseUrl': 'Base URL',
  'settings.providers.table.apiKey': 'API key',
  'settings.providers.table.models': 'Model',
  'settings.providers.table.status': 'Trạng thái',
  'settings.providers.global': 'Dùng chung toàn hệ thống',
  'settings.providers.keyConfigured': 'Đã cấu hình',
  'settings.providers.keyHint': 'Gợi ý: {{hint}}',
  'settings.providers.keyMissing': 'Chưa có khoá',
  'settings.providers.enabled': 'Đang bật',
  'settings.providers.disabled': 'Đã tắt',
  'settings.providers.keyUsageMode.label': 'Chế độ dùng khoá',
  'settings.providers.keyUsageMode.failover': 'Dự phòng (failover)',
  'settings.providers.keyUsageMode.roundRobin': 'Luân phiên (round robin)',
  'settings.providers.keyUsageMode.hint':
    'Dự phòng: ưu tiên khoá đầu tiên dùng được, chuyển khoá khi lỗi. Luân phiên: chuyển sang khoá kế tiếp sau mỗi 3 lần gọi model; số lần gọi này cố định, không chỉnh được.',
  'settings.providers.keyUsageMode.rateLimitNote':
    'Nhà cung cấp có thể áp dụng chung giới hạn tốc độ cho tài khoản hoặc dự án. Luân phiên khoá không đảm bảo tránh giới hạn số yêu cầu mỗi phút (RPM).',
  'settings.providers.test': 'Kiểm tra',
  'settings.providers.testResult': '{{message}} · {{ms}} ms',
  'settings.providers.testModelsSeen': '· thấy {{count}} model',
  // Nhãn nút mở hộp thoại ở đầu mục. Tách khỏi `form.createTitle` vì hai chỗ có thể đổi
  // câu chữ vào lúc khác nhau: một cái là hành động, một cái là tiêu đề trong hộp thoại.
  'settings.providers.add': 'Thêm nhà cung cấp',
  'settings.providers.form.editTitle': 'Sửa nhà cung cấp',
  'settings.providers.form.createTitle': 'Thêm nhà cung cấp',
  'settings.providers.form.namePlaceholder': 'Tên, ví dụ: Gateway nội bộ',
  'settings.providers.form.baseUrlPlaceholder': 'http://localhost:20128/v1',
  'settings.providers.form.apiKeyPlaceholderKeep': 'Để trống nếu giữ khoá cũ',
  'settings.providers.form.apiKeyPlaceholder': 'Dán API key',
  'settings.providers.form.enable': 'Bật nhà cung cấp này',
  'settings.providers.form.keyNote':
    'Khoá đã lưu không hiển thị lại dưới bất kỳ hình thức nào. Muốn đổi khoá thì dán khoá mới; để trống nghĩa là giữ nguyên khoá cũ.',
  'settings.providers.form.submitEdit': 'Lưu thay đổi',
  'settings.providers.form.submitCreate': 'Thêm nhà cung cấp',
  'settings.providers.form.cancelEdit': 'Huỷ sửa',
  'settings.providers.needNameAndBaseUrl': 'Cần nhập tên nhà cung cấp và base URL.',
  'settings.providers.updated': 'Đã cập nhật nhà cung cấp.',
  'settings.providers.created': 'Đã thêm nhà cung cấp.',
  'settings.providers.saveFailed': 'Không lưu được nhà cung cấp.',
  'settings.providers.testFailed': 'Không kiểm tra được kết nối.',
  'settings.providers.delete': 'Xoá',
  'settings.providers.deleteConfirm':
    'Xoá nhà cung cấp "{{name}}"? Mọi khoá và model của nó sẽ bị xoá; route/preset trỏ tới model đó cũng mất.',
  'settings.providers.deleted': 'Đã xoá nhà cung cấp.',
  'settings.providers.deleteFailed': 'Không xoá được nhà cung cấp.',

  /* --------------------------------------------------------- api key */
  'settings.providers.keys.title': 'Khoá API ({{count}})',
  'settings.providers.keys.hint':
    'Một URL có thể có nhiều khoá. Chế độ dùng khoá của nhà cung cấp quyết định dùng dự phòng hay luân phiên; thứ tự khoá xác định thứ tự chọn.',
  'settings.providers.keys.empty': 'Chưa có khoá nào. Gateway nội bộ có thể không cần khoá.',
  'settings.providers.keys.label': 'Nhãn',
  'settings.providers.keys.priority': 'Thứ tự',
  'settings.providers.keys.status': 'Trạng thái',
  'settings.providers.keys.enabled': 'Đang bật',
  'settings.providers.keys.disabled': 'Đã tắt',
  'settings.providers.keys.addTitle': 'Thêm khoá API',
  'settings.providers.keys.labelPlaceholder': 'Nhãn, ví dụ: Key chính',
  'settings.providers.keys.keyPlaceholder': 'Dán API key',
  'settings.providers.keys.editPlaceholder': 'Khoá mới (để trống nếu giữ nguyên)',
  'settings.providers.keys.priorityPlaceholder': 'Thứ tự dùng (nhỏ trước)',
  'settings.providers.keys.submit': 'Thêm khoá',
  'settings.providers.keys.needLabelAndKey': 'Cần nhập nhãn và giá trị khoá.',
  'settings.providers.keys.created': 'Đã thêm khoá.',
  'settings.providers.keys.updated': 'Đã cập nhật khoá.',
  'settings.providers.keys.deleted': 'Đã xoá khoá.',
  'settings.providers.keys.saveFailed': 'Không lưu được khoá.',
  'settings.providers.keys.deleteFailed': 'Không xoá được khoá.',
  'settings.providers.keys.test': 'Thử khoá',
  'settings.providers.keys.cancelEdit': 'Huỷ sửa khoá',

  /* ------------------------------------------------------- model */
  'settings.models.title': 'Model',
  'settings.models.subtitle':
    'Khai báo model kèm giá vào/ra mỗi triệu token. Giá này là cơ sở để tính chi phí và so với trần ngày.',
  'settings.models.emptyNoProvider':
    'Chưa có nhà cung cấp nào. Hãy thêm nhà cung cấp ở tab “Nhà cung cấp & API key” trước khi khai báo model.',
  'settings.models.openProviders': 'Mở Nhà cung cấp & API key →',
  'settings.models.empty': 'Chưa có model nào. Dùng "Fetch model" ở mục Nhà cung cấp để lấy danh sách, hoặc khai báo thủ công bên dưới.',
  'settings.models.table.label': 'Nhãn',
  'settings.models.table.modelId': 'Mã model',
  'settings.models.table.provider': 'Nhà cung cấp',
  'settings.models.table.context': 'Ngữ cảnh',
  'settings.models.table.tools': 'Tool',
  'settings.models.table.usage': 'Đang dùng',
  'settings.models.table.costIn': 'Giá vào (USD / 1M token)',
  'settings.models.table.costOut': 'Giá ra (USD / 1M token)',
  'settings.models.pricing.title': 'Cập nhật chi phí',
  'settings.models.pricing.input': 'Giá đầu vào (USD / 1 triệu token)',
  'settings.models.pricing.output': 'Giá đầu ra (USD / 1 triệu token)',
  'settings.models.pricing.save': 'Lưu đơn giá',
  'settings.models.pricing.reset': 'Xóa đơn giá',
  'settings.models.pricing.invalid': 'Nhập đủ hai giá là số hữu hạn không âm; dùng dấu chấm thập phân, ví dụ 0.025.',
  'settings.models.pricing.hint': 'Giá áp dụng khi lượt chạy mới tải cấu hình model; không tính lại chi phí lịch sử. Dùng dấu chấm thập phân. Giá 0 được tính là miễn phí.',
  'settings.models.pricing.resetConfirm': 'Đặt cả hai đơn giá của model "{{name}}" về 0? Lượt chạy mới dùng giá này sẽ được tính 0 USD, có thể thấp hơn chi phí thực tế. Không xóa model hoặc chi phí lịch sử.',
  'settings.models.usageCount': '{{count}} agent',
  'settings.models.delete': 'Xoá',
  'settings.models.deleteConfirm': 'Xoá model "{{label}}"?',
  'settings.models.deleted': 'Đã xoá model.',
  'settings.models.deleteFailed': 'Không xoá được model. Hãy gỡ model khỏi agent/route trước.',
  'settings.models.purge': 'Xoá model không dùng',
  'settings.models.purgeConfirm': 'Xoá mọi model không được agent nào dùng của "{{name}}"?',
  'settings.models.purged': 'Đã xoá {{count}} model không dùng.',
  'settings.models.purgeFailed': 'Không xoá được model không dùng.',
  // Nhãn của NÚT mở hộp thoại, tách khỏi `form.title` (tiêu đề trong hộp thoại) — cùng lý do
  // đã tách `settings.providers.add` khỏi `settings.providers.form.createTitle`: một cái là
  // hành động, một cái là tiêu đề, và câu chữ có thể đổi khác nhau về sau.
  'settings.models.add': 'Thêm model',
  'settings.models.form.title': 'Thêm model',
  'settings.models.form.modelIdPlaceholder': 'Mã model, ví dụ: deepseek-v4-flash',
  'settings.models.form.labelPlaceholder': 'Nhãn hiển thị',
  'settings.models.form.contextPlaceholder': 'Cửa sổ ngữ cảnh (token)',
  'settings.models.form.costInPlaceholder': 'Giá vào mỗi triệu token (USD)',
  'settings.models.form.costOutPlaceholder': 'Giá ra mỗi triệu token (USD)',
  'settings.models.form.supportsTools': 'Model hỗ trợ gọi tool',
  'settings.models.vision': 'Hỗ trợ đọc ảnh',
  'settings.models.visionLabel': '{{model}} hỗ trợ đọc ảnh',
  'settings.models.visionNote': 'Chỉ bật khi model và nhà cung cấp thực sự hỗ trợ nhận ảnh (vision). Chọn model này hoặc thêm làm model dự phòng cho Leader để phân tích ảnh trong chat.',
  'settings.models.form.toolsNote':
    'Model không hỗ trợ tool sẽ bị router đổi sang model khác cùng mức năng lực, nên hãy đánh dấu chính xác.',
  'settings.models.form.submit': 'Thêm model',
  'settings.models.needFields': 'Cần chọn nhà cung cấp và nhập mã model cùng nhãn hiển thị.',
  'settings.models.created': 'Đã thêm model.',
  'settings.models.saveFailed': 'Không lưu được model.',

  /* --------------------------------------------- route theo tier */
  'settings.routes.title': 'Route theo mức năng lực',
  'settings.routes.subtitle':
    'Khi agent không gán model cứng, router chọn model theo cặp (agent, tier). Đây là cơ chế dự phòng khi model đã chọn thiếu năng lực.',
  'settings.routes.empty':
    'Chưa có route nào. Agent chỉ chạy khi bạn chọn model trực tiếp trong màn Đội agent; route theo tier chỉ là phương án bổ sung.',
  'settings.routes.primaryHint': 'Để gán model chính nhanh cho 11 agent, hãy mở màn hình Đội agent.',
  'settings.routes.openAgentTeam': 'Mở Đội agent để gán model →',
  'settings.routes.table.agent': 'Agent',
  'settings.routes.table.role': 'Vai trò',
  'settings.routes.table.tier': 'Mức',
  'settings.routes.table.model': 'Model',
  'settings.routes.table.priority': 'Ưu tiên',
  'settings.routes.modelOption': '{{label}} · {{provider}}',
  'settings.routes.form.title': 'Gán route',
  'settings.routes.form.submit': 'Lưu route',
  'settings.routes.needAgentAndModel': 'Cần chọn agent và model.',
  'settings.routes.assigned': 'Đã gán model cho mức {{tier}}.',
  'settings.routes.saveFailed': 'Không lưu được route.',

  /* ------------------------------------------------ kết nối ngoài */
  'settings.integrations.title': 'Kết nối ngoài',
  'settings.integrations.subtitle':
    'Cấu hình để agent đọc dữ liệu kênh và tạo bản nháp. Cấu hình là chỉ-ghi, không hiển thị lại sau khi lưu.',
  'settings.integrations.add': 'Thêm kết nối',
  'settings.integrations.empty':
    'Chưa có kết nối nào. Bấm "Thêm kết nối" để cấu hình dịch vụ cho agent.',
  'settings.integrations.table.kind': 'Loại',
  'settings.integrations.table.name': 'Tên',
  'settings.integrations.table.status': 'Trạng thái',
  'settings.integrations.table.config': 'Cấu hình',
  'settings.integrations.table.lastCheck': 'Kiểm tra gần nhất',
  'settings.integrations.configured': 'Đã cấu hình',
  'settings.integrations.missingConfig': 'Thiếu cấu hình',
  'settings.integrations.test': 'Kiểm tra cấu hình',
  'settings.integrations.simpleHint': 'Kết nối tài khoản trong vài bước. Thông tin đăng nhập được mã hoá và không hiển thị lại.',
  'settings.integrations.connect': 'Kết nối tài khoản',
  'settings.integrations.resources': 'Chọn tài nguyên',
  'settings.integrations.reconnect': 'Kết nối lại',
  'settings.integrations.deleteConfirm': 'Xoá kết nối “{{name}}”?',
  'settings.integrations.smtp.required': 'Cần nhập máy chủ SMTP, tài khoản, mật khẩu và địa chỉ gửi.',
  'settings.integrations.oauth.appName': 'Tên ứng dụng (tuỳ chọn)',
  'settings.integrations.oauth.clientId': 'OAuth client ID',
  'settings.integrations.oauth.clientSecret': 'OAuth client secret',
  'settings.integrations.oauth.hint': 'Để trống client ID và secret nếu máy chủ đã cấu hình ứng dụng OAuth dùng chung.',
  'settings.integrations.oauth.required': 'Nhập OAuth client ID và client secret một lần để kết nối tài khoản.',
  'settings.integrations.testNote': 'Kiểm tra cấu hình chỉ xác nhận các trường đã lưu và khả năng giải mã, chưa xác thực API key với nhà cung cấp.',
  'settings.integrations.firecrawl.apiKey': 'API key Firecrawl',
  'settings.integrations.firecrawl.nameOptional': 'Tên kết nối (tuỳ chọn)',
  'settings.integrations.firecrawl.keyNote': 'Firecrawl cloud chỉ cần API key. Key được mã hoá và không hiển thị lại sau khi lưu.',
  'settings.integrations.firecrawl.updateNote': 'Để trống tên sẽ dùng “Firecrawl”. Muốn cập nhật kết nối cũ, nhập đúng tên đang có và key mới.',
  'settings.integrations.firecrawl.advanced': 'Nâng cao',
  'settings.integrations.firecrawl.baseUrl': 'URL Firecrawl riêng (tuỳ chọn)',
  'settings.integrations.firecrawl.urlNote': 'Bỏ trống để dùng Firecrawl cloud. Chỉ nhập URL gốc của self-host/proxy, không thêm /v1; không chứa thông tin đăng nhập, query hoặc fragment.',
  'settings.integrations.firecrawl.needKey': 'Cần nhập API key Firecrawl.',
  'settings.integrations.firecrawl.invalidUrl': 'API key quá dài hoặc URL riêng không hợp lệ. URL phải là HTTP/HTTPS và không chứa thông tin đăng nhập, query hay fragment.',
  'settings.integrations.testResult': '{{message}} · {{status}} · {{ms}} ms',
  'settings.integrations.form.title': 'Thêm / cập nhật kết nối',
  'settings.integrations.form.namePlaceholder': 'Tên gợi nhớ, ví dụ: Firecrawl chính',
  'settings.integrations.form.configLabel': 'Cấu hình (JSON)',
  'settings.integrations.form.configPlaceholder': '{\n  "apiKey": "…"\n}',
  'settings.integrations.form.configNote':
    'Giá trị bí mật nằm trong JSON này sẽ được mã hoá trước khi lưu và không bao giờ trả về giao diện.',
  'settings.integrations.form.submit': 'Lưu kết nối',
  'settings.integrations.needName': 'Cần nhập tên kết nối.',
  'settings.integrations.configMustBeObject':
    'Phần cấu hình phải là một đối tượng JSON, ví dụ {"apiKey": "..."}.',
  'settings.integrations.configInvalidJson': 'Cấu hình không phải JSON hợp lệ.',
  'settings.integrations.saved':
    'Đã lưu kết nối. Bí mật trong cấu hình được mã hoá và không hiển thị lại.',
  'settings.integrations.saveFailed': 'Không lưu được kết nối.',
  'settings.integrations.testFailed': 'Không kiểm tra được kết nối.',

  // Tên kênh là danh từ riêng nên bản tiếng Anh giữ nguyên; riêng Firecrawl kèm mô tả
  // nên vẫn phải dịch. Khoá vẫn đặt cho MỌI loại để bảng ánh xạ có một kiểu duy nhất.
  'settings.integrationKind.firecrawl': 'Firecrawl (cào nội dung web)',
  'settings.integrationKind.googleSearchConsole': 'Google Search Console',
  'settings.integrationKind.googleAnalytics': 'Google Analytics',
  'settings.integrationKind.googleSheets': 'Google Sheets',
  'settings.integrationKind.meta': 'Meta (Facebook / Instagram)',
  'settings.integrationKind.linkedin': 'LinkedIn',
  'settings.integrationKind.googleAds': 'Google Ads',
  'settings.integrationKind.emailSmtp': 'Email SMTP',

  /* ----------------------------------------------------- giới hạn */
  'settings.limits.title': 'Giới hạn',
  'settings.limits.subtitle':
    'Trần chi phí và số vòng lặp. Vượt trần thì lượt chạy bị dừng thay vì chạy tiếp và tiêu thêm tiền.',
  /**
   * Vì sao phải nói rõ công ty: người dùng thuộc nhiều công ty rất dễ sửa trần chi phí
   * của công ty này trong khi tưởng đang sửa cho công ty khác — hậu quả là một công ty
   * bị chặn chi phí ngoài ý muốn, hoặc ngược lại không có trần nào.
   */
  'settings.limits.companyScope':
    'Các giới hạn này áp dụng riêng cho công ty "{{company}}". Chuyển sang công ty khác thì giới hạn cũng đổi theo.',
  // Tách làm hai khoá vì số tiền ở giữa được bọc <strong> để mắt bắt nhanh con số.
  'settings.limits.used24hPrefix': 'Đã dùng 24 giờ qua:',
  'settings.limits.limitPrefix': '/ trần',
  'settings.limits.noCap': 'Chưa đặt trần',
  'settings.limits.dailyCost': 'Trần chi phí ngày (USD)',
  'settings.limits.taskCost': 'Trần chi phí mỗi việc (USD)',
  'settings.limits.maxSteps': 'Số bước tối đa mỗi lượt chạy',
  'settings.limits.maxPeerRounds': 'Số vòng trao đổi giữa agent',
  'settings.limits.maxRevisions': 'Số lần sửa tối đa mỗi việc',
  'settings.limits.maxParallel': 'Số việc chạy song song',
  'settings.limits.submit': 'Lưu giới hạn',
  'settings.limits.saved': 'Đã lưu giới hạn.',
  'settings.limits.saveFailed': 'Không lưu được giới hạn.',
  'settings.limits.unlimitCosts': 'Không giới hạn chi phí',
  'settings.limits.restoreDefaultCost': 'Khôi phục hạn mức mặc định',
  'settings.limits.unlimit': 'Không giới hạn',
  'settings.limits.restoreDefault': 'Khôi phục',
  'settings.limits.zeroForUnlimitedHint': '0 = không giới hạn',
  'settings.limits.unlimitedBadge': 'Không giới hạn',

  /* --------------------------- hộp thoại lấy model (đặt ở mục Model) */
  // Một bộ khoá duy nhất cho việc lấy model. Bộ khoá cũ `settings.providers.fetch.*` đã
  // được xoá cùng với khối fetch nằm trong bảng khoá của nhà cung cấp.
  'settings.models.fetch.open': 'Lấy danh sách model',
  'settings.models.fetch.title': 'Lấy danh sách model từ nhà cung cấp',
  'settings.models.fetch.hint':
    'Gọi /models bằng khoá đã chọn để xem nhà cung cấp có những model nào. Chưa lưu gì cho tới khi bạn chọn.',
  'settings.models.fetch.providerLabel': 'Nhà cung cấp',
  'settings.models.fetch.keyLabel': 'Dùng khoá',
  'settings.models.fetch.keyAuto': 'Tự dùng khoá đầu tiên dùng được',
  'settings.models.fetch.keyHint':
    'Để trống nghĩa là server tự chọn khoá đầu tiên dùng được của nhà cung cấp này.',
  'settings.models.fetch.action': 'Lấy danh sách',
  'settings.models.fetch.result': '{{message}} · {{ms}} ms',
  'settings.models.fetch.failed': 'Không lấy được danh sách model.',
  'settings.models.fetch.searchPlaceholder': 'Tìm theo mã hoặc tên model…',
  'settings.models.fetch.onlyNew': 'Chỉ hiện model chưa thêm',
  'settings.models.fetch.selectVisible': 'Chọn tất cả đang hiện',
  'settings.models.fetch.clearVisible': 'Bỏ chọn tất cả đang hiện',
  'settings.models.fetch.showing': 'Đang hiện {{hien}}/{{tong}} model',
  'settings.models.fetch.alreadyAdded': 'Đã thêm',
  'settings.models.fetch.noMatch': 'Không có model nào khớp bộ lọc hiện tại.',
  'settings.models.fetch.noProviders':
    'Chưa có nhà cung cấp nào. Thêm nhà cung cấp ở mục Nhà cung cấp trước.',
  'settings.models.fetch.selectedCount': 'Đã chọn {{n}} model',
  'settings.models.fetch.import': 'Thêm {{n}} model',
  'settings.models.fetch.imported': 'Đã thêm {{created}} model, bỏ qua {{skipped}} model đã có.',
  'settings.models.fetch.importFailed': 'Không thêm được model đã chọn.',
  // Tiêu đề cho hộp thoại xác nhận thay `window.confirm` ở mục Model.
  'settings.models.deleteTitle': 'Xoá model',
  'settings.models.purgeTitle': 'Xoá model không dùng',

  /* ----------------------------------- phân loại tri thức */
  'settings.knowledgeModel.title': 'Model phân loại tri thức',
  'settings.knowledgeModel.subtitle': 'Chọn model dùng để phân loại tài liệu và các model dự phòng của công ty.',
  'settings.knowledgeModel.mode': 'Cách chọn model',
  'settings.knowledgeModel.modeLeader': 'Theo model trưởng nhóm',
  'settings.knowledgeModel.modeCustom': 'Tự chọn model',
  'settings.knowledgeModel.primary': 'Model chính',
  'settings.knowledgeModel.fallback': 'Model dự phòng {{number}}',
  'settings.knowledgeModel.addFallback': 'Thêm model dự phòng',
  'settings.knowledgeModel.chooseModel': '— Chọn model —',
  'settings.knowledgeModel.costWarning': 'Kiểm tra sẽ gửi một yêu cầu tổng hợp rất nhỏ tới model và có thể phát sinh chi phí. Không gửi nội dung tài liệu.',
  'settings.knowledgeModel.save': 'Lưu cấu hình',
  'settings.knowledgeModel.test': 'Kiểm tra cấu hình đã lưu',
  'settings.knowledgeModel.saved': 'Đã lưu cấu hình model phân loại.',
  'settings.knowledgeModel.loadFailed': 'Không tải được cấu hình model phân loại.',
  'settings.knowledgeModel.saveFailed': 'Không lưu được cấu hình model phân loại.',
  'settings.knowledgeModel.testFailed': 'Không kiểm tra được cấu hình model phân loại.',

  /* -------------------------------------------------------- wordpress */
  'settings.wordpress.title': 'Quản lý kết nối WordPress',
  'settings.wordpress.subtitle':
    'Kết nối các website WordPress để tự động đăng bài, tối ưu SEO và bảo trì hệ thống qua REST API và plugin Bridge.',
  'settings.wordpress.add': 'Thêm website',
  'settings.wordpress.edit': 'Sửa kết nối',
  'settings.wordpress.revoke': 'Thu hồi kết nối',
  'settings.wordpress.test': 'Kiểm tra kết nối',
  'settings.wordpress.testing': 'Đang kiểm tra…',
  'settings.wordpress.testSuccess': 'Kết nối thành công và đã cập nhật năng lực website.',
  'settings.wordpress.testFailed': 'Kiểm tra kết nối thất bại: {{error}}',
  'settings.wordpress.openWorkspace': 'Đến trang tác vụ',
  'settings.wordpress.empty.title': 'Chưa có website nào được kết nối',
  'settings.wordpress.empty.desc': 'Thêm thông tin website WordPress để bắt đầu kết nối và thực hiện các tác vụ tự động.',
  'settings.wordpress.form.createTitle': 'Thêm website WordPress',
  'settings.wordpress.form.editTitle': 'Sửa kết nối WordPress',
  'settings.wordpress.form.siteName': 'Tên website',
  'settings.wordpress.form.siteUrl': 'URL HTTPS',
  'settings.wordpress.form.username': 'Tên tài khoản WordPress',
  'settings.wordpress.form.password': 'Application Password',
  'settings.wordpress.form.newPassword': 'Application Password mới (để trống nếu giữ nguyên)',
  'settings.wordpress.form.passwordHint': 'Tạo trong Hồ sơ WordPress > Application Passwords. Khóa được mã hóa một chiều và không hiển thị lại.',
  'settings.wordpress.form.env': 'Môi trường',
  'settings.wordpress.form.envProduction': 'Production',
  'settings.wordpress.form.envStaging': 'Staging',
  'settings.wordpress.form.browserChannel': 'Kênh Browser Worker',
  'settings.wordpress.form.noBrowser': 'Chưa liên kết',
  'settings.wordpress.form.seoPlugin': 'Plugin SEO',
  'settings.wordpress.form.seoAuto': 'Tự động nhận diện',
  'settings.wordpress.form.seoYoast': 'Yoast SEO',
  'settings.wordpress.form.seoRankMath': 'Rank Math',
  'settings.wordpress.form.save': 'Lưu kết nối',
  'settings.wordpress.form.saving': 'Đang lưu…',
  'settings.wordpress.capabilities.title': 'Khả năng đã phát hiện',
  'settings.wordpress.capabilities.bridge': 'Marketing Agent Bridge',
  'settings.wordpress.capabilities.seo': 'SEO',
  'settings.wordpress.capabilities.backup': 'UpdraftPlus Backup',
  'settings.wordpress.capabilities.elementor': 'Elementor Heading',
  'settings.wordpress.capabilities.ready': 'Sẵn sàng',
  'settings.wordpress.capabilities.notDetected': 'Chưa phát hiện',
  'settings.wordpress.capabilities.lastChecked': 'Kiểm tra lần cuối: {{time}}',
  'settings.wordpress.capabilities.raw': 'Chi tiết JSON kỹ thuật',
  'settings.wordpress.status.enabled': 'Đang hoạt động',
  'settings.wordpress.status.revoked': 'Đã thu hồi',
  'settings.wordpress.revoke.title': 'Thu hồi kết nối website',
  'settings.wordpress.revoke.message': 'Bạn có chắc chắn muốn thu hồi kết nối với website "{{name}}"? Hệ thống sẽ ngừng truy cập website này và các tác vụ đang chờ sẽ bị hủy.',
  'settings.wordpress.revoke.confirm': 'Thu hồi kết nối',
} as const
