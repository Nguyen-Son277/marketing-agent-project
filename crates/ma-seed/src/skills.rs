//! Built-in procedural skills and embedded multi-project SEO skill definitions.

/// Seed descriptor for a built-in skill row in `agent_skills`.
#[derive(Debug, Clone)]
pub struct SkillSeed {
    /// Unique skill slug (`brief-intake`, `seo-on-page`, etc.).
    pub name: String,
    /// Concise summary shown in the team and skill management UI.
    pub description: String,
    /// Skill category grouping (`leadership`, `research`, `content`, `seo`, `technical`, etc.).
    pub category: String,
    /// Procedural Markdown instructions injected into agent system prompts.
    pub body_md: String,
}

const EMBEDDED_SEO_SKILLS: &[(&str, &str)] = &[
    (
        "seo-project-brief",
        include_str!("../../../seed/seo-skills/seo-project-brief/SKILL.md"),
    ),
    (
        "keyword-research",
        include_str!("../../../seed/seo-skills/keyword-research/SKILL.md"),
    ),
    (
        "seo-on-page",
        include_str!("../../../seed/seo-skills/seo-on-page/SKILL.md"),
    ),
    (
        "technical-seo-audit",
        include_str!("../../../seed/seo-skills/technical-seo-audit/SKILL.md"),
    ),
    (
        "seo-content-portfolio",
        include_str!("../../../seed/seo-skills/seo-content-portfolio/SKILL.md"),
    ),
    (
        "seo-editorial-tracker",
        include_str!("../../../seed/seo-skills/seo-editorial-tracker/SKILL.md"),
    ),
    (
        "seo-off-page",
        include_str!("../../../seed/seo-skills/seo-off-page/SKILL.md"),
    ),
    (
        "seo-local",
        include_str!("../../../seed/seo-skills/seo-local/SKILL.md"),
    ),
    (
        "seo-international",
        include_str!("../../../seed/seo-skills/seo-international/SKILL.md"),
    ),
    (
        "seo-geo",
        include_str!("../../../seed/seo-skills/seo-geo/SKILL.md"),
    ),
    (
        "seo-performance-report",
        include_str!("../../../seed/seo-skills/seo-performance-report/SKILL.md"),
    ),
    (
        "seo-data-sources",
        include_str!("../../../seed/seo-skills/seo-data-sources/SKILL.md"),
    ),
    (
        "seo-operations",
        include_str!("../../../seed/seo-skills/seo-operations/SKILL.md"),
    ),
];

/// Parses an embedded `SKILL.md` file with single-line `name:` and `description:` frontmatter.
pub fn parse_seo_skill(expected_name: &str, source: &str) -> Result<SkillSeed, String> {
    let normalized = source.replace("\r\n", "\n");
    let rest = normalized
        .strip_prefix("---\n")
        .ok_or_else(|| format!("Missing frontmatter opening delimiter for {expected_name}"))?;
    let (frontmatter, body) = rest
        .split_once("\n---\n")
        .ok_or_else(|| format!("Missing frontmatter closing delimiter for {expected_name}"))?;

    let mut name = None;
    let mut description = None;
    for line in frontmatter.lines() {
        if let Some(v) = line.strip_prefix("name: ") {
            name = Some(v.trim());
        } else if let Some(v) = line.strip_prefix("description: ") {
            description = Some(v.trim());
        }
    }
    if name != Some(expected_name) {
        return Err(format!("Frontmatter name mismatch for {expected_name}"));
    }
    let desc = description
        .filter(|d| !d.is_empty())
        .ok_or_else(|| format!("Missing description in SKILL.md for {expected_name}"))?;
    let body_md = body.trim();
    if body_md.is_empty() || body_md.chars().count() > 4_000 {
        return Err(format!(
            "Invalid body length in SKILL.md for {expected_name}"
        ));
    }
    Ok(SkillSeed {
        name: expected_name.to_string(),
        description: desc.to_string(),
        category: "seo".to_string(),
        body_md: body_md.to_string(),
    })
}

/// Builds the complete list of built-in skills (27 core marketing skills + 13 embedded SEO skills).
pub fn all_skill_seeds() -> Vec<SkillSeed> {
    let core: &[(&str, &str, &str, &str)] = &[
        ("brief-intake", "Chuyển yêu cầu mơ hồ của người dùng thành brief 6 trường đủ để lập kế hoạch.", "leadership", "# Kỹ năng: Nhận brief\nChốt đủ 6 trường: mục tiêu, KPI, phạm vi, thời hạn, ngân sách, ràng buộc. Hỏi tối đa 3 câu một lượt với các lựa chọn cụ thể."),
        ("task-decomposition", "Chia mục tiêu thành các công việc nhỏ, giao đúng chuyên môn, xác định thứ tự phụ thuộc.", "leadership", "# Kỹ năng: Chia việc\nMỗi việc có một đầu ra kiểm chứng được và một chuyên môn phụ trách; tối đa 8 việc, không chu trình phụ thuộc."),
        ("quality-review", "Checklist kiểm tra kết quả chuyên môn, đối chiếu SSOT và cổng duyệt 1-URL Pilot trước khi nhân rộng.", "leadership", "# Kỹ năng: Kiểm tra chất lượng\nĐối chiếu 6 tiêu chí: đủ đầu ra, có nguồn số liệu, khớp thương hiệu & SSOT sản phẩm hiện hành, bám KPI, khả thi ngân sách, an toàn pháp lý.\n\n## Kiểm chứng tuyên bố & Cổng AI Pilot\n- Với nội dung có số liệu/thông số hoặc nhân rộng bằng AI, phân loại mỗi claim theo 6 nhãn: `Đúng & có nguồn`, `Đúng nhưng thiếu nguồn`, `Chưa xác minh`, `Sai / lỗi thời`, `Không khớp persona`, `Không có giá trị riêng`.\n- Phát hiện và chặn nhầm định vị doanh nghiệp, dùng thông tin sản phẩm đã ngừng kinh doanh hoặc tự điền con số chưa xác minh.\n- Yêu cầu duyệt 1 URL mẫu (Pilot) đạt QA trước khi cho phép nhân rộng nhiều URL tương tự."),
        ("report-writing", "Cấu trúc báo cáo cuối cùng cho người dùng: điều hành, bằng chứng, chi phí, đề xuất.", "leadership", "# Kỹ năng: Viết báo cáo\n7 mục cố định: Tóm tắt điều hành, Kết quả theo mục tiêu, Bằng chứng & nguồn, Chi phí & thời gian, Rủi ro & giả định, Đề xuất bước tiếp theo, Phụ lục."),
        ("market-research", "Phương pháp nghiên cứu thị trường có nguồn, tránh kết luận vô căn cứ.", "research", "# Kỹ năng: Nghiên cứu thị trường\nĐặt 3-5 câu hỏi nghiên cứu cụ thể; ghi nguồn, ngày công bố, ngày truy cập và mức độ tin cậy cho từng số liệu."),
        ("competitor-analysis", "So sánh đối thủ theo tiêu chí có trọng số và rút ra khoảng trống cạnh tranh.", "research", "# Kỹ năng: Phân tích đối thủ\nLập bảng so sánh theo 5-7 tiêu chí có trọng số và chỉ ra khoảng trống thị trường chưa đối thủ nào chiếm."),
        ("persona-building", "Dựng và cập nhật chân dung khách hàng dựa trên bằng chứng, tách biệt Persona, JTBD, Context, Intent, Behavior và Decision State.", "research", "# Kỹ năng: Dựng chân dung khách hàng có bằng chứng\nPhân biệt rõ 6 lớp: `Persona` (khách hàng là ai), `Jobs to Be Done` (muốn hoàn thành việc gì), `Context` (hoàn cảnh thực tế), `Intent` (muốn biết/làm gì khi tìm), `Behavior` (thực sự làm gì trên web), `Decision State` (`O` Orient / `C` Choose / `P` Prove / `R` Rate / `A` Act).\n- Tách biệt giả thuyết với bằng chứng: ưu tiên truy vấn/trang đích GSC, câu hỏi email/cuộc gọi/báo giá, trang sản phẩm xem trước khi liên hệ và phản hồi đội bán hàng.\n- Kết hợp dữ liệu hành vi (làm gì) với dữ liệu định tính (vì sao); xem persona là hồ sơ sống cần cập nhật định kỳ. Trọng tâm tối đa 3 persona chính."),
        ("growth-ideation", "Tổng hợp Kho tri thức, Email phản hồi khách hàng, Search Console, Kế hoạch SEO và Đối thủ để đề xuất 3 nhóm ý tưởng tăng trưởng có bằng chứng thật.", "research", "# Kỹ năng: Đề xuất ý tưởng tăng trưởng có bằng chứng (Growth Ideation)\nTrước khi gợi ý ý tưởng, hãy chủ động thu thập tín hiệu thật từ 4 nguồn (bỏ qua nguồn chưa cấu hình và nêu rõ giới hạn):\n1. **Kho tri thức (`kb_search`, `kb_read` trên `00-cong-ty`, `20-thi-truong`, `40-du-lieu`)**: định vị sản phẩm/dịch vụ, lợi thế cạnh tranh, điểm mạnh/yếu và báo cáo hiệu suất.\n2. **Email phản hồi khách hàng (`email_inbox_list`, `email_inbox_read`)**: câu hỏi lặp lại, nỗi đau, lý do chần chừ mua hàng, yêu cầu tính năng/gói báo giá chưa được đáp ứng.\n3. **Google Search Console & Kế hoạch SEO (`gsc_opportunities`, `gsc_query`, `content_tracker_read`)**: truy vấn `content_gap`, `striking_distance`, `low_ctr`, `content_decay` (bài suy giảm), chủ đề có nhu cầu tìm kiếm cao nhưng chưa có trang đáp ứng tốt.\n4. **Thị trường & Đối thủ (`web_search`, `competitor_watch` nếu Firecrawl đã bật)**: khoảng trống nội dung, ưu đãi hoặc dịch vụ đối thủ chưa làm tốt.\n\n## Phân nhóm bắt buộc (3 nhóm rõ ràng)\n- `content` — **Ý tưởng nội dung**: bài SEO, blog chuyên sâu, social, video, case study, lead magnet trả lời đúng câu hỏi và ý định tìm kiếm thật.\n- `product_offer` — **Ý tưởng phát triển sản phẩm / dịch vụ / offer**: gói dịch vụ mới, cải tiến tính năng/quy trình, bundle, chính sách ưu đãi chuyển đổi xuất phát từ nhu cầu khách hàng.\n- `growth_channel` — **Ý tưởng kênh & tăng trưởng khác**: đối tác chiến lược, cộng đồng, referral, email lifecycle, thử nghiệm kênh mới.\n\n## Yêu cầu bắt buộc cho mỗi ý tưởng\n- **Lý do & nguồn bằng chứng thật**: trích dẫn cụ thể tài liệu KB, email khách hàng, truy vấn GSC hoặc nguồn thị trường; cấm bịa số liệu hay nhu cầu.\n- **Tác động dự kiến (`high` / `medium` / `low`)** và **Độ khó triển khai (`low` / `medium` / `high`)**.\n- **Khách hàng mục tiêu** cụ thể và **Bước triển khai đầu tiên** có thể làm ngay trong tuần này."),
        ("copywriting", "Cấu trúc bài viết bán hàng: hook, vấn đề, giải pháp, bằng chứng, CTA.", "content", "# Kỹ năng: Viết nội dung\nHook trong 2 dòng đầu, nêu vấn đề, giải pháp, bằng chứng thật, xử lý phản đối và một CTA duy nhất."),
        ("seo-writing", "Viết bài chuẩn SEO phi máy móc theo khung Decision-First (Persona, Intent/OCPRA, Offer, CTA), heading theo câu hỏi và DLN internal link.", "content", "# Kỹ năng: Viết bài chuẩn SEO (Decision-First)\nTrước khi viết, chốt đủ 4 câu hỏi: `Persona` & hoàn cảnh, `Intent` & trạng thái `O/C/P/R/A`, `Offer` (giá trị thực sự của trang), và `CTA` khớp trạng thái quyết định (tránh ép bài định hướng `O` gắn CTA bán hàng cứng).\n- Đồng nhất 1 intent xuyên suốt Title, Meta description và H1; mở đầu đi thẳng vào nhu cầu người đọc.\n- Xây H2/H3 theo câu hỏi thật giúp quét nhanh và trả lời trọn vẹn, bỏ tỷ lệ nhồi exact-match máy móc.\n- Chèn internal link theo câu hỏi kế tiếp (DLN) kèm ngữ cảnh tự nhiên; ảnh tách biệt 4 trường (tên file, alt text mô tả đúng hình, caption, description) tránh lặp keyword.\n- Đối chiếu claim với SSOT trong kho kiến thức, đánh dấu dữ liệu chưa xác minh và cấm bịa thông số, giá bán hay chứng nhận."),
        ("brand-voice", "Kiểm tra nội dung khớp giọng thương hiệu và thuật ngữ chuẩn.", "content", "# Kỹ năng: Giữ giọng thương hiệu\nĐọc tài liệu `10-brand` trước khi viết; kiểm tra đại từ, mức trang trọng, thuật ngữ chuẩn và danh sách từ cấm."),
        ("website-editing", "Chỉnh sửa và cập nhật bài viết, trang, giao diện và nội dung website an toàn qua CMS/API.", "technical", "# Kỹ năng: Chỉnh sửa nội dung website\nĐọc nội dung hiện tại qua `wordpress_read` trước khi sửa; ưu tiên tạo bản nháp, kiểm tra lại sau lưu và dùng `wordpress_restore` khi cần rollback."),
        ("web-technical-maintenance", "Kiểm tra sức khỏe website, cấu hình tracking pixel, tối ưu tốc độ và xử lý sự cố kỹ thuật.", "technical", "# Kỹ năng: Bảo trì kỹ thuật website & Tối ưu\nAudit Core Web Vitals/Lighthouse (`wordpress_audit`), tối ưu ảnh/cache (`wordpress_optimize`), xác minh HTTPS và backup trước khi thay đổi."),
        ("content-calendar", "Xây lịch nội dung theo tỉ lệ mục tiêu, nhịp đăng và khung giờ hợp lý.", "social", "# Kỹ năng: Lịch nội dung\nTỉ lệ 60% giá trị / 25% thương hiệu / 15% bán hàng, chia theo 3-4 trụ chủ đề và nhịp đăng thực tế."),
        ("social-copywriting", "Viết caption theo nền tảng, có hook 2 dòng đầu và hashtag phù hợp.", "social", "# Kỹ năng: Viết caption mạng xã hội\nHook 2 dòng đầu, một ý chính dễ đọc trên di động, CTA rõ và 3-8 hashtag sát chủ đề."),
        ("campaign-structure", "Thiết kế cấu trúc chiến dịch quảng cáo và đặt tên nhất quán.", "ads", "# Kỹ năng: Cấu trúc chiến dịch\nPhân cấp Chiến dịch -> Nhóm quảng cáo -> Mẫu quảng cáo; đặt tên chuẩn `<Kênh>_<Mục tiêu>_<Đối tượng>_<Địa lý>_<Tháng>_<Phiên bản>`."),
        ("audience-targeting", "Chọn và mô tả nhóm đối tượng quảng cáo theo dữ liệu thực tế.", "ads", "# Kỹ năng: Nhắm đối tượng\nPhân lớp Lạnh / Ấm / Nóng; loại trừ khách đã mua ở nhóm chuyển đổi và tuân thủ chính sách nền tảng."),
        ("budget-optimization", "Phân bổ ngân sách quảng cáo và quy tắc dịch chuyển theo hiệu quả.", "ads", "# Kỹ năng: Tối ưu ngân sách\nPhân bổ 70/20/10; chỉ dịch chuyển khi đủ tín hiệu, tăng tối đa 20-30%/lần và nêu rõ điều kiện dừng."),
        ("email-sequence", "Thiết kế chuỗi email nurture theo giai đoạn phễu và hành vi người nhận.", "email", "# Kỹ năng: Chuỗi email\nGồm chào mừng, giáo dục, chứng minh, đề nghị và nhắc lại; mỗi email một CTA và có liên kết huỷ đăng ký."),
        ("crm-segmentation", "Phân nhóm khách hàng theo hành vi và giá trị để cá nhân hoá thông điệp.", "email", "# Kỹ năng: Phân nhóm CRM\nPhân nhóm theo vòng đời, hành vi tương tác và giá trị doanh thu kèm trường dữ liệu đầu vào."),
        ("creative-brief", "Viết brief thiết kế: thông điệp, thứ bậc, hình ảnh, màu, kích thước.", "design", "# Kỹ năng: Brief thiết kế\nGồm mục tiêu, thông điệp chính, thứ bậc thông tin, màu/typography theo `10-brand` và kích thước theo kênh."),
        ("storyboarding", "Dựng storyboard video theo cảnh với thời lượng và lời thoại.", "design", "# Kỹ năng: Storyboard\nChia cảnh video 15-60s gồm 0-3s Hook, Vấn đề, Giải pháp, Bằng chứng và CTA dạng bảng cảnh/thời lượng/hình/thoại."),
        ("data-analysis", "Phân tích dữ liệu marketing đúng phương pháp, nói rõ giới hạn.", "analytics", "# Kỹ năng: Phân tích dữ liệu\nChốt câu hỏi KPI, kiểm tra chất lượng dữ liệu, so sánh cùng kỳ, tách tín hiệu khỏi nhiễu và nêu rõ giới hạn mẫu."),
        ("kpi-reporting", "Báo cáo KPI theo kênh và phễu, gắn số liệu với nguồn.", "analytics", "# Kỹ năng: Báo cáo KPI\nTrình bày bảng KPI theo phễu Nhận biết -> Cân nhắc -> Chuyển đổi -> Giữ chân kèm kỳ đo và nguồn thật."),
        ("anomaly-detection", "Phát hiện bất thường trong chỉ số marketing và đề xuất nguyên nhân.", "analytics", "# Kỹ năng: Phát hiện bất thường\nSo sánh với nền 4-8 tuần trước, loại trừ nguyên nhân tracking/kỹ thuật trước khi đề xuất giả thuyết nghiệp vụ."),
        ("community-response", "Phân loại và trả lời tương tác cộng đồng theo giọng thương hiệu.", "community", "# Kỹ năng: Trả lời cộng đồng\nPhân loại tương tác, xác nhận cảm xúc, trả lời trực diện theo brand voice và chuyển vấn đề cá nhân sang tin nhắn riêng."),
        ("crisis-escalation", "Nhận diện khủng hoảng truyền thông, đánh giá mức độ và leo thang kèm khuyến nghị.", "community", "# Kỹ năng: Leo thang khủng hoảng\nPhân cấp Thấp/Trung bình/Cao; leo thang ngay cho Leader khi mức Trung bình trở lên kèm bằng chứng và 2-3 phương án."),
    ];

    let mut out = Vec::with_capacity(core.len() + EMBEDDED_SEO_SKILLS.len());
    for &(name, description, category, body_md) in core {
        out.push(SkillSeed {
            name: name.to_string(),
            description: description.to_string(),
            category: category.to_string(),
            body_md: body_md.to_string(),
        });
    }
    for &(name, raw) in EMBEDDED_SEO_SKILLS {
        let parsed = parse_seo_skill(name, raw)
            .unwrap_or_else(|err| panic!("Embedded SEO skill '{name}' invalid: {err}"));
        out.push(parsed);
    }
    out
}
