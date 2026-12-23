//! Smart selective figure filter (pure domain logic, zero I/O).
//!
//! Combines pixel dimensions, aspect ratios, cross-page SHA-256 repetition
//! detection, Docling picture classification labels, captions, and surrounding
//! section text so meaningful charts, architecture diagrams, and scientific
//! figures are retained while logos, hairlines, and decorative icons are dropped.

use std::collections::{BTreeMap, HashMap, HashSet};

use common_config::IngestionConfig;
use sha2::{Digest, Sha256};

use super::parser::ExtractedFigure;

const MIN_DIMENSION_PX: u32 = 48;
const COMPACT_DIMENSION_PX: u32 = 120;
const COMPACT_PAGE_AREA_BPS: u32 = 200;
const LARGE_PAGE_AREA_BPS: u32 = 500;
const MAX_ASPECT_RATIO: f64 = 10.0;
const REPEATED_PAGE_THRESHOLD: usize = 3;

const CLASSIFICATION_SKIP_LIST: &[&str] = &[
    "logo",
    "icon",
    "signature",
    "stamp",
    "qr_code",
    "bar_code",
    "decorative",
    "page_header",
    "page_footer",
];

const CLASSIFICATION_ALLOWLIST: &[&str] = &[
    "bar_chart",
    "line_chart",
    "pie_chart",
    "scatter_plot",
    "box_plot",
    "flow_chart",
    "block_diagram",
    "architecture_diagram",
    "chemistry_structure",
    "map",
    "engineering_drawing",
    "scientific_figure",
    "other_diagram",
];

const CONTEXT_KEYWORDS: &[&str] = &[
    "figure",
    "diagram",
    "chart",
    "graph",
    "architecture",
    "structure",
    "plot",
    "workflow",
    "pipeline",
    "scheme",
    "illustrated",
];

/// Outcome of running [`select_figures`] on a parsed document's figures.
#[derive(Debug, Clone, Default)]
pub struct FilterReport<'a> {
    /// Figures selected for vision captioning, in original document reading order.
    pub selected: Vec<&'a ExtractedFigure>,
    /// Counts of dropped figures grouped by static reason code for telemetry.
    pub skipped_by_reason: BTreeMap<&'static str, usize>,
}

impl<'a> FilterReport<'a> {
    fn record_skip(&mut self, reason: &'static str) {
        *self.skipped_by_reason.entry(reason).or_insert(0) += 1;
    }

    pub fn skipped_total(&self) -> usize {
        self.skipped_by_reason.values().sum()
    }
}

/// A single selected figure or a horizontally aligned compact strip of figures
/// (e.g. a row of rating badges or KPI cards) sharing the same page and section
/// that should be captioned together in one multimodal request and emitted as
/// one atomic figure chunk.
#[derive(Debug, Clone)]
pub struct FigureGroup<'a> {
    pub members: Vec<&'a ExtractedFigure>,
}

impl<'a> FigureGroup<'a> {
    pub fn primary(&self) -> &'a ExtractedFigure {
        self.members[0]
    }

    pub fn figure_index(&self) -> usize {
        self.members
            .iter()
            .map(|f| f.figure_index)
            .min()
            .unwrap_or(0)
    }
}

/// Outcome of running [`select_figure_groups`] on a parsed document's figures.
#[derive(Debug, Clone, Default)]
pub struct GroupedFilterReport<'a> {
    /// Selected figure groups for vision captioning, in document reading order.
    pub groups: Vec<FigureGroup<'a>>,
    /// Non-repeated body figures carrying metric/quantitative embedded OCR text
    /// that were dropped by `max_figures_cap` so the caller can still preserve
    /// their OCR text as fallback.
    pub capped_metric_figures: Vec<&'a ExtractedFigure>,
    /// Counts of dropped figures grouped by static reason code for telemetry.
    pub skipped_by_reason: BTreeMap<&'static str, usize>,
}

impl<'a> GroupedFilterReport<'a> {
    pub fn skipped_total(&self) -> usize {
        self.skipped_by_reason.values().sum()
    }
}

/// Returns `true` when `embedded_text` extracted by Docling inside a figure
/// contains quantitative/metric data (such as ratings `4.9/5`, years `2025`,
/// percentages, counts, or star symbols). Used to distinguish informational
/// rating badges / KPI tiles from purely decorative logos/icons.
pub fn has_metric_embedded_text(embedded_text: &[String]) -> bool {
    embedded_text.iter().any(|item| {
        let t = item.trim();
        t.len() >= 2
            && (t.bytes().any(|b| b.is_ascii_digit())
                || t.contains('★')
                || t.contains('☆')
                || t.contains('⭐'))
    })
}

fn cap_by_score<T>(
    items: &mut Vec<T>,
    max: usize,
    score: impl Fn(&T) -> u32,
    order: impl Fn(&T) -> usize,
) -> Vec<T> {
    if items.len() <= max {
        return Vec::new();
    }
    // Highest score first; tie-break by earlier document reading order.
    items.sort_by(|a, b| {
        score(b)
            .cmp(&score(a))
            .then_with(|| order(a).cmp(&order(b)))
    });
    let excess: Vec<T> = items.drain(max..).collect();
    // Restore exact document reading order.
    items.sort_by_key(order);
    excess
}

/// Selects meaningful figures from `figures` up to `cfg.vision_max_figures_per_doc`.
pub fn select_figures<'a>(
    figures: &'a [ExtractedFigure],
    cfg: &IngestionConfig,
) -> FilterReport<'a> {
    let mut report = FilterReport::default();
    if figures.is_empty() {
        return report;
    }

    let mut candidates = collect_scored_candidates(figures, cfg, &mut report);
    for _ in cap_by_score(
        &mut candidates,
        cfg.vision_max_figures_per_doc,
        |c| c.score,
        |c| c.fig.figure_index,
    ) {
        report.record_skip("max_figures_cap");
    }

    report.selected = candidates.into_iter().map(|c| c.fig).collect();
    report
}

/// Selects meaningful figures, grouping horizontally aligned compact body
/// figures (such as rating badge rows or KPI tiles) in the same `(page, heading_path)`
/// into single multi-image groups BEFORE enforcing `vision_max_figures_per_doc`.
pub fn select_figure_groups<'a>(
    figures: &'a [ExtractedFigure],
    cfg: &IngestionConfig,
) -> GroupedFilterReport<'a> {
    let mut flat_report = FilterReport::default();
    if figures.is_empty() {
        return GroupedFilterReport::default();
    }

    let candidates = collect_scored_candidates(figures, cfg, &mut flat_report);
    let mut scored_groups = group_compact_strips(candidates, cfg.vision_max_image_bytes);

    let mut capped_metric_figures = Vec::new();
    for dropped_g in cap_by_score(
        &mut scored_groups,
        cfg.vision_max_figures_per_doc,
        |g| g.score,
        |g| g.group.figure_index(),
    ) {
        for fig in dropped_g.group.members {
            flat_report.record_skip("max_figures_cap");
            if has_metric_embedded_text(&fig.embedded_text) {
                capped_metric_figures.push(fig);
            }
        }
    }

    GroupedFilterReport {
        groups: scored_groups.into_iter().map(|g| g.group).collect(),
        capped_metric_figures,
        skipped_by_reason: flat_report.skipped_by_reason,
    }
}

struct ScoredCandidate<'a> {
    fig: &'a ExtractedFigure,
    score: u32,
}

struct ScoredGroup<'a> {
    group: FigureGroup<'a>,
    score: u32,
}

fn collect_scored_candidates<'a>(
    figures: &'a [ExtractedFigure],
    cfg: &IngestionConfig,
    report: &mut FilterReport<'a>,
) -> Vec<ScoredCandidate<'a>> {
    // Pass 1: compute SHA-256 hashes and distinct-page counts for valid non-empty crops
    // so repeated logos/headers/watermarks (>= 3 distinct pages) are dropped on every page.
    let mut hashes: Vec<Option<[u8; 32]>> = Vec::with_capacity(figures.len());
    let mut pages_by_hash: HashMap<[u8; 32], HashSet<u32>> = HashMap::new();
    for fig in figures {
        if fig.image_bytes.is_empty() || fig.width_px == 0 || fig.height_px == 0 {
            hashes.push(None);
            continue;
        }
        let digest: [u8; 32] = Sha256::digest(&fig.image_bytes).into();
        pages_by_hash.entry(digest).or_default().insert(fig.page);
        hashes.push(Some(digest));
    }

    let mut seen_hashes: HashSet<[u8; 32]> = HashSet::new();
    let mut candidates: Vec<ScoredCandidate<'a>> = Vec::new();

    for (fig, hash_opt) in figures.iter().zip(hashes) {
        let Some(hash) = hash_opt else {
            report.record_skip("invalid_crop");
            continue;
        };

        if fig.image_bytes.len() > cfg.vision_max_image_bytes {
            report.record_skip("oversized_crop");
            continue;
        }

        if fig.width_px < MIN_DIMENSION_PX || fig.height_px < MIN_DIMENSION_PX {
            report.record_skip("micro_image");
            continue;
        }

        let aspect = fig.width_px as f64 / fig.height_px as f64;
        if aspect > MAX_ASPECT_RATIO || aspect < (1.0 / MAX_ASPECT_RATIO) {
            report.record_skip("extreme_aspect_ratio");
            continue;
        }

        let distinct_pages = pages_by_hash.get(&hash).map(|s| s.len()).unwrap_or(0);
        if distinct_pages >= REPEATED_PAGE_THRESHOLD {
            report.record_skip("repeated_across_pages");
            continue;
        }

        if !seen_hashes.insert(hash) {
            report.record_skip("duplicate_crop");
            continue;
        }

        let has_metric_text = has_metric_embedded_text(&fig.embedded_text);
        let norm_class = fig
            .classification
            .as_deref()
            .map(normalize_classification)
            .filter(|s| !s.is_empty());

        if let Some(label) = norm_class.as_deref() {
            if CLASSIFICATION_SKIP_LIST.contains(&label) {
                // Non-repeated body graphics classified as `logo` or `icon` can
                // actually be rating badges, KPI tiles, or dated award icons when
                // Docling extracted quantitative/metric OCR text inside their box.
                let metric_badge_override = has_metric_text && matches!(label, "logo" | "icon");
                if !metric_badge_override {
                    report.record_skip("classification_skip");
                    continue;
                }
            }
        }

        let in_allowlist = norm_class
            .as_deref()
            .is_some_and(|label| CLASSIFICATION_ALLOWLIST.contains(&label));
        let has_caption = fig.caption.as_deref().is_some_and(|c| !c.trim().is_empty());
        let has_context_ref = has_surrounding_figure_reference(&fig.surrounding_text);

        let is_compact = fig.width_px < COMPACT_DIMENSION_PX
            || fig.height_px < COMPACT_DIMENSION_PX
            || (fig.page_area_bps > 0 && fig.page_area_bps < COMPACT_PAGE_AREA_BPS);

        if is_compact && !(in_allowlist || has_caption || has_context_ref || has_metric_text) {
            report.record_skip("too_small_unlabeled");
            continue;
        }

        let mut score = 0u32;
        if in_allowlist {
            score += 4;
        }
        if has_metric_text {
            score += 4;
        }
        if has_caption {
            score += 3;
        }
        if has_context_ref {
            score += 2;
        }
        if fig.page_area_bps >= LARGE_PAGE_AREA_BPS {
            score += 2;
        }

        candidates.push(ScoredCandidate { fig, score });
    }

    candidates
}

fn is_strip_eligible(fig: &ExtractedFigure) -> bool {
    fig.bbox.is_some()
        && fig.width_px <= 320
        && fig.height_px <= 180
        && fig.page_area_bps > 0
        && fig.page_area_bps < 250
}

fn bboxes_share_horizontal_row(
    a: &super::parser::BoundingBox,
    b: &super::parser::BoundingBox,
) -> bool {
    if !a.coord_origin.eq_ignore_ascii_case(&b.coord_origin) {
        return false;
    }
    let (a_lo, a_hi) = (a.b.min(a.t), a.b.max(a.t));
    let (b_lo, b_hi) = (b.b.min(b.t), b.b.max(b.t));
    let overlap = a_hi.min(b_hi) - a_lo.max(b_lo);
    let min_h = (a_hi - a_lo).min(b_hi - b_lo).max(1e-6);
    overlap / min_h >= 0.50
}

fn group_compact_strips<'a>(
    candidates: Vec<ScoredCandidate<'a>>,
    max_group_bytes: usize,
) -> Vec<ScoredGroup<'a>> {
    const MAX_STRIP_MEMBERS: usize = 8;

    let mut groups: Vec<ScoredGroup<'a>> = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let mut merged = false;
        if let Some(cand_bbox) = is_strip_eligible(cand.fig)
            .then_some(cand.fig.bbox.as_ref())
            .flatten()
        {
            for existing in &mut groups {
                let first = existing.group.primary();
                let Some(first_bbox) = is_strip_eligible(first)
                    .then_some(first.bbox.as_ref())
                    .flatten()
                else {
                    continue;
                };
                if existing.group.members.len() >= MAX_STRIP_MEMBERS
                    || first.page != cand.fig.page
                    || first.heading_path != cand.fig.heading_path
                {
                    continue;
                }
                let group_bytes: usize = existing
                    .group
                    .members
                    .iter()
                    .map(|m| m.image_bytes.len())
                    .sum();
                if group_bytes.saturating_add(cand.fig.image_bytes.len()) > max_group_bytes {
                    continue;
                }
                if bboxes_share_horizontal_row(first_bbox, cand_bbox) {
                    existing.group.members.push(cand.fig);
                    existing.score = existing.score.max(cand.score);
                    merged = true;
                    break;
                }
            }
        }
        if !merged {
            groups.push(ScoredGroup {
                group: FigureGroup {
                    members: vec![cand.fig],
                },
                score: cand.score,
            });
        }
    }

    // Order strip members left-to-right by bbox.l so vision transcribes them in
    // natural reading order.
    for g in &mut groups {
        if g.group.members.len() > 1 {
            g.group.members.sort_by(|a, b| {
                let al = a.bbox.as_ref().map(|bb| bb.l).unwrap_or(0.0);
                let bl = b.bbox.as_ref().map(|bb| bb.l).unwrap_or(0.0);
                al.total_cmp(&bl)
                    .then_with(|| a.figure_index.cmp(&b.figure_index))
            });
        }
    }
    groups
}

fn normalize_classification(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

fn has_surrounding_figure_reference(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("as shown") || lower.contains("fig.") {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| CONTEXT_KEYWORDS.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> IngestionConfig {
        IngestionConfig::default()
    }

    fn make_fig(index: usize, page: u32, w: u32, h: u32, seed: u8) -> ExtractedFigure {
        ExtractedFigure {
            figure_id: format!("fig-{:03}", index + 1),
            figure_index: index,
            page,
            insert_after_section: index,
            heading: Some("1. Overview".into()),
            heading_path: vec!["Guide".into(), "1. Overview".into()],
            surrounding_text: "General background paragraph.".into(),
            caption: None,
            classification: None,
            embedded_text: Vec::new(),
            width_px: w,
            height_px: h,
            page_area_bps: 600,
            bbox: None,
            mime_type: "image/png".into(),
            image_bytes: vec![seed; 128],
        }
    }

    #[test]
    fn drops_invalid_oversized_micro_and_hairline_images() {
        let mut c = cfg();
        c.vision_max_image_bytes = 256;

        let mut empty = make_fig(0, 1, 200, 200, 1);
        empty.image_bytes.clear();

        let mut oversized = make_fig(1, 1, 400, 400, 2);
        oversized.image_bytes = vec![2; 512];

        let micro = make_fig(2, 1, 47, 100, 3);
        let hairline = make_fig(3, 1, 600, 48, 4); // aspect = 12.5 > 10.0

        let valid = make_fig(4, 1, 300, 200, 5);

        let figs = [empty, oversized, micro, hairline, valid];
        let report = select_figures(&figs, &c);
        assert_eq!(report.selected.len(), 1);
        assert_eq!(report.selected[0].figure_id, "fig-005");
        assert_eq!(report.skipped_by_reason.get("invalid_crop"), Some(&1));
        assert_eq!(report.skipped_by_reason.get("oversized_crop"), Some(&1));
        assert_eq!(report.skipped_by_reason.get("micro_image"), Some(&1));
        assert_eq!(
            report.skipped_by_reason.get("extreme_aspect_ratio"),
            Some(&1)
        );
    }

    #[test]
    fn drops_repeated_logo_across_three_or_more_pages_and_deduplicates_two_page_dup() {
        let logo_p1 = make_fig(0, 1, 200, 120, 42);
        let logo_p2 = make_fig(1, 2, 200, 120, 42);
        let logo_p3 = make_fig(2, 3, 200, 120, 42);

        let chart_p1 = make_fig(3, 1, 300, 200, 77);
        let chart_p2_dup = make_fig(4, 2, 300, 200, 77);

        let c = cfg();
        let figs = [logo_p1, logo_p2, logo_p3, chart_p1, chart_p2_dup];
        let report = select_figures(&figs, &c);
        assert_eq!(report.selected.len(), 1);
        assert_eq!(report.selected[0].figure_id, "fig-004");
        assert_eq!(
            report.skipped_by_reason.get("repeated_across_pages"),
            Some(&3)
        );
        assert_eq!(report.skipped_by_reason.get("duplicate_crop"), Some(&1));
    }

    #[test]
    fn respects_classification_skip_list_and_retains_compact_diagrams_via_overrides() {
        let mut badge = make_fig(0, 1, 250, 250, 1);
        badge.classification = Some("logo".into());

        // Compact 80x80 icon without caption, classification, or context ref -> dropped.
        let mut unlabeled_compact = make_fig(1, 1, 80, 80, 2);
        unlabeled_compact.page_area_bps = 150;

        // Compact 80x80 chemical structure retained via caption override.
        let mut captioned_compact = make_fig(2, 2, 80, 80, 3);
        captioned_compact.page_area_bps = 150;
        captioned_compact.caption = Some("Figure 2: Benzene ring structure".into());

        // Compact 80x80 architecture diagram retained via surrounding text override.
        let mut context_compact = make_fig(3, 3, 80, 80, 4);
        context_compact.page_area_bps = 150;
        context_compact.surrounding_text =
            "The service topology is illustrated in the architecture diagram below.".into();

        // Compact 80x80 chart retained via Docling classification allowlist.
        let mut classified_compact = make_fig(4, 4, 80, 80, 5);
        classified_compact.page_area_bps = 120;
        classified_compact.classification = Some("bar_chart".into());

        // Ensure "config" does NOT falsely trigger "fig" surrounding text match.
        let mut config_compact = make_fig(5, 5, 80, 80, 6);
        config_compact.page_area_bps = 120;
        config_compact.surrounding_text = "Set the config option to true.".into();

        let c = cfg();
        let figs = [
            badge,
            unlabeled_compact,
            captioned_compact,
            context_compact,
            classified_compact,
            config_compact,
        ];
        let report = select_figures(&figs, &c);
        let ids: Vec<&str> = report
            .selected
            .iter()
            .map(|f| f.figure_id.as_str())
            .collect();
        assert_eq!(ids, vec!["fig-003", "fig-004", "fig-005"]);
        assert_eq!(
            report.skipped_by_reason.get("classification_skip"),
            Some(&1)
        );
        assert_eq!(
            report.skipped_by_reason.get("too_small_unlabeled"),
            Some(&2)
        );
    }

    #[test]
    fn enforces_prioritized_safety_cap_while_preserving_reading_order() {
        let mut c = cfg();
        c.vision_max_figures_per_doc = 3;

        // 5 figures: indices 1, 3, 4 have highest scores; must return in order [1, 3, 4].
        let mut f0 = make_fig(0, 1, 300, 300, 10);
        f0.page_area_bps = 300; // score 0

        let mut f1 = make_fig(1, 2, 300, 300, 11);
        f1.caption = Some("Figure 1: Revenue".into()); // score 3 + 2 = 5

        let mut f2 = make_fig(2, 3, 300, 300, 12);
        f2.page_area_bps = 400; // score 0

        let mut f3 = make_fig(3, 4, 300, 300, 13);
        f3.classification = Some("architecture_diagram".into()); // score 4 + 2 = 6

        let mut f4 = make_fig(4, 5, 300, 300, 14);
        f4.surrounding_text = "As shown in the chart above, latency drops.".into(); // score 2 + 2 = 4

        let figs = [f0, f1, f2, f3, f4];
        let report = select_figures(&figs, &c);
        let ids: Vec<&str> = report
            .selected
            .iter()
            .map(|f| f.figure_id.as_str())
            .collect();
        assert_eq!(ids, vec!["fig-002", "fig-004", "fig-005"]);
        assert_eq!(report.skipped_by_reason.get("max_figures_cap"), Some(&2));
    }

    #[test]
    fn retains_metric_badges_despite_logo_classification_and_groups_horizontal_strips() {
        let bbox = |l: f64, r: f64| super::super::parser::BoundingBox {
            l,
            t: 690.0,
            r,
            b: 652.0,
            coord_origin: "BOTTOMLEFT".into(),
        };

        // Plain decorative logo (no metric text) -> still skipped!
        let mut plain_logo = make_fig(0, 4, 120, 70, 1);
        plain_logo.classification = Some("logo".into());
        plain_logo.page_area_bps = 45;

        // Three rating badges on the same horizontal row, classified as logo/icon,
        // carrying numeric rating embedded_text -> retained & grouped into 1 strip!
        let mut b1 = make_fig(1, 4, 125, 72, 2);
        b1.heading = Some("Client Trust & Reputation".into());
        b1.heading_path = vec!["Client Trust & Reputation".into()];
        b1.classification = Some("logo".into());
        b1.page_area_bps = 45;
        b1.bbox = Some(bbox(95.0, 158.0));
        b1.embedded_text = vec!["★4.9/5".into()];

        let mut b2 = make_fig(2, 4, 153, 70, 3);
        b2.heading = Some("Client Trust & Reputation".into());
        b2.heading_path = vec!["Client Trust & Reputation".into()];
        b2.classification = Some("logo".into());
        b2.page_area_bps = 53;
        b2.bbox = Some(bbox(176.0, 252.0));
        b2.embedded_text = vec!["TechBehemoths".into(), "★5.0/5".into()];

        let mut b3 = make_fig(3, 4, 93, 80, 4);
        b3.heading = Some("Client Trust & Reputation".into());
        b3.heading_path = vec!["Client Trust & Reputation".into()];
        b3.classification = Some("icon".into());
        b3.page_area_bps = 37;
        b3.bbox = Some(bbox(457.0, 503.0));
        b3.embedded_text = vec!["THEMANIFEST".into(), "★4.9/5".into()];

        let figs = [plain_logo, b3, b1, b2];
        let report = select_figure_groups(&figs, &cfg());
        assert_eq!(
            report.skipped_by_reason.get("classification_skip"),
            Some(&1)
        );
        assert_eq!(
            report.groups.len(),
            1,
            "all 3 horizontal badges form 1 strip"
        );
        let order: Vec<&str> = report.groups[0]
            .members
            .iter()
            .map(|f| f.figure_id.as_str())
            .collect();
        // Sorted left-to-right by bbox.l
        assert_eq!(order, vec!["fig-002", "fig-003", "fig-004"]);
    }
}
