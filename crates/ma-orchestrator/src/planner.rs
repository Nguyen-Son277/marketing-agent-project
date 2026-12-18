//! Markdown plan table parser, fuzzy role resolver, DAG validation, and topological scheduler.
//!
//! Parses the 4-column Markdown table produced by the Marketing Leader, resolves
//! Vietnamese/English role names to active canonical agent roles, verifies acyclicity
//! and dependency integrity, trims excess leaf tasks safely when above `max_tasks`,
//! and groups tasks into parallel execution levels.

use std::collections::{HashMap, HashSet, VecDeque};

use regex::Regex;
use serde::{Deserialize, Serialize};

use ma_core::{AppError, AppResult};

use crate::brief::strip_diacritics_lower;
use crate::deliverables::DeliverableType;

/// Raw task row extracted from the leader's Markdown plan table.
#[derive(Debug, Clone)]
pub struct PlanRow {
    pub title: String,
    pub assignee_raw: String,
    pub depends_on: Vec<String>,
    pub deliverable: String,
    pub deliverable_type_raw: Option<String>,
    pub row_number: Option<usize>,
}

/// Validated task input passed to [`validate_plan`].
#[derive(Debug, Clone)]
pub struct PlannedTaskInput {
    pub title: String,
    pub brief_md: String,
    pub assignee_role: String,
    pub depends_on_titles: Vec<String>,
}

/// Validated task node inside a [`PlanResult`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedTask {
    pub id: String,
    pub title: String,
    pub assignee_role: String,
    pub depends_on: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deliverable_type: Option<String>,
}

/// Validated plan returned to API callers and consumed by the DAG dispatcher.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanResult {
    pub tasks: Vec<PlannedTask>,
    pub order: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropped: Option<usize>,
}

/// Strips bold markers, inline code backticks, and leading numbered prefixes from a table cell.
pub fn strip_markdown(value: &str) -> String {
    let no_md = value.replace("**", "").replace('`', "");
    let re = Regex::new(r"^\s*\d+[.)]\s*").unwrap();
    re.replace(no_md.trim(), "").trim().to_string()
}

/// Normalizes text to diacritic-free lowercase alphanumeric tokens separated by single spaces.
fn normalized_tokens(value: &str) -> String {
    let ascii = strip_diacritics_lower(value);
    let re = Regex::new(r"[^a-z0-9]+").unwrap();
    re.replace_all(&ascii, " ").trim().to_string()
}

/// Normalizes a raw role label (Vietnamese or English alias) into a canonical slug.
pub fn normalize_role(value: &str) -> String {
    let stripped = strip_markdown(value).to_lowercase();
    let num_re = Regex::new(r"^\s*\d+\s*[.)-]\s*").unwrap();
    let cleaned = num_re.replace(&stripped, "").trim().to_string();

    let alias = match cleaned.as_str() {
        "leader" | "trưởng phòng marketing" | "trưởng phòng" => Some("marketing-leader"),
        "nghiên cứu thị trường" | "nghiên cứu" => Some("market-research"),
        "viết nội dung" | "nội dung" => Some("content-writer"),
        "seo kỹ thuật" | "seo" => Some("seo-technical"),
        "kỹ thuật web & it"
        | "kỹ thuật web"
        | "kỹ thuật"
        | "it"
        | "web developer"
        | "web-developer"
        | "webmaster"
        | "web technical" => Some("web-technical"),
        "social media" | "social" => Some("social-media"),
        "quảng cáo trả phí" | "ads" => Some("paid-media"),
        "email & crm" | "email-crm" => Some("email-crm"),
        "thiết kế & video" | "thiết kế" => Some("design-video"),
        "phân tích & báo cáo" | "phân tích" => Some("analytics"),
        "chăm sóc cộng đồng" | "cộng đồng" => Some("community-care"),
        _ => None,
    };
    if let Some(a) = alias {
        return a.to_string();
    }
    let space_re = Regex::new(r"\s+").unwrap();
    let non_slug = Regex::new(r"[^a-z0-9-]").unwrap();
    let hyphened = space_re.replace_all(&cleaned, "-");
    non_slug.replace_all(&hyphened, "").to_string()
}

/// Resolves a free-form role string against the company's enabled canonical roles.
pub fn resolve_role(raw: &str, available: &[String]) -> Option<String> {
    let target = normalized_tokens(raw);
    if target.is_empty() {
        return None;
    }
    // 1. Exact token match.
    for role in available {
        if normalized_tokens(role) == target {
            return Some(role.clone());
        }
    }
    // 2. Known Vietnamese / English alias match.
    let alias = normalize_role(raw);
    if available.iter().any(|r| r == &alias) {
        return Some(alias);
    }
    // 3. Fuzzy token overlap (>= 0.5 Jaccard-like ratio).
    let words: HashSet<&str> = target.split_whitespace().collect();
    let mut best: Option<(String, f64)> = None;
    for role in available {
        let role_norm = normalized_tokens(role);
        let role_words: Vec<&str> = role_norm.split_whitespace().collect();
        let shared = role_words.iter().filter(|w| words.contains(**w)).count();
        if shared == 0 {
            continue;
        }
        let denom = role_words.len().max(words.len()).max(1) as f64;
        let score = shared as f64 / denom;
        if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
            best = Some((role.clone(), score));
        }
    }
    best.filter(|(_, score)| *score >= 0.5).map(|(r, _)| r)
}

/// Parses a Markdown dependency cell (`"không"`, `"A, B"`, `"A và B"`) into raw dependency strings.
pub fn parse_dependencies(value: &str) -> Vec<String> {
    let cleaned = strip_markdown(value);
    if cleaned.is_empty() {
        return Vec::new();
    }
    let none_re = Regex::new(r"(?i)^(không|none|n/a|-|—)$").unwrap();
    if none_re.is_match(&cleaned) {
        return Vec::new();
    }
    // Split on commas, semicolons, or standalone Vietnamese conjunction "và".
    let split_re = Regex::new(r"[,;]|\s+và\s+").unwrap();
    split_re
        .split(&cleaned)
        .map(strip_markdown)
        .filter(|part| !part.is_empty() && !none_re.is_match(part))
        .collect()
}

fn is_header_row(cells: &[String]) -> bool {
    let kw_re = Regex::new(
        r"(?i)^(#|stt|no\.?|tt|công việc|task|hạng mục|việc|nội dung|chuyên môn|phụ trách|agent|role|assignee|loại đầu ra|loại kết quả|deliverable type|type|phụ thuộc|phụ thuộc vào|đầu ra|đầu ra cụ thể|kết quả|ghi chú|mục tiêu)$",
    )
    .unwrap();
    let clean: Vec<String> = cells.iter().map(|c| strip_markdown(c)).collect();
    if clean.iter().all(|c| c.is_empty() || kw_re.is_match(c)) {
        return true;
    }
    let idx_re = Regex::new(r"(?i)^(#|stt|no\.?|tt)$").unwrap();
    if clean.first().map(|s| idx_re.is_match(s)).unwrap_or(false)
        && clean[1..].iter().all(|c| c.is_empty() || kw_re.is_match(c))
    {
        return true;
    }
    let kw_count = clean.iter().filter(|c| kw_re.is_match(c)).count();
    let url_or_num = Regex::new(r"(?i)\d{2,}|https?:").unwrap();
    let all_short = clean
        .iter()
        .all(|c| c.chars().count() <= 24 && !url_or_num.is_match(c));
    kw_count >= 2 && all_short
}

fn is_role_cell(cell: &str) -> bool {
    let clean = strip_markdown(cell);
    if clean.is_empty() {
        return false;
    }
    let canonical_re = Regex::new(
        r"(?i)(marketing-leader|market-research|content-writer|seo-technical|web-technical|social-media|paid-media|email-crm|design-video|analytics|community-care)",
    )
    .unwrap();
    const VN_ROLES: &[&str] = &[
        "nghiên cứu thị trường",
        "nghiên cứu",
        "viết nội dung",
        "seo kỹ thuật",
        "kỹ thuật web & it",
        "kỹ thuật web",
        "kỹ thuật",
        "it",
        "web developer",
        "web technical",
        "social media",
        "quảng cáo trả phí",
        "quảng cáo",
        "email & crm",
        "email và crm",
        "thiết kế & video",
        "thiết kế và video",
        "thiết kế",
        "phân tích & báo cáo",
        "phân tích và báo cáo",
        "phân tích",
        "chăm sóc cộng đồng",
        "cộng đồng",
        "content writer",
        "seo technical",
        "web-technical",
        "leader",
        "social",
        "email",
    ];
    let lower = clean.to_lowercase();
    if canonical_re.is_match(&clean) || VN_ROLES.contains(&lower.as_str()) {
        return true;
    }
    let num_re = Regex::new(r"^\s*\d+\s*[.)-]\s*").unwrap();
    let no_num = num_re.replace(&lower, "").to_string();
    no_num != lower && (canonical_re.is_match(&no_num) || VN_ROLES.contains(&no_num.as_str()))
}

/// Parses a Markdown plan table produced by the Marketing Leader regardless of column order
/// or whether an optional sequential numbering column (`1, 2, 3, ...`) is present.
pub fn parse_plan_table(markdown: &str) -> Vec<PlanRow> {
    let sep_re = Regex::new(r"^:?-{2,}:?$").unwrap();
    let header_title_re =
        Regex::new(r"(?i)^(công việc|việc|task|hạng mục|nội dung|mục tiêu)$").unwrap();
    let digits_re = Regex::new(r"^\d+$").unwrap();

    let mut raw_rows: Vec<(Vec<String>, usize)> = Vec::new();
    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() < 4 {
            continue;
        }
        let cells: Vec<String> = parts[1..parts.len() - 1]
            .iter()
            .map(|c| c.trim().to_string())
            .collect();
        if cells.len() < 2 {
            continue;
        }
        if cells.iter().all(|c| sep_re.is_match(c)) {
            continue;
        }
        if is_header_row(&cells) {
            continue;
        }
        let Some(role_idx) = cells.iter().position(|c| is_role_cell(c)) else {
            continue;
        };
        if role_idx > 0 && header_title_re.is_match(&strip_markdown(&cells[role_idx - 1])) {
            continue;
        }
        raw_rows.push((cells, role_idx));
    }
    if raw_rows.is_empty() {
        return Vec::new();
    }

    // Detect an optional sequential index column (strictly 1, 2, 3, ...).
    let col_count = raw_rows[0].0.len();
    let mut num_col: Option<usize> = None;
    for col in 0..col_count {
        if raw_rows.iter().any(|(_, r_idx)| *r_idx == col) {
            continue;
        }
        let vals: Vec<String> = raw_rows
            .iter()
            .map(|(cells, _)| strip_markdown(cells.get(col).map(String::as_str).unwrap_or("")))
            .collect();
        if vals.iter().all(|v| digits_re.is_match(v)) {
            let ascending = vals
                .iter()
                .enumerate()
                .all(|(i, v)| v.parse::<usize>().ok() == Some(i + 1));
            if ascending {
                num_col = Some(col);
                break;
            }
        }
    }

    let mut rows = Vec::new();
    for (cells, role_idx) in raw_rows {
        let mut title = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if Some(i) == num_col || i == role_idx {
                continue;
            }
            let cand = strip_markdown(cell);
            if cand.chars().any(|c| c.is_alphanumeric()) {
                title = cand;
                break;
            }
        }
        if title.is_empty() {
            continue;
        }
        let mut rest = Vec::new();
        for (i, cell) in cells.iter().enumerate() {
            if Some(i) == num_col || i == role_idx {
                continue;
            }
            let val = strip_markdown(cell);
            if val == title {
                continue;
            }
            rest.push(val);
        }
        let row_number = num_col.and_then(|c| {
            cells
                .get(c)
                .and_then(|v| strip_markdown(v).parse::<usize>().ok())
        });
        let (deliverable_type_raw, depends_raw, deliverable) = if rest.len() >= 3
            && DeliverableType::parse_explicit(rest[0].as_str()).is_some()
        {
            (
                Some(rest[0].clone()),
                rest.get(1).map(String::as_str).unwrap_or(""),
                rest.get(2).cloned().unwrap_or_default(),
            )
        } else if rest.len() >= 3 && DeliverableType::parse_explicit(rest[2].as_str()).is_some() {
            (
                Some(rest[2].clone()),
                rest.first().map(String::as_str).unwrap_or(""),
                rest.get(1).cloned().unwrap_or_default(),
            )
        } else {
            (
                None,
                rest.first().map(String::as_str).unwrap_or(""),
                rest.get(1).cloned().unwrap_or_default(),
            )
        };
        rows.push(PlanRow {
            title,
            assignee_raw: strip_markdown(&cells[role_idx]),
            depends_on: parse_dependencies(depends_raw),
            deliverable,
            deliverable_type_raw,
            row_number,
        });
    }

    // Resolve numeric dependency references when a sequential index column exists.
    let by_num: HashMap<usize, String> = rows
        .iter()
        .filter_map(|r| r.row_number.map(|n| (n, r.title.clone())))
        .collect();
    if by_num.is_empty() {
        return rows;
    }
    for row in &mut rows {
        for dep in &mut row.depends_on {
            if digits_re.is_match(dep) {
                if let Ok(n) = dep.parse::<usize>() {
                    if let Some(target_title) = by_num.get(&n) {
                        *dep = target_title.clone();
                    }
                }
            }
        }
    }
    rows
}

/// Normalizes dependency references across plan rows to exact task titles, dropping
/// unresolvable references via `on_dropped` instead of failing the entire plan.
pub fn normalize_dependencies<F>(rows: &[PlanRow], mut on_dropped: F) -> Vec<PlanRow>
where
    F: FnMut(&str, &str),
{
    let digits_re = Regex::new(r"^\d+$").unwrap();
    let split_re = Regex::new(r"[&+/]|\s+và\s+").unwrap();
    let titles: Vec<String> = rows.iter().map(|r| r.title.clone()).collect();
    let by_num: HashMap<usize, String> = rows
        .iter()
        .filter_map(|r| r.row_number.map(|n| (n, r.title.clone())))
        .collect();

    rows.iter()
        .map(|row| {
            let mut resolved = Vec::new();
            let mut seen = HashSet::new();
            for dep in &row.depends_on {
                if dep == &row.title {
                    continue;
                }
                if digits_re.is_match(dep) {
                    if let Some(t) = dep.parse::<usize>().ok().and_then(|n| by_num.get(&n)) {
                        if t != &row.title && seen.insert(t.clone()) {
                            resolved.push(t.clone());
                        }
                    } else {
                        on_dropped(&row.title, dep);
                    }
                    continue;
                }
                if titles.iter().any(|t| t == dep) {
                    if seen.insert(dep.clone()) {
                        resolved.push(dep.clone());
                    }
                    continue;
                }
                let mut matched = false;
                for t in &titles {
                    if t != &row.title && dep.contains(t.as_str()) {
                        if seen.insert(t.clone()) {
                            resolved.push(t.clone());
                        }
                        matched = true;
                    }
                }
                if matched {
                    continue;
                }
                for part in split_re.split(dep) {
                    let clean = part.trim();
                    if clean.is_empty() {
                        continue;
                    }
                    if let Some(hit) = titles
                        .iter()
                        .find(|t| *t == clean || (clean.chars().count() >= 4 && t.contains(clean)))
                    {
                        if hit != &row.title && seen.insert(hit.clone()) {
                            resolved.push(hit.clone());
                        }
                        matched = true;
                    }
                }
                if !matched {
                    on_dropped(&row.title, dep);
                }
            }
            let mut next = row.clone();
            next.depends_on = resolved;
            next
        })
        .collect()
}

/// Computes a topological execution order over `tasks` using Kahn's algorithm.
///
/// Returns `None` when the dependency graph contains a cycle.
pub fn topological_order(tasks: &[PlannedTaskInput]) -> Option<Vec<PlannedTaskInput>> {
    let by_title: HashMap<&str, &PlannedTaskInput> =
        tasks.iter().map(|t| (t.title.as_str(), t)).collect();
    let mut in_degree: HashMap<&str, usize> = tasks.iter().map(|t| (t.title.as_str(), 0)).collect();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();

    for task in tasks {
        let mut unique_deps = HashSet::new();
        for dep in &task.depends_on_titles {
            if by_title.contains_key(dep.as_str()) && unique_deps.insert(dep.as_str()) {
                *in_degree.entry(task.title.as_str()).or_insert(0) += 1;
                dependents
                    .entry(dep.as_str())
                    .or_default()
                    .push(task.title.as_str());
            }
        }
    }

    let mut queue: VecDeque<&str> = tasks
        .iter()
        .filter(|t| in_degree.get(t.title.as_str()).copied().unwrap_or(0) == 0)
        .map(|t| t.title.as_str())
        .collect();

    let mut ordered = Vec::with_capacity(tasks.len());
    while let Some(title) = queue.pop_front() {
        if let Some(task) = by_title.get(title) {
            ordered.push((*task).clone());
        }
        if let Some(next_list) = dependents.get(title) {
            for next in next_list {
                if let Some(deg) = in_degree.get_mut(next) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(next);
                    }
                }
            }
        }
    }

    if ordered.len() == tasks.len() {
        Some(ordered)
    } else {
        None
    }
}

/// Returns `true` when the dependency graph of `tasks` contains a cycle.
pub fn has_cycle(tasks: &[PlannedTaskInput]) -> bool {
    topological_order(tasks).is_none()
}

/// Retains up to `max_tasks` tasks in topological order so every kept task retains all ancestors.
fn select_tasks_to_keep(tasks: &[PlannedTaskInput], max_tasks: usize) -> Vec<PlannedTaskInput> {
    let ordered = topological_order(tasks).unwrap_or_else(|| tasks.to_vec());
    let mut kept_titles: HashSet<String> = HashSet::new();
    for task in &ordered {
        if kept_titles.len() >= max_tasks {
            break;
        }
        kept_titles.insert(task.title.clone());
    }
    tasks
        .iter()
        .filter(|t| kept_titles.contains(&t.title))
        .cloned()
        .collect()
}

/// Validates a plan against enabled roles, unique titles, description length, valid
/// dependencies, and DAG acyclicity, trimming excess leaves above `max_tasks`.
pub fn validate_plan(
    tasks: &[PlannedTaskInput],
    available_roles: &[String],
    max_tasks: usize,
) -> AppResult<PlanResult> {
    if tasks.is_empty() {
        return Err(AppError::validation("Plan does not contain any tasks."));
    }
    let kept = if tasks.len() > max_tasks {
        select_tasks_to_keep(tasks, max_tasks)
    } else {
        tasks.to_vec()
    };
    let dropped = tasks.len().saturating_sub(kept.len());

    let available: HashSet<&str> = available_roles.iter().map(String::as_str).collect();
    let mut titles: HashSet<&str> = HashSet::new();

    for task in &kept {
        let title = task.title.trim();
        if title.is_empty() {
            return Err(AppError::validation("A planned task is missing a title."));
        }
        if !titles.insert(title) {
            return Err(AppError::validation(format!(
                "Duplicate task title in plan: \"{title}\"."
            )));
        }
        if !available.contains(task.assignee_role.as_str()) {
            let mut sorted: Vec<&str> = available.iter().copied().collect();
            sorted.sort_unstable();
            return Err(AppError::validation(format!(
                "Role \"{}\" is not enabled for this company. Enabled roles: {}.",
                task.assignee_role,
                sorted.join(", ")
            )));
        }
        if task.brief_md.trim().chars().count() < 10 {
            return Err(AppError::validation(format!(
                "Task \"{title}\" requires a clearer brief (at least 10 characters)."
            )));
        }
    }

    for task in &kept {
        for dep in &task.depends_on_titles {
            if dep == &task.title {
                return Err(AppError::validation(format!(
                    "Task \"{}\" cannot depend on itself.",
                    task.title
                )));
            }
            if !titles.contains(dep.as_str()) {
                return Err(AppError::validation(format!(
                    "Task \"{}\" depends on \"{dep}\", which does not exist in the plan.",
                    task.title
                )));
            }
        }
    }

    let ordered = topological_order(&kept).ok_or_else(|| {
        AppError::validation(
            "The plan contains a circular dependency. Reorder tasks so dependencies form a DAG.",
        )
    })?;

    Ok(PlanResult {
        tasks: kept
            .iter()
            .map(|t| PlannedTask {
                id: t.title.clone(),
                title: t.title.clone(),
                assignee_role: t.assignee_role.clone(),
                depends_on: t.depends_on_titles.clone(),
                deliverable_type: None,
            })
            .collect(),
        order: ordered.into_iter().map(|t| t.title).collect(),
        dropped: if dropped > 0 { Some(dropped) } else { None },
    })
}

/// Groups planned tasks by dependency depth so tasks in the same level can run concurrently.
pub fn plan_levels(tasks: &[PlannedTask]) -> Vec<Vec<PlannedTask>> {
    let by_title: HashMap<&str, &PlannedTask> =
        tasks.iter().map(|t| (t.title.as_str(), t)).collect();
    let mut depths: HashMap<String, usize> = HashMap::new();

    fn compute_depth(
        title: &str,
        by_title: &HashMap<&str, &PlannedTask>,
        depths: &mut HashMap<String, usize>,
        visiting: &mut HashSet<String>,
    ) -> usize {
        if let Some(&d) = depths.get(title) {
            return d;
        }
        if !visiting.insert(title.to_string()) {
            return 0;
        }
        let val = match by_title.get(title) {
            Some(task) if !task.depends_on.is_empty() => {
                1 + task
                    .depends_on
                    .iter()
                    .map(|dep| compute_depth(dep, by_title, depths, visiting))
                    .max()
                    .unwrap_or(0)
            }
            _ => 0,
        };
        visiting.remove(title);
        depths.insert(title.to_string(), val);
        val
    }

    let mut buckets: HashMap<usize, Vec<PlannedTask>> = HashMap::new();
    for task in tasks {
        let mut visiting = HashSet::new();
        let level = compute_depth(&task.title, &by_title, &mut depths, &mut visiting);
        buckets.entry(level).or_default().push(task.clone());
    }
    let mut keys: Vec<usize> = buckets.keys().copied().collect();
    keys.sort_unstable();
    keys.into_iter()
        .filter_map(|k| buckets.remove(&k))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_markdown_plan_table_with_numbered_dependencies() {
        let md = r#"
| # | Công việc | Chuyên môn | Phụ thuộc | Đầu ra |
|---|---|---|---|---|
| 1 | Nghiên cứu từ khóa ngành SaaS | market-research | không | Bộ 100 từ khóa phân cụm |
| 2 | Audit kỹ thuật website | seo-technical | 1 | Báo cáo lỗi crawl và Core Web Vitals |
| 3 | Viết 5 bài pillar chuẩn SEO | content-writer | 1 và 2 | 5 bản nháp bài viết > 2000 từ |
"#;
        let rows = parse_plan_table(md);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].title, "Nghiên cứu từ khóa ngành SaaS");
        assert_eq!(rows[1].depends_on, vec!["Nghiên cứu từ khóa ngành SaaS"]);
        assert_eq!(
            rows[2].depends_on,
            vec!["Nghiên cứu từ khóa ngành SaaS", "Audit kỹ thuật website"]
        );
    }

    #[test]
    fn validates_dag_and_rejects_cycles() {
        let available = vec!["market-research".to_string(), "content-writer".to_string()];
        let cyclic = vec![
            PlannedTaskInput {
                title: "Task A".into(),
                brief_md: "Do task A thoroughly".into(),
                assignee_role: "market-research".into(),
                depends_on_titles: vec!["Task B".into()],
            },
            PlannedTaskInput {
                title: "Task B".into(),
                brief_md: "Do task B thoroughly".into(),
                assignee_role: "content-writer".into(),
                depends_on_titles: vec!["Task A".into()],
            },
        ];
        assert!(validate_plan(&cyclic, &available, 10).is_err());

        let valid = vec![
            PlannedTaskInput {
                title: "Task A".into(),
                brief_md: "Do task A thoroughly".into(),
                assignee_role: "market-research".into(),
                depends_on_titles: vec![],
            },
            PlannedTaskInput {
                title: "Task B".into(),
                brief_md: "Do task B thoroughly".into(),
                assignee_role: "content-writer".into(),
                depends_on_titles: vec!["Task A".into()],
            },
        ];
        let plan = validate_plan(&valid, &available, 10).unwrap();
        assert_eq!(plan.order, vec!["Task A", "Task B"]);
        assert_eq!(plan_levels(&plan.tasks).len(), 2);
    }
}
