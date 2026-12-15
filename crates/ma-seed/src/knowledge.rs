//! Demo Markdown knowledge base documents installed when seeding a demo company.

/// Single seed Markdown document for a demo company's knowledge base.
#[derive(Debug, Clone, Copy)]
pub struct SeedDocument {
    pub path: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub tags: &'static [&'static str],
    pub content: &'static str,
}

/// Curated set of sample documents spanning company overview, brand, market, channels, and KPIs.
pub const DEMO_KB_DOCUMENTS: &[SeedDocument] = &[
    SeedDocument {
        path: "00-cong-ty/tong-quan.md",
        title: "Tổng quan công ty",
        category: "00-cong-ty",
        tags: &["tổng quan", "định vị"],
        content: "# Tổng quan công ty\n\n## Chúng tôi là ai\n**Sapa Digital** cung cấp nền tảng quản lý bán hàng cho cửa hàng bán lẻ tại Việt Nam (Sapa POS, Sapa Shop, Sapa Insight).\n\n## Mục tiêu 2027\n- 3.000 cửa hàng đang dùng.\n- Giảm CAC từ 850.000đ xuống 600.000đ.\n- Tăng chuyển đổi dùng thử sang trả phí từ 22% lên 30%.\n",
    },
    SeedDocument {
        path: "10-brand/guidelines.md",
        title: "Brand guidelines",
        category: "10-brand",
        tags: &["brand", "nhận diện"],
        content: "# Brand guidelines\n\n## Định vị\n\"Phần mềm bán hàng dễ dùng nhất cho cửa hàng Việt\" — trọng tâm là **sự đơn giản** và **hỗ trợ tận tay**.\n\n## Màu sắc\n- Chính: #1B5E4A\n- Phụ: #F2B705\n",
    },
    SeedDocument {
        path: "20-thi-truong/xu-huong-nganh.md",
        title: "Xu hướng ngành bán lẻ 2026",
        category: "20-thi-truong",
        tags: &["xu hướng", "thị trường"],
        content: "# Xu hướng ngành bán lẻ 2026\n\n1. Bán đa kênh (POS + Facebook/TikTok Shop) trở thành mặc định.\n2. Chi phí quảng cáo tăng khiến kênh sở hữu (SEO, email, cộng đồng) trở nên thiết yếu.\n",
    },
    SeedDocument {
        path: "30-kenh/seo-keywords.md",
        title: "Bộ từ khoá SEO & cluster",
        category: "30-kenh",
        tags: &["seo", "từ khoá"],
        content: "# Bộ từ khoá SEO & cluster\n\n## Cluster 1 — Phần mềm quản lý bán hàng\n- phần mềm quản lý bán hàng\n- phần mềm quản lý cửa hàng nhỏ\n\n## Cluster 2 — Quản lý tồn kho\n- cách quản lý tồn kho cửa hàng\n",
    },
    SeedDocument {
        path: "40-du-lieu/kpi-dinh-nghia.md",
        title: "Định nghĩa KPI & cách đo",
        category: "40-du-lieu",
        tags: &["kpi", "đo lường"],
        content: "# Định nghĩa KPI & cách đo\n\n- **CAC**: mục tiêu giảm từ 850.000đ -> 600.000đ.\n- **Trial -> Paid**: 22% -> 30%.\n- **Retention 12 tháng**: >= 78%.\n",
    },
];
