//! Pure mapper from `DoclingDocument` JSON (`document.json_content`) into
//! [`ParsedDocument`]. Zero I/O.

use std::collections::{HashMap, HashSet};

use base64::Engine as _;
use serde::Deserialize;

use super::normalize::{normalize, normalize_newlines, strip_control_chars};
use super::parser::{
    BoundingBox, ElementType, ExtractedFigure, ParseError, ParseLimits, ParsedDocument, Section,
    SourceType,
};

const MAX_SURROUNDING_CHARS: usize = 400;
const MAX_REF_DEPTH: usize = 32;

#[derive(Debug, Deserialize)]
pub struct DoclingConvertResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub errors: Vec<serde_json::Value>,
    pub document: Option<DoclingExportedDocument>,
}

#[derive(Debug, Deserialize)]
pub struct DoclingExportedDocument {
    pub json_content: Option<DoclingDocument>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingDocument {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub body: DoclingGroup,
    #[serde(default)]
    pub groups: Vec<DoclingGroup>,
    #[serde(default)]
    pub texts: Vec<DoclingText>,
    #[serde(default)]
    pub tables: Vec<DoclingTable>,
    #[serde(default)]
    pub pictures: Vec<DoclingPicture>,
    #[serde(default)]
    pub pages: HashMap<String, DoclingPage>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingRef {
    #[serde(rename = "$ref", default)]
    pub ref_path: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingGroup {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub content_layer: Option<String>,
    #[serde(default)]
    pub children: Vec<DoclingRef>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingProv {
    #[serde(default)]
    pub page_no: u32,
    #[serde(default)]
    pub bbox: Option<DoclingBbox>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DoclingBbox {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
    #[serde(default = "default_coord_origin")]
    pub coord_origin: String,
}

fn default_coord_origin() -> String {
    "BOTTOMLEFT".to_owned()
}

impl From<&DoclingBbox> for BoundingBox {
    fn from(b: &DoclingBbox) -> Self {
        Self {
            l: b.l,
            t: b.t,
            r: b.r,
            b: b.b,
            coord_origin: b.coord_origin.clone(),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingText {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub content_layer: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub level: Option<u8>,
    #[serde(default)]
    pub marker: Option<String>,
    #[serde(default)]
    pub prov: Vec<DoclingProv>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingTable {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub content_layer: Option<String>,
    #[serde(default)]
    pub prov: Vec<DoclingProv>,
    #[serde(default)]
    pub captions: Vec<DoclingRef>,
    #[serde(default)]
    pub footnotes: Vec<DoclingRef>,
    #[serde(default)]
    pub children: Vec<DoclingRef>,
    #[serde(default)]
    pub data: Option<DoclingTableData>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingTableData {
    #[serde(default)]
    pub num_rows: usize,
    #[serde(default)]
    pub num_cols: usize,
    #[serde(default)]
    pub table_cells: Vec<DoclingTableCell>,
    #[serde(default)]
    pub grid: Vec<Vec<GridCellEntry>>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum GridCellEntry {
    Cell(DoclingTableCell),
    Ref(DoclingRef),
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DoclingTableCell {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub col_span: usize,
    #[serde(default)]
    pub start_row_offset_idx: usize,
    #[serde(default)]
    pub end_row_offset_idx: usize,
    #[serde(default)]
    pub start_col_offset_idx: usize,
    #[serde(default)]
    pub end_col_offset_idx: usize,
    #[serde(default)]
    pub column_header: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingPicture {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub content_layer: Option<String>,
    #[serde(default)]
    pub prov: Vec<DoclingProv>,
    #[serde(default)]
    pub captions: Vec<DoclingRef>,
    #[serde(default)]
    pub children: Vec<DoclingRef>,
    #[serde(default)]
    pub annotations: Vec<serde_json::Value>,
    #[serde(default)]
    pub image: Option<DoclingImageRef>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingImageRef {
    #[serde(default)]
    pub mimetype: Option<String>,
    #[serde(default)]
    pub size: Option<DoclingSize>,
    #[serde(default)]
    pub uri: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingSize {
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
}

#[derive(Debug, Deserialize, Default)]
pub struct DoclingPage {
    #[serde(default)]
    pub size: Option<DoclingSize>,
}

/// Converts a parsed [`DoclingDocument`] into [`ParsedDocument`].
pub fn map_docling_document(
    doc: &DoclingDocument,
    limits: &ParseLimits,
    include_images: bool,
) -> Result<ParsedDocument, ParseError> {
    // Track caption/footnote/child $refs claimed by tables/pictures so we don't
    // emit them a second time as standalone orphan prose paragraphs.
    let mut claimed_captions: HashSet<String> = HashSet::new();
    for t in &doc.tables {
        for c in t
            .captions
            .iter()
            .chain(t.footnotes.iter())
            .chain(t.children.iter())
        {
            if !c.ref_path.is_empty() {
                claimed_captions.insert(c.ref_path.clone());
            }
        }
    }
    for p in &doc.pictures {
        for c in &p.captions {
            if !c.ref_path.is_empty() {
                claimed_captions.insert(c.ref_path.clone());
            }
        }
    }

    let (repeated_furniture_pictures, furniture_bboxes_by_page) =
        detect_repeated_margin_furniture(doc);
    let ordered_refs = repair_page_vertical_order(doc, &repeated_furniture_pictures);

    let mut mapper = MapperState::new(
        doc,
        limits,
        include_images,
        claimed_captions,
        repeated_furniture_pictures,
        furniture_bboxes_by_page,
    );
    for ref_path in &ordered_refs {
        mapper.visit_ref(ref_path, 0)?;
    }
    mapper.flush_prose();

    let char_count: usize = mapper.sections.iter().map(|s| s.text.chars().count()).sum();
    if char_count > limits.max_chars {
        return Err(ParseError::TooLarge);
    }
    if mapper.sections.is_empty() && (!include_images || mapper.figures.is_empty()) {
        return Err(ParseError::Empty);
    }

    let parser_version = if doc.version.trim().is_empty() {
        "docling".to_owned()
    } else {
        format!("docling-{}", doc.version.trim())
    };

    Ok(ParsedDocument {
        sections: mapper.sections,
        char_count,
        parser_name: "docling".to_owned(),
        parser_version,
        figures: mapper.figures,
    })
}

#[derive(Debug, Clone, Copy)]
struct NormBox {
    l: f64,
    top: f64,
    r: f64,
    bot: f64,
}

impl NormBox {
    fn from_docling(bbox: &DoclingBbox, page: &DoclingPage) -> Option<Self> {
        let size = page.size.as_ref()?;
        if size.width <= 0.0
            || size.height <= 0.0
            || !size.width.is_finite()
            || !size.height.is_finite()
        {
            return None;
        }
        let l = (bbox.l.min(bbox.r) / size.width).clamp(0.0, 1.0);
        let r = (bbox.l.max(bbox.r) / size.width).clamp(0.0, 1.0);
        let (top, bot) = if bbox.coord_origin.eq_ignore_ascii_case("TOPLEFT") {
            (
                (bbox.t.min(bbox.b) / size.height).clamp(0.0, 1.0),
                (bbox.t.max(bbox.b) / size.height).clamp(0.0, 1.0),
            )
        } else {
            // BOTTOMLEFT default
            (
                ((size.height - bbox.t.max(bbox.b)) / size.height).clamp(0.0, 1.0),
                ((size.height - bbox.t.min(bbox.b)) / size.height).clamp(0.0, 1.0),
            )
        };
        Some(Self { l, top, r, bot })
    }

    fn overlaps_padded(&self, other: &Self, pad: f64) -> bool {
        self.l <= other.r + pad
            && self.r + pad >= other.l
            && self.top <= other.bot + pad
            && self.bot + pad >= other.top
    }
}

/// Identifies small pictures repeated at the same normalized top/bottom margin
/// position across >= 3 distinct pages (e.g. corporate header/footer corner logos)
/// so both the decorative icons and tiny overlapping OCR ghosts (such as `"0"`)
/// are stripped cleanly even when pixel crops vary by 1-2px across pages.
fn detect_repeated_margin_furniture(
    doc: &DoclingDocument,
) -> (HashSet<usize>, HashMap<u32, Vec<NormBox>>) {
    const MARGIN_BAND: f64 = 0.15;
    const MAX_MARGIN_LOGO_AREA_BPS: u32 = 150;
    const REPEATED_PAGES_MIN: usize = 3;

    type BucketKey = (i32, i32, i32, i32);
    let mut bucket_pages: HashMap<BucketKey, HashSet<u32>> = HashMap::new();
    let mut candidates: Vec<(usize, u32, BucketKey, NormBox)> = Vec::new();

    for (idx, pic) in doc.pictures.iter().enumerate() {
        let (Some(page_no), Some(nb)) = prov_page_and_box(doc, &pic.prov) else {
            continue;
        };
        let area_bps = ((nb.r - nb.l) * (nb.bot - nb.top) * 10_000.0).round() as u32;
        if area_bps == 0 || area_bps > MAX_MARGIN_LOGO_AREA_BPS {
            continue;
        }
        let in_margin = nb.bot <= MARGIN_BAND || nb.top >= (1.0 - MARGIN_BAND);
        if !in_margin {
            continue;
        }
        let key = (
            (nb.l * 25.0).round() as i32,
            (nb.top * 25.0).round() as i32,
            (nb.r * 25.0).round() as i32,
            (nb.bot * 25.0).round() as i32,
        );
        bucket_pages.entry(key).or_default().insert(page_no);
        candidates.push((idx, page_no, key, nb));
    }

    let mut repeated_pics = HashSet::new();
    let mut boxes_by_page: HashMap<u32, Vec<NormBox>> = HashMap::new();
    for (idx, page_no, key, nb) in candidates {
        if bucket_pages
            .get(&key)
            .is_some_and(|pages| pages.len() >= REPEATED_PAGES_MIN)
        {
            repeated_pics.insert(idx);
            boxes_by_page.entry(page_no).or_default().push(nb);
        }
    }
    (repeated_pics, boxes_by_page)
}

#[derive(Debug, Clone)]
struct BodyItemGeom {
    orig_idx: usize,
    ref_path: String,
    page: Option<u32>,
    norm_box: Option<NormBox>,
    is_header: bool,
    is_furniture: bool,
}

fn prov_page_and_box(
    doc: &DoclingDocument,
    prov: &[DoclingProv],
) -> (Option<u32>, Option<NormBox>) {
    let page = prov_page(prov);
    let nb = page
        .and_then(|p| doc.pages.get(&p.to_string()))
        .and_then(|pg| {
            prov.first()
                .and_then(|pr| pr.bbox.as_ref())
                .and_then(|b| NormBox::from_docling(b, pg))
        });
    (page, nb)
}

fn ref_page_and_geom(
    doc: &DoclingDocument,
    ref_path: &str,
    repeated_furniture_pictures: &HashSet<usize>,
) -> (Option<u32>, Option<NormBox>, bool, bool) {
    if let Some(idx) = parse_ref_index(ref_path, "#/texts/") {
        if let Some(t) = doc.texts.get(idx) {
            let (page, nb) = prov_page_and_box(doc, &t.prov);
            let furn = is_furniture(t.content_layer.as_deref(), t.label.as_deref());
            let is_hdr = matches!(t.label.as_deref(), Some("title" | "section_header")) && !furn;
            return (page, nb, is_hdr, furn);
        }
    } else if let Some(idx) = parse_ref_index(ref_path, "#/tables/") {
        if let Some(t) = doc.tables.get(idx) {
            let (page, nb) = prov_page_and_box(doc, &t.prov);
            let furn = is_furniture(t.content_layer.as_deref(), t.label.as_deref());
            return (page, nb, false, furn);
        }
    } else if let Some(idx) = parse_ref_index(ref_path, "#/pictures/") {
        if let Some(p) = doc.pictures.get(idx) {
            let (page, nb) = prov_page_and_box(doc, &p.prov);
            let furn = is_furniture(p.content_layer.as_deref(), p.label.as_deref())
                || repeated_furniture_pictures.contains(&idx);
            return (page, nb, false, furn);
        }
    } else if let Some(idx) = parse_ref_index(ref_path, "#/groups/") {
        if let Some(g) = doc.groups.get(idx) {
            let furn = is_furniture(g.content_layer.as_deref(), g.label.as_deref());
            for child in &g.children {
                let (pg, nb, _, _) =
                    ref_page_and_geom(doc, &child.ref_path, repeated_furniture_pictures);
                if pg.is_some() {
                    return (pg, nb, false, furn);
                }
            }
            return (None, None, false, furn);
        }
    }
    (None, None, false, false)
}

/// Repairs Docling reading-order inversions on single-column-header pages
/// where elements from a horizontal row near the top of a page are emitted
/// after lower section headers on the same page (e.g. a 5-badge horizontal
/// strip whose rightmost badges appear after subsequent sections).
///
/// Multi-column pages (where section headers appear in right columns with
/// `nx_l >= 0.30`) are left completely untouched.
fn repair_page_vertical_order(
    doc: &DoclingDocument,
    repeated_furniture_pictures: &HashSet<usize>,
) -> Vec<String> {
    let items: Vec<BodyItemGeom> = doc
        .body
        .children
        .iter()
        .enumerate()
        .map(|(orig_idx, c)| {
            let (page, norm_box, is_header, is_furniture) =
                ref_page_and_geom(doc, &c.ref_path, repeated_furniture_pictures);
            BodyItemGeom {
                orig_idx,
                ref_path: c.ref_path.clone(),
                page,
                norm_box,
                is_header,
                is_furniture,
            }
        })
        .collect();

    let mut out = Vec::with_capacity(items.len());
    let mut i = 0usize;
    while i < items.len() {
        let cur_page = items[i].page;
        let mut j = i + 1;
        if cur_page.is_some() {
            while j < items.len() && items[j].page == cur_page {
                j += 1;
            }
        }
        let slice = &items[i..j];
        match cur_page.and_then(|_| find_reparable_headers(slice)) {
            Some(headers) => out.extend(reorder_single_column_page(slice, &headers)),
            None => out.extend(slice.iter().map(|it| it.ref_path.clone())),
        }
        i = j;
    }
    out
}

fn find_reparable_headers(slice: &[BodyItemGeom]) -> Option<Vec<(usize, NormBox)>> {
    let headers: Vec<(usize, NormBox)> = slice
        .iter()
        .enumerate()
        .filter_map(|(pos, it)| (it.is_header && !it.is_furniture).then_some((pos, it.norm_box?)))
        .collect();
    if headers.len() < 2
        || !headers.iter().all(|(_, nb)| nb.l < 0.30)
        || !headers.windows(2).all(|w| w[0].1.top <= w[1].1.top + 0.002)
    {
        return None;
    }
    // Repair ONLY when at least one non-furniture item appears after an earlier
    // header yet sits strictly above that header vertically.
    let has_inversion = slice.iter().enumerate().any(|(pos, it)| {
        !it.is_furniture
            && !it.is_header
            && it.norm_box.is_some_and(|nb| {
                headers
                    .iter()
                    .any(|(h_pos, h_nb)| *h_pos < pos && nb.bot < h_nb.top + 0.005)
            })
    });
    has_inversion.then_some(headers)
}

fn reorder_single_column_page(slice: &[BodyItemGeom], headers: &[(usize, NormBox)]) -> Vec<String> {
    // Band 0 = items above the first header; Band k+1 = items belonging to header k.
    let mut bands: Vec<Vec<&BodyItemGeom>> = vec![Vec::new(); headers.len() + 1];
    let mut current_band = 0usize;

    for (pos, it) in slice.iter().enumerate() {
        if it.is_header {
            if let Some(h_idx) = headers.iter().position(|(p, _)| *p == pos) {
                current_band = h_idx + 1;
                bands[current_band].push(it);
                continue;
            }
        }
        if it.is_furniture {
            bands[current_band].push(it);
            continue;
        }
        if let Some(nb) = it.norm_box {
            let mut target_band = 0usize;
            for (h_idx, (_, h_nb)) in headers.iter().enumerate() {
                if h_nb.top <= nb.top + 0.01 {
                    target_band = h_idx + 1;
                }
            }
            bands[target_band].push(it);
        } else {
            bands[current_band].push(it);
        }
    }

    let mut out = Vec::with_capacity(slice.len());
    for band in bands {
        // Keep headers at the front of their band, then sort body elements
        // top-to-bottom by visual row and left-to-right within each row.
        let mut hdrs: Vec<&BodyItemGeom> = Vec::new();
        let mut body: Vec<&BodyItemGeom> = Vec::new();
        for it in band {
            if it.is_header {
                hdrs.push(it);
            } else {
                body.push(it);
            }
        }
        out.extend(hdrs.into_iter().map(|it| it.ref_path.clone()));

        // Two-step transitive row clustering:
        // 1. Sort positioned non-furniture items top-to-bottom (strict total order).
        // 2. Group consecutive items whose vertical interval overlaps the row
        //    anchor by >= 40% of the shorter height, then sort each row left-to-right.
        let mut positioned: Vec<(&BodyItemGeom, NormBox)> = Vec::new();
        let mut unpositioned: Vec<&BodyItemGeom> = Vec::new();
        for it in body {
            match it.norm_box {
                Some(nb) if !it.is_furniture => positioned.push((it, nb)),
                _ => unpositioned.push(it),
            }
        }
        positioned.sort_by(|(a, na), (b, nb)| {
            na.top
                .total_cmp(&nb.top)
                .then_with(|| na.l.total_cmp(&nb.l))
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        });

        let mut rows: Vec<(NormBox, Vec<(&BodyItemGeom, NormBox)>)> = Vec::new();
        for (it, nb) in positioned {
            let same_row = rows.last().is_some_and(|(anchor, _)| {
                let overlap = anchor.bot.min(nb.bot) - anchor.top.max(nb.top);
                let min_h = (anchor.bot - anchor.top).min(nb.bot - nb.top).max(1e-6);
                overlap / min_h >= 0.40
            });
            if same_row {
                if let Some((_, row)) = rows.last_mut() {
                    row.push((it, nb));
                }
            } else {
                rows.push((nb, vec![(it, nb)]));
            }
        }
        for (_, mut row) in rows {
            row.sort_by(|(a, na), (b, nb)| {
                na.l.total_cmp(&nb.l)
                    .then_with(|| a.orig_idx.cmp(&b.orig_idx))
            });
            out.extend(row.into_iter().map(|(it, _)| it.ref_path.clone()));
        }
        unpositioned.sort_by_key(|it| it.orig_idx);
        out.extend(unpositioned.into_iter().map(|it| it.ref_path.clone()));
    }
    out
}

#[derive(Debug, Clone)]
struct LastTableCtx {
    heading_path: Vec<String>,
    num_cols: usize,
    header_cells: Vec<String>,
    last_section_idx: usize,
    page: Option<u32>,
}

struct MapperState<'a> {
    doc: &'a DoclingDocument,
    limits: &'a ParseLimits,
    include_images: bool,
    claimed_captions: HashSet<String>,
    repeated_furniture_pictures: HashSet<usize>,
    furniture_bboxes_by_page: HashMap<u32, Vec<NormBox>>,
    visited_refs: HashSet<String>,
    sections: Vec<Section>,
    figures: Vec<ExtractedFigure>,
    heading_stack: Vec<(u8, String)>,
    prose_buf: String,
    prose_page: Option<u32>,
    has_body: bool,
    pending_heading_line: Option<String>,
    last_table_ctx: Option<LastTableCtx>,
    running_chars: usize,
}

impl<'a> MapperState<'a> {
    fn new(
        doc: &'a DoclingDocument,
        limits: &'a ParseLimits,
        include_images: bool,
        claimed_captions: HashSet<String>,
        repeated_furniture_pictures: HashSet<usize>,
        furniture_bboxes_by_page: HashMap<u32, Vec<NormBox>>,
    ) -> Self {
        Self {
            doc,
            limits,
            include_images,
            claimed_captions,
            repeated_furniture_pictures,
            furniture_bboxes_by_page,
            visited_refs: HashSet::new(),
            sections: Vec::new(),
            figures: Vec::new(),
            heading_stack: Vec::new(),
            prose_buf: String::new(),
            prose_page: None,
            has_body: false,
            pending_heading_line: None,
            last_table_ctx: None,
            running_chars: 0,
        }
    }

    fn current_heading_meta(&self) -> (Option<String>, Vec<String>, Option<u8>) {
        let heading = self.heading_stack.last().map(|(_, t)| t.clone());
        let path: Vec<String> = self.heading_stack.iter().map(|(_, t)| t.clone()).collect();
        let level = self.heading_stack.last().map(|(l, _)| *l);
        (heading, path, level)
    }

    fn push_heading(&mut self, level: u8, title: String) {
        while self.heading_stack.last().is_some_and(|(l, _)| *l >= level) {
            self.heading_stack.pop();
        }
        self.heading_stack.push((level, title));
    }

    fn track_chars(&mut self, added: &str) -> Result<(), ParseError> {
        self.running_chars = self.running_chars.saturating_add(added.chars().count());
        if self.running_chars > self.limits.max_chars.saturating_mul(2) {
            return Err(ParseError::TooLarge);
        }
        Ok(())
    }

    fn flush_prose(&mut self) {
        if !self.has_body {
            self.prose_buf.clear();
            self.prose_page = None;
            return;
        }
        let cleaned = normalize(
            &strip_control_chars(&normalize_newlines(&self.prose_buf)),
            false,
        );
        self.prose_buf.clear();
        let page = self.prose_page.take();
        self.has_body = false;
        self.pending_heading_line = None;
        if cleaned.is_empty() {
            return;
        }
        let (heading, heading_path, heading_level) = self.current_heading_meta();
        self.sections.push(Section {
            text: cleaned,
            page,
            heading,
            heading_path,
            heading_level,
            element_type: ElementType::Text,
            source_type: SourceType::Extracted,
            figure_id: None,
            caption: None,
            bbox: None,
        });
    }

    fn visit_ref(&mut self, ref_path: &str, depth: usize) -> Result<(), ParseError> {
        if depth > MAX_REF_DEPTH || ref_path.is_empty() {
            return Ok(());
        }
        if !self.visited_refs.insert(ref_path.to_owned()) {
            return Ok(());
        }

        if let Some(idx) = parse_ref_index(ref_path, "#/texts/") {
            if let Some(item) = self.doc.texts.get(idx) {
                self.handle_text(ref_path, item)?;
            }
        } else if let Some(idx) = parse_ref_index(ref_path, "#/tables/") {
            if let Some(table) = self.doc.tables.get(idx) {
                self.handle_table(table)?;
            }
        } else if let Some(idx) = parse_ref_index(ref_path, "#/pictures/") {
            if let Some(picture) = self.doc.pictures.get(idx) {
                self.handle_picture(idx, picture)?;
            }
        } else if let Some(idx) = parse_ref_index(ref_path, "#/groups/") {
            if let Some(group) = self.doc.groups.get(idx) {
                if is_furniture(group.content_layer.as_deref(), group.label.as_deref()) {
                    return Ok(());
                }
                for child in &group.children {
                    self.visit_ref(&child.ref_path, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn handle_text(&mut self, ref_path: &str, item: &DoclingText) -> Result<(), ParseError> {
        if is_furniture(item.content_layer.as_deref(), item.label.as_deref()) {
            return Ok(());
        }
        let label = item.label.as_deref().unwrap_or("paragraph");
        if matches!(label, "caption" | "footnote") && self.claimed_captions.contains(ref_path) {
            return Ok(());
        }

        let clean_text = clean_inline_text(&item.text);
        if clean_text.is_empty() {
            return Ok(());
        }

        let page = prov_page(&item.prov);
        if let Some(p) = page {
            if p > self.limits.max_pdf_pages {
                return Err(ParseError::TooManyPages);
            }
            if self.is_margin_furniture_ocr_noise(p, &item.prov, &clean_text) {
                return Ok(());
            }
        }

        if label == "title" || label == "section_header" {
            // If Docling misclassified a mid-sequence lettered list item (e.g. `e. ...`,
            // `f. ...` immediately following `d. ...` in the active section body) as a
            // `section_header`, keep it as a sub-item inside the owning section so list
            // stages are never amputated into detached orphan chunks.
            if label == "section_header"
                && self.has_body
                && is_continuation_lettered_subitem(&clean_text, &self.prose_buf)
            {
                self.track_chars(&clean_text)?;
                if !self.prose_buf.is_empty() {
                    self.prose_buf.push('\n');
                }
                self.prose_buf.push_str(&clean_text);
                self.has_body = true;
                return Ok(());
            }

            let level = infer_heading_level(label, &clean_text, item.level, &self.heading_stack);
            let is_container_parent = !self.has_body
                && self
                    .heading_stack
                    .last()
                    .is_some_and(|(cur_lvl, _)| *cur_lvl < level);
            if is_container_parent {
                self.prose_buf.clear();
                self.prose_page = None;
            } else {
                self.flush_prose();
            }
            self.last_table_ctx = None;
            self.push_heading(level, clean_text.clone());
            let hashes = "#".repeat(level as usize);
            let heading_md = format!("{hashes} {clean_text}");
            self.track_chars(&heading_md)?;
            self.prose_buf.push_str(&heading_md);
            self.prose_page = page;
            self.has_body = false;
            self.pending_heading_line = Some(heading_md);
            return Ok(());
        }

        // Body text item breaks multi-page table continuation context.
        self.last_table_ctx = None;

        // Body text item: flush if page changed while keeping active heading stack.
        if self.has_body && self.prose_page.is_some() && page.is_some() && self.prose_page != page {
            self.flush_prose();
        }
        if self.prose_page.is_none() {
            self.prose_page = page;
        }

        let formatted = if label == "list_item" {
            let marker = item.marker.as_deref().map(str::trim).unwrap_or("");
            if !marker.is_empty() && !clean_text.starts_with(marker) {
                format!("{marker} {clean_text}")
            } else {
                clean_text
            }
        } else if label == "code" {
            format!(
                "```\n{}\n```",
                strip_control_chars(&normalize_newlines(&item.text)).trim()
            )
        } else {
            clean_text
        };

        self.track_chars(&formatted)?;
        if !self.prose_buf.is_empty() {
            let sep = if label == "list_item" && self.has_body {
                "\n"
            } else {
                "\n\n"
            };
            self.prose_buf.push_str(sep);
        }
        self.prose_buf.push_str(&formatted);
        self.has_body = true;
        Ok(())
    }

    fn is_margin_furniture_ocr_noise(
        &self,
        page: u32,
        prov: &[DoclingProv],
        clean_text: &str,
    ) -> bool {
        if clean_text.chars().count() > 2 {
            return false;
        }
        let Some(furn_boxes) = self.furniture_bboxes_by_page.get(&page) else {
            return false;
        };
        let (_, Some(nb)) = prov_page_and_box(self.doc, prov) else {
            return false;
        };
        furn_boxes.iter().any(|fb| nb.overlaps_padded(fb, 0.025))
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_table_section(
        &mut self,
        pending_heading: Option<&str>,
        banner_heading: Option<&str>,
        body_caption: Option<&str>,
        md_table: String,
        page: Option<u32>,
        section_caption: Option<String>,
        bbox: Option<BoundingBox>,
        num_cols: usize,
        header_cells: Vec<String>,
    ) -> Result<usize, ParseError> {
        let mut parts = Vec::new();
        if let Some(h) = pending_heading {
            parts.push(h.to_owned());
        }
        if let Some(bh) = banner_heading {
            parts.push(bh.to_owned());
        }
        if let Some(cap) = body_caption {
            parts.push(cap.to_owned());
        }
        parts.push(md_table);
        let text = parts.join("\n\n");
        self.track_chars(&text)?;

        let (heading, heading_path, heading_level) = self.current_heading_meta();
        let sec_idx = self.sections.len();
        self.sections.push(Section {
            text,
            page,
            heading,
            heading_path: heading_path.clone(),
            heading_level,
            element_type: ElementType::Table,
            source_type: SourceType::Extracted,
            figure_id: None,
            caption: section_caption,
            bbox,
        });
        self.last_table_ctx = Some(LastTableCtx {
            heading_path,
            num_cols,
            header_cells,
            last_section_idx: sec_idx,
            page,
        });
        Ok(sec_idx)
    }

    fn handle_table(&mut self, table: &DoclingTable) -> Result<(), ParseError> {
        if is_furniture(table.content_layer.as_deref(), table.label.as_deref()) {
            return Ok(());
        }
        let Some(data) = table.data.as_ref() else {
            return Ok(());
        };
        let Some(rows) = extract_table_grid(data) else {
            return Ok(());
        };
        let num_cols = rows[0].len();

        let pending_heading = if !self.has_body {
            self.pending_heading_line.take()
        } else {
            None
        };
        self.flush_prose();

        let caption = self.resolve_captions(&table.captions);
        let footnotes = self.resolve_table_footnotes(table);
        let page = prov_page(&table.prov);
        if let Some(p) = page {
            if p > self.limits.max_pdf_pages {
                return Err(ParseError::TooManyPages);
            }
        }
        let bbox = table
            .prov
            .first()
            .and_then(|p| p.bbox.as_ref())
            .map(BoundingBox::from);

        let segments = split_table_by_banners(&rows);
        let has_banners = segments.iter().any(|(banner, _)| banner.is_some());
        let mut emitted_indices: Vec<usize> = Vec::new();
        let mut used_pending_heading = false;
        let mut used_caption = false;

        for (banner_opt, mut seg_rows) in segments {
            if seg_rows.is_empty() {
                continue;
            }
            if let Some(banner_title) = banner_opt {
                let lvl =
                    infer_heading_level("section_header", &banner_title, None, &self.heading_stack);
                self.push_heading(lvl, banner_title.clone());

                let explicit_hdr_rows = count_explicit_header_rows(&seg_rows);
                let (header_cells, data_start) = if explicit_hdr_rows > 0 {
                    (
                        build_header_cells(&seg_rows[..explicit_hdr_rows], num_cols),
                        explicit_hdr_rows,
                    )
                } else {
                    let mut h = vec![String::new(); num_cols];
                    h[0] = banner_title.clone();
                    (h, 0)
                };

                let md_table = render_markdown_from_parts(&header_cells, &seg_rows[data_start..]);
                let banner_heading = format!("{} {banner_title}", "#".repeat(lvl as usize));
                let sec_idx = self.emit_table_section(
                    (!used_pending_heading)
                        .then_some(pending_heading.as_deref())
                        .flatten(),
                    Some(&banner_heading),
                    (!used_caption).then_some(caption.as_deref()).flatten(),
                    md_table,
                    page,
                    emitted_indices
                        .is_empty()
                        .then(|| caption.clone())
                        .flatten(),
                    (!has_banners).then(|| bbox.clone()).flatten(),
                    num_cols,
                    header_cells,
                )?;
                used_pending_heading = true;
                used_caption = true;
                emitted_indices.push(sec_idx);
                continue;
            }

            let explicit_hdr_rows = count_explicit_header_rows(&seg_rows);
            let starts_with_split_cont = is_split_continuation_row(&seg_rows[0]);
            let (_, cur_path, _) = self.current_heading_meta();
            let continues_prev = (explicit_hdr_rows == 0 || starts_with_split_cont)
                && self.last_table_ctx.as_ref().is_some_and(|prev| {
                    prev.heading_path == cur_path
                        && prev.num_cols == num_cols
                        && page.is_none_or(|p| prev.page.is_none_or(|pp| p >= pp))
                });

            if continues_prev {
                let prev = self.last_table_ctx.clone().unwrap();
                // Merge a split page-break continuation row (empty leading key cols)
                // directly onto the preceding table section's final Markdown row so
                // lists/cells broken across pages never lose their owning row key.
                if starts_with_split_cont {
                    let cont_cells: Vec<String> = seg_rows[0]
                        .iter()
                        .map(|c| clean_table_cell(&c.text))
                        .collect();
                    if let Some(prev_sec) = self.sections.get_mut(prev.last_section_idx) {
                        if merge_continuation_into_last_pipe_row(&mut prev_sec.text, &cont_cells) {
                            let added: usize = cont_cells.iter().map(|s| s.chars().count()).sum();
                            self.running_chars = self.running_chars.saturating_add(added);
                            seg_rows.remove(0);
                        }
                    }
                }
                if seg_rows.is_empty() {
                    // Entire leading slice merged into the previous section.
                    emitted_indices.push(prev.last_section_idx);
                    continue;
                }
                let md_table = render_markdown_from_parts(&prev.header_cells, &seg_rows);
                let sec_idx = self.emit_table_section(
                    None,
                    None,
                    (!used_caption).then_some(caption.as_deref()).flatten(),
                    md_table,
                    page,
                    None,
                    (!has_banners).then(|| bbox.clone()).flatten(),
                    num_cols,
                    prev.header_cells,
                )?;
                used_caption = true;
                emitted_indices.push(sec_idx);
                continue;
            }

            // Standard table (no banner, not continuing a previous table).
            let header_rows = if explicit_hdr_rows == 0 || explicit_hdr_rows >= seg_rows.len() {
                1
            } else {
                explicit_hdr_rows.min(3)
            };
            let header_cells = build_header_cells(&seg_rows[..header_rows], num_cols);
            let md_table = render_markdown_from_parts(&header_cells, &seg_rows[header_rows..]);
            let sec_idx = self.emit_table_section(
                (!used_pending_heading)
                    .then_some(pending_heading.as_deref())
                    .flatten(),
                None,
                (!used_caption).then_some(caption.as_deref()).flatten(),
                md_table,
                page,
                caption.clone(),
                bbox.clone(),
                num_cols,
                header_cells,
            )?;
            used_pending_heading = true;
            used_caption = true;
            emitted_indices.push(sec_idx);
        }

        // Attach table footnotes directly to the last emitted section of this table
        // so tax/currency/scope qualifiers stay bound to the exact table they modify.
        if !footnotes.is_empty() {
            if let Some(&last_idx) = emitted_indices.last() {
                let footnote_block = footnotes.join("\n");
                self.track_chars(&footnote_block)?;
                if let Some(sec) = self.sections.get_mut(last_idx) {
                    sec.text.push_str("\n\n");
                    sec.text.push_str(&footnote_block);
                }
            }
        }
        Ok(())
    }

    fn resolve_table_footnotes(&self, table: &DoclingTable) -> Vec<String> {
        let mut seen: HashSet<&str> = HashSet::new();
        for c in &table.captions {
            seen.insert(c.ref_path.as_str());
        }
        let mut out = Vec::new();
        for r in table.footnotes.iter().chain(table.children.iter()) {
            if r.ref_path.is_empty() || !seen.insert(r.ref_path.as_str()) {
                continue;
            }
            if let Some(idx) = parse_ref_index(&r.ref_path, "#/texts/") {
                if let Some(t) = self.doc.texts.get(idx) {
                    if is_furniture(t.content_layer.as_deref(), t.label.as_deref()) {
                        continue;
                    }
                    let clean = clean_inline_text(&t.text);
                    if !clean.is_empty() {
                        out.push(clean);
                    }
                }
            }
        }
        out
    }

    fn resolve_picture_children_text(&self, picture: &DoclingPicture) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        self.collect_child_texts(&picture.children, 0, &mut seen, &mut out);
        out
    }

    fn collect_child_texts(
        &self,
        refs: &[DoclingRef],
        depth: usize,
        seen: &mut HashSet<String>,
        out: &mut Vec<String>,
    ) {
        if depth > MAX_REF_DEPTH {
            return;
        }
        for r in refs {
            if r.ref_path.is_empty() || !seen.insert(r.ref_path.clone()) {
                continue;
            }
            if let Some(idx) = parse_ref_index(&r.ref_path, "#/texts/") {
                if let Some(t) = self.doc.texts.get(idx) {
                    if is_furniture(t.content_layer.as_deref(), t.label.as_deref()) {
                        continue;
                    }
                    let clean = clean_inline_text(&t.text);
                    if !clean.is_empty() {
                        out.push(clean);
                    }
                }
            } else if let Some(idx) = parse_ref_index(&r.ref_path, "#/groups/") {
                if let Some(g) = self.doc.groups.get(idx) {
                    if !is_furniture(g.content_layer.as_deref(), g.label.as_deref()) {
                        self.collect_child_texts(&g.children, depth + 1, seen, out);
                    }
                }
            }
        }
    }

    fn handle_picture(
        &mut self,
        pic_idx: usize,
        picture: &DoclingPicture,
    ) -> Result<(), ParseError> {
        if is_furniture(picture.content_layer.as_deref(), picture.label.as_deref())
            || self.repeated_furniture_pictures.contains(&pic_idx)
        {
            return Ok(());
        }

        let embedded_text = self.resolve_picture_children_text(picture);
        let page = prov_page(&picture.prov).unwrap_or(1);
        if page > self.limits.max_pdf_pages {
            return Err(ParseError::TooManyPages);
        }

        if !self.include_images {
            // Preserve OCR text attached to figures even when vision is disabled.
            if !embedded_text.is_empty() {
                let joined = embedded_text.join(" ");
                if joined.chars().count() > 2 {
                    self.track_chars(&joined)?;
                    if self.prose_page.is_none() {
                        self.prose_page = Some(page);
                    }
                    if !self.prose_buf.is_empty() {
                        self.prose_buf.push('\n');
                    }
                    self.prose_buf.push_str(&joined);
                    self.has_body = true;
                }
            }
            return Ok(());
        }

        // Flush any open prose buffer so insert_after_section and surrounding_text
        // reflect the exact reading order up to this figure.
        let pending_heading = self.pending_heading_line.clone();
        self.flush_prose();

        let Some(img_ref) = picture.image.as_ref() else {
            return Ok(());
        };
        let Some(uri) = img_ref.uri.as_deref() else {
            return Ok(());
        };
        let Some((decoded_mime, image_bytes)) = decode_data_uri(uri) else {
            return Ok(());
        };
        let mime_type = img_ref
            .mimetype
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&decoded_mime)
            .to_owned();

        let bbox = picture
            .prov
            .first()
            .and_then(|p| p.bbox.as_ref())
            .map(BoundingBox::from);

        let (header_w, header_h) = image_dimensions(&image_bytes);
        let fallback_w = img_ref
            .size
            .as_ref()
            .map(|s| s.width.round().max(0.0) as u32)
            .unwrap_or(0);
        let fallback_h = img_ref
            .size
            .as_ref()
            .map(|s| s.height.round().max(0.0) as u32)
            .unwrap_or(0);
        let width_px = header_w.unwrap_or(fallback_w);
        let height_px = header_h.unwrap_or(fallback_h);

        let page_area_bps =
            compute_page_area_bps(bbox.as_ref(), self.doc.pages.get(&page.to_string()));
        let caption = self
            .resolve_captions(&picture.captions)
            .or_else(|| self.resolve_spilled_figure_caption(page));
        let classification = extract_classification(&picture.annotations);
        let (heading, heading_path, _) = self.current_heading_meta();
        let surrounding_text = self.surrounding_excerpt(&heading_path, pending_heading.as_deref());

        let figure_index = self.figures.len();
        let figure_id = format!("fig-{:03}", figure_index + 1);

        self.figures.push(ExtractedFigure {
            figure_id,
            figure_index,
            page,
            insert_after_section: self.sections.len(),
            heading,
            heading_path,
            surrounding_text,
            caption,
            classification,
            embedded_text,
            width_px,
            height_px,
            page_area_bps,
            bbox,
            mime_type,
            image_bytes,
        });
        Ok(())
    }

    fn resolve_captions(&self, refs: &[DoclingRef]) -> Option<String> {
        let mut parts = Vec::new();
        for r in refs {
            if let Some(idx) = parse_ref_index(&r.ref_path, "#/texts/") {
                if let Some(t) = self.doc.texts.get(idx) {
                    let clean = clean_inline_text(&t.text);
                    if !clean.is_empty() {
                        parts.push(clean);
                    }
                }
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" "))
        }
    }

    /// Recovers a figure caption that wrapped onto the top of `pic_page + 1`
    /// where Docling occasionally classifies an isolated `Figure <N>` line as
    /// `page_header` furniture and leaves `picture.captions` empty.
    fn resolve_spilled_figure_caption(&mut self, pic_page: u32) -> Option<String> {
        let next_page = pic_page.saturating_add(1);
        for (idx, t) in self.doc.texts.iter().enumerate() {
            if prov_page(&t.prov) != Some(next_page) {
                continue;
            }
            let label = t.label.as_deref().unwrap_or("");
            if label != "page_header" && label != "caption" {
                continue;
            }
            let ref_path = format!("#/texts/{idx}");
            if self.claimed_captions.contains(&ref_path) {
                continue;
            }
            let clean = clean_inline_text(&t.text);
            if is_numbered_figure_caption(&clean) {
                self.claimed_captions.insert(ref_path);
                return Some(clean);
            }
        }
        None
    }

    fn surrounding_excerpt(
        &self,
        heading_path: &[String],
        pending_heading: Option<&str>,
    ) -> String {
        let excerpt = self
            .sections
            .iter()
            .rev()
            .find(|s| s.heading_path == heading_path)
            .or_else(|| self.sections.last())
            .map(|s| s.text.as_str())
            .or(pending_heading)
            .unwrap_or("");
        let chars: Vec<char> = excerpt.chars().collect();
        if chars.len() <= MAX_SURROUNDING_CHARS {
            excerpt.to_owned()
        } else {
            chars[chars.len() - MAX_SURROUNDING_CHARS..]
                .iter()
                .collect()
        }
    }
}

fn parse_ref_index(ref_path: &str, prefix: &str) -> Option<usize> {
    ref_path.strip_prefix(prefix)?.parse::<usize>().ok()
}

fn is_furniture(content_layer: Option<&str>, label: Option<&str>) -> bool {
    if content_layer == Some("furniture") {
        return true;
    }
    matches!(label, Some("page_header" | "page_footer" | "furniture"))
}

fn prov_page(prov: &[DoclingProv]) -> Option<u32> {
    prov.first().map(|p| p.page_no).filter(|&p| p >= 1)
}

fn is_numbered_figure_caption(text: &str) -> bool {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("figure ") {
        r
    } else if let Some(r) = lower.strip_prefix("fig. ") {
        r
    } else if let Some(r) = lower.strip_prefix("fig ") {
        r
    } else {
        return false;
    };
    rest.trim_start()
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
}

fn clean_inline_text(s: &str) -> String {
    normalize(&strip_control_chars(&normalize_newlines(s)), false)
}

fn clean_table_cell(s: &str) -> String {
    let cleaned = strip_control_chars(&normalize_newlines(s));
    let single_line: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    single_line.replace('|', "\\|")
}

/// Infers hierarchical heading level from standard outline numbering
/// (`1.` -> L2, `1.1.` -> L3, `1.1.1.` -> L4, `a.` -> nested under active section)
/// when Docling assigns flat `level = 1` across `section_header` nodes.
fn infer_heading_level(
    label: &str,
    text: &str,
    docling_level: Option<u8>,
    heading_stack: &[(u8, String)],
) -> u8 {
    if label == "title" {
        return docling_level.unwrap_or(1).clamp(1, 6);
    }
    if let Some(depth) = numeric_outline_depth(text) {
        return (depth + 1).clamp(2, 6);
    }
    if is_lettered_outline_prefix(text).is_some() {
        let parent_lvl = heading_stack
            .iter()
            .rev()
            .find(|(_, title)| numeric_outline_depth(title).is_some())
            .map(|(l, _)| *l)
            .unwrap_or(3);
        return (parent_lvl + 1).clamp(3, 6);
    }
    if let Some(l) = docling_level.filter(|&l| l >= 2) {
        return l.clamp(2, 6);
    }
    // Unnumbered subheading under an active numbered top-level section nests at L3.
    if heading_stack
        .iter()
        .any(|(l, title)| *l == 2 && numeric_outline_depth(title) == Some(1))
    {
        return 3;
    }
    2
}

/// Returns `1` for `"4. Scope"`, `2` for `"4.1. Website"` or `"6.1 Timeline"`,
/// `3` for `"4.1.2 Details"`, etc.
fn numeric_outline_depth(text: &str) -> Option<u8> {
    let trimmed = text.trim_start();
    let token = trimmed.split_whitespace().next()?;
    let trimmed_dot = token.trim_end_matches('.');
    if trimmed_dot.is_empty() {
        return None;
    }
    // Single number must have a trailing dot (`"4."`) so years like `"2025 Review"`
    // are not misclassified as top-level numbered section headings.
    let parts: Vec<&str> = trimmed_dot.split('.').collect();
    if parts.len() == 1 && !token.ends_with('.') {
        return None;
    }
    if !parts
        .iter()
        .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    // Must be followed by heading text, not just a bare number.
    if trimmed[token.len()..].trim().is_empty() {
        return None;
    }
    Some((parts.len() as u8).min(5))
}

/// Matches a lowercase lettered prefix like `"a. Payment Phases"` or `"e. Performance"`.
fn is_lettered_outline_prefix(text: &str) -> Option<char> {
    let mut chars = text.trim_start().chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    if chars.next() != Some('.') || chars.next() != Some(' ') {
        return None;
    }
    if chars.as_str().trim().is_empty() {
        return None;
    }
    Some(first)
}

/// Detects when Docling misclassifies a mid-sequence lettered list item (`e.`, `f.`)
/// as a `section_header` while the active section body already contains the
/// immediately preceding lettered item (`d.`, `e.`).
fn is_continuation_lettered_subitem(heading_text: &str, active_prose: &str) -> bool {
    let Some(ch) = is_lettered_outline_prefix(heading_text) else {
        return false;
    };
    if ch <= 'a' {
        return false;
    }
    let prev = (ch as u8 - 1) as char;
    let needle = format!("{prev}. ");
    active_prose.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with(&needle)
    })
}

fn extract_table_grid(data: &DoclingTableData) -> Option<Vec<Vec<DoclingTableCell>>> {
    let mut rows: Vec<Vec<DoclingTableCell>> = if !data.grid.is_empty() {
        data.grid
            .iter()
            .map(|row| {
                row.iter()
                    .map(|entry| match entry {
                        GridCellEntry::Cell(c) => c.clone(),
                        GridCellEntry::Ref(r) => r
                            .ref_path
                            .rsplit('/')
                            .next()
                            .and_then(|s| s.parse::<usize>().ok())
                            .and_then(|i| data.table_cells.get(i))
                            .cloned()
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .collect()
    } else if data.num_rows > 0 && data.num_cols > 0 && !data.table_cells.is_empty() {
        let mut grid = vec![vec![DoclingTableCell::default(); data.num_cols]; data.num_rows];
        for cell in &data.table_cells {
            let r_end = cell.end_row_offset_idx.min(data.num_rows);
            let c_end = cell.end_col_offset_idx.min(data.num_cols);
            for row in grid.iter_mut().take(r_end).skip(cell.start_row_offset_idx) {
                for slot in row.iter_mut().take(c_end).skip(cell.start_col_offset_idx) {
                    *slot = cell.clone();
                }
            }
        }
        grid
    } else {
        return None;
    };

    rows.retain(|r| r.iter().any(|c| !clean_table_cell(&c.text).is_empty()));
    let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if rows.is_empty() || num_cols == 0 {
        return None;
    }
    for r in &mut rows {
        if r.len() < num_cols {
            r.resize(num_cols, DoclingTableCell::default());
        }
    }
    Some(rows)
}

/// Detects a full-width spanned sub-section banner row inside a layout table
/// (merged across every column, e.g. `col_span == num_cols`, with identical
/// non-empty heading text — preventing false positives on ordinary rows like
/// `| Yes | Yes |` where each cell has `col_span == 1`).
fn spanned_banner_title(row: &[DoclingTableCell]) -> Option<String> {
    if row.len() < 2 {
        return None;
    }
    let first = clean_table_cell(&row[0].text);
    if first.is_empty() || !first.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    if !row[1..].iter().all(|c| clean_table_cell(&c.text) == first) {
        return None;
    }
    let c0 = &row[0];
    let has_full_colspan = c0.col_span >= row.len()
        || c0
            .end_col_offset_idx
            .saturating_sub(c0.start_col_offset_idx)
            >= row.len();
    let span_unspecified = c0.col_span == 0 && c0.end_col_offset_idx == 0;
    if has_full_colspan || (span_unspecified && numeric_outline_depth(&first).is_some()) {
        Some(first)
    } else {
        None
    }
}

/// Splits a layout table into `(Option<banner_title>, rows)` segments when full-width
/// spanned section banners divide distinct sub-tables (e.g. `5.1`, `5.2`, `5.3`).
fn split_table_by_banners(
    rows: &[Vec<DoclingTableCell>],
) -> Vec<(Option<String>, Vec<Vec<DoclingTableCell>>)> {
    let banner_positions: Vec<(usize, String)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| spanned_banner_title(r).map(|t| (i, t)))
        .collect();
    if banner_positions.is_empty() {
        return vec![(None, rows.to_vec())];
    }
    let mut segments: Vec<(Option<String>, Vec<Vec<DoclingTableCell>>)> = Vec::new();
    let first_b = banner_positions[0].0;
    if first_b > 0 {
        segments.push((None, rows[..first_b].to_vec()));
    }
    for (idx, (pos, title)) in banner_positions.iter().enumerate() {
        let end = banner_positions
            .get(idx + 1)
            .map(|(next_pos, _)| *next_pos)
            .unwrap_or(rows.len());
        let data_rows = rows[*pos + 1..end].to_vec();
        segments.push((Some(title.clone()), data_rows));
    }
    segments
}

fn count_explicit_header_rows(rows: &[Vec<DoclingTableCell>]) -> usize {
    rows.iter()
        .take_while(|r| r.iter().any(|c| c.column_header))
        .count()
}

fn build_header_cells(header_rows: &[Vec<DoclingTableCell>], num_cols: usize) -> Vec<String> {
    let mut header_cells = Vec::with_capacity(num_cols);
    for col in 0..num_cols {
        let mut parts: Vec<String> = Vec::new();
        for row in header_rows {
            let text = clean_table_cell(&row[col].text);
            if !text.is_empty() && parts.last().map(String::as_str) != Some(text.as_str()) {
                parts.push(text);
            }
        }
        header_cells.push(parts.join(" / "));
    }
    header_cells
}

fn render_markdown_from_parts(
    header_cells: &[String],
    data_rows: &[Vec<DoclingTableCell>],
) -> String {
    let num_cols = header_cells.len();
    let mut lines = Vec::with_capacity(data_rows.len() + 2);
    lines.push(format!("| {} |", header_cells.join(" | ")));
    lines.push(format!("| {} |", vec!["---"; num_cols].join(" | ")));
    for row in data_rows {
        let cells: Vec<String> = row.iter().map(|c| clean_table_cell(&c.text)).collect();
        lines.push(format!("| {} |", cells.join(" | ")));
    }
    lines.join("\n")
}

/// Returns `true` when `row` is a page-break split continuation of the previous
/// table's last row (leading key column(s) empty while trailing content column(s)
/// carry continuation text).
fn is_split_continuation_row(row: &[DoclingTableCell]) -> bool {
    if row.len() < 2 {
        return false;
    }
    let cleaned: Vec<String> = row.iter().map(|c| clean_table_cell(&c.text)).collect();
    let leading_empty = if cleaned.len() >= 3 {
        cleaned[0].is_empty() && cleaned[1].is_empty()
    } else {
        cleaned[0].is_empty()
    };
    leading_empty && cleaned.iter().any(|c| !c.is_empty())
}

/// Appends non-empty cells of a split continuation row onto the corresponding cells
/// of the last Markdown pipe row in `section_text`.
fn merge_continuation_into_last_pipe_row(section_text: &mut String, cont_cells: &[String]) -> bool {
    let Some(last_nl) = section_text.rfind('\n') else {
        return false;
    };
    let last_line = &section_text[last_nl + 1..];
    let trimmed = last_line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return false;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut cells: Vec<String> = inner.split(" | ").map(|s| s.trim().to_owned()).collect();
    if cells.len() != cont_cells.len() {
        return false;
    }
    for (dst, add) in cells.iter_mut().zip(cont_cells.iter()) {
        if !add.is_empty() {
            if !dst.is_empty() {
                dst.push(' ');
            }
            dst.push_str(add);
        }
    }
    let merged_line = format!("| {} |", cells.join(" | "));
    section_text.truncate(last_nl + 1);
    section_text.push_str(&merged_line);
    true
}

fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.ends_with(";base64") {
        return None;
    }
    let mime = meta
        .strip_suffix(";base64")
        .unwrap_or("image/png")
        .trim()
        .to_owned();
    let compact: String = payload
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .ok()?;
    Some((
        if mime.is_empty() {
            "image/png".to_owned()
        } else {
            mime
        },
        bytes,
    ))
}

fn image_dimensions(bytes: &[u8]) -> (Option<u32>, Option<u32>) {
    // PNG IHDR
    if bytes.len() >= 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (Some(w), Some(h));
    }
    // JPEG SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 3 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0x00 || marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
                continue;
            }
            if i + 1 >= bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            );
            if is_sof && seg_len >= 7 && i + 6 < bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                return (Some(w), Some(h));
            }
            i += seg_len;
        }
    }
    (None, None)
}

fn compute_page_area_bps(bbox: Option<&BoundingBox>, page: Option<&DoclingPage>) -> u32 {
    let (Some(b), Some(p)) = (bbox, page) else {
        return 0;
    };
    let Some(size) = p.size.as_ref() else {
        return 0;
    };
    let page_area = size.width * size.height;
    if page_area <= 0.0 || !page_area.is_finite() {
        return 0;
    }
    let fig_area = (b.r - b.l).abs() * (b.t - b.b).abs();
    ((fig_area / page_area) * 10_000.0)
        .round()
        .clamp(0.0, 10_000.0) as u32
}

fn extract_classification(annotations: &[serde_json::Value]) -> Option<String> {
    for ann in annotations {
        if let Some(classes) = ann.get("predicted_classes").and_then(|v| v.as_array()) {
            if let Some(name) = classes
                .first()
                .and_then(|c| c.get("class_name").or_else(|| c.get("label")))
                .and_then(|v| v.as_str())
            {
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        if let Some(name) = ann
            .get("class_name")
            .or_else(|| ann.get("label"))
            .and_then(|v| v.as_str())
        {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> ParseLimits {
        ParseLimits {
            max_pdf_pages: 100,
            max_chars: 1_000_000,
        }
    }

    fn map_docling_json(
        raw: &serde_json::Value,
        limits: &ParseLimits,
        include_images: bool,
    ) -> Result<ParsedDocument, ParseError> {
        let doc: DoclingDocument = serde_json::from_value(raw.clone()).unwrap();
        map_docling_document(&doc, limits, include_images)
    }

    fn png_120x80_data_uri() -> String {
        // Minimal 24-byte PNG signature + IHDR chunk (width=120, height=80).
        let mut bytes = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
        bytes.extend_from_slice(&120u32.to_be_bytes());
        bytes.extend_from_slice(&80u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        format!("data:image/png;base64,{b64}")
    }

    #[test]
    fn maps_multipage_heading_hierarchy_and_excludes_furniture() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "pages": {
                "10": { "page_no": 10, "size": { "width": 612.0, "height": 792.0 } },
                "11": { "page_no": 11, "size": { "width": 612.0, "height": 792.0 } },
                "12": { "page_no": 12, "size": { "width": 612.0, "height": 792.0 } },
                "13": { "page_no": 13, "size": { "width": 612.0, "height": 792.0 } }
            },
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/texts/1" },
                    { "$ref": "#/texts/2" },
                    { "$ref": "#/pictures/0" },
                    { "$ref": "#/texts/3" },
                    { "$ref": "#/pictures/1" },
                    { "$ref": "#/texts/4" },
                    { "$ref": "#/texts/5" },
                    { "$ref": "#/texts/6" }
                ]
            },
            "texts": [
                { "label": "title", "text": "Architecture Guide", "prov": [{ "page_no": 10 }] },
                { "label": "section_header", "level": 2, "text": "2. Network Security", "prov": [{ "page_no": 10 }] },
                { "label": "paragraph", "text": "All internal services communicate over mTLS.", "prov": [{ "page_no": 10 }] },
                { "label": "caption", "text": "Figure 1: Service mesh topology", "prov": [{ "page_no": 11 }] },
                { "label": "page_footer", "content_layer": "furniture", "text": "Confidential - Page 12", "prov": [{ "page_no": 12 }] },
                { "label": "section_header", "level": 2, "text": "3. Data Governance", "prov": [{ "page_no": 13 }] },
                { "label": "paragraph", "text": "Tenant isolation is enforced by RLS.", "prov": [{ "page_no": 13 }] }
            ],
            "pictures": [
                {
                    "captions": [{ "$ref": "#/texts/3" }],
                    "annotations": [{ "predicted_classes": [{ "class_name": "architecture_diagram", "confidence": 0.94 }] }],
                    "prov": [{ "page_no": 11, "bbox": { "l": 50.0, "t": 500.0, "r": 550.0, "b": 200.0, "coord_origin": "BOTTOMLEFT" } }],
                    "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() }
                },
                {
                    "prov": [{ "page_no": 12, "bbox": { "l": 60.0, "t": 450.0, "r": 520.0, "b": 150.0, "coord_origin": "BOTTOMLEFT" } }],
                    "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() }
                }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), true).unwrap();
        assert_eq!(parsed.parser_name, "docling");
        assert_eq!(parsed.parser_version, "docling-1.13.0");

        // Furniture footer and claimed caption must NOT appear as standalone sections.
        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(parsed.sections[0].page, Some(10));
        assert_eq!(
            parsed.sections[0].heading.as_deref(),
            Some("2. Network Security")
        );
        assert_eq!(
            parsed.sections[0].heading_path,
            vec!["Architecture Guide", "2. Network Security"]
        );
        assert_eq!(parsed.sections[1].page, Some(13));
        assert_eq!(
            parsed.sections[1].heading.as_deref(),
            Some("3. Data Governance")
        );
        assert_eq!(
            parsed.sections[1].heading_path,
            vec!["Architecture Guide", "3. Data Governance"]
        );
        assert!(!parsed.sections[0].text.contains("Confidential"));
        assert!(!parsed.sections[1].text.contains("Confidential"));

        // Both Page 11 and Page 12 figures inherit Section 2's heading hierarchy and 1-based page numbers!
        assert_eq!(parsed.figures.len(), 2);
        assert_eq!(parsed.figures[0].figure_id, "fig-001");
        assert_eq!(parsed.figures[0].page, 11);
        assert_eq!(parsed.figures[0].insert_after_section, 1);
        assert_eq!(
            parsed.figures[0].heading.as_deref(),
            Some("2. Network Security")
        );
        assert_eq!(
            parsed.figures[0].heading_path,
            vec!["Architecture Guide", "2. Network Security"]
        );
        assert_eq!(
            parsed.figures[0].caption.as_deref(),
            Some("Figure 1: Service mesh topology")
        );
        assert_eq!(
            parsed.figures[0].classification.as_deref(),
            Some("architecture_diagram")
        );
        assert_eq!(
            (parsed.figures[0].width_px, parsed.figures[0].height_px),
            (120, 80)
        );
        assert!(parsed.figures[0].page_area_bps > 3000);
        assert!(parsed.figures[0].surrounding_text.contains("mTLS"));

        assert_eq!(parsed.figures[1].figure_id, "fig-002");
        assert_eq!(parsed.figures[1].page, 12);
        assert_eq!(parsed.figures[1].insert_after_section, 1);
        assert_eq!(
            parsed.figures[1].heading.as_deref(),
            Some("2. Network Security")
        );
    }

    #[test]
    fn renders_merged_cell_tables_into_markdown_pipe_tables() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/tables/0" },
                    { "$ref": "#/texts/1" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 2, "text": "Financial Results", "prov": [{ "page_no": 4 }] },
                { "label": "caption", "text": "Table 1: Quarterly Revenue", "prov": [{ "page_no": 4 }] }
            ],
            "tables": [
                {
                    "captions": [{ "$ref": "#/texts/1" }],
                    "prov": [{ "page_no": 4, "bbox": { "l": 72.0, "t": 600.0, "r": 500.0, "b": 400.0, "coord_origin": "BOTTOMLEFT" } }],
                    "data": {
                        "num_rows": 4,
                        "num_cols": 3,
                        "table_cells": [
                            { "text": "Region", "start_row_offset_idx": 0, "end_row_offset_idx": 2, "start_col_offset_idx": 0, "end_col_offset_idx": 1, "column_header": true },
                            { "text": "FY2026", "start_row_offset_idx": 0, "end_row_offset_idx": 1, "start_col_offset_idx": 1, "end_col_offset_idx": 3, "column_header": true },
                            { "text": "Q1", "start_row_offset_idx": 1, "end_row_offset_idx": 2, "start_col_offset_idx": 1, "end_col_offset_idx": 2, "column_header": true },
                            { "text": "Q2", "start_row_offset_idx": 1, "end_row_offset_idx": 2, "start_col_offset_idx": 2, "end_col_offset_idx": 3, "column_header": true },
                            { "text": "US | East", "start_row_offset_idx": 2, "end_row_offset_idx": 3, "start_col_offset_idx": 0, "end_col_offset_idx": 1 },
                            { "text": "$10M", "start_row_offset_idx": 2, "end_row_offset_idx": 3, "start_col_offset_idx": 1, "end_col_offset_idx": 2 },
                            { "text": "$12M", "start_row_offset_idx": 2, "end_row_offset_idx": 3, "start_col_offset_idx": 2, "end_col_offset_idx": 3 },
                            { "text": "EMEA", "start_row_offset_idx": 3, "end_row_offset_idx": 4, "start_col_offset_idx": 0, "end_col_offset_idx": 1 },
                            { "text": "$8M", "start_row_offset_idx": 3, "end_row_offset_idx": 4, "start_col_offset_idx": 1, "end_col_offset_idx": 2 },
                            { "text": "$9M", "start_row_offset_idx": 3, "end_row_offset_idx": 4, "start_col_offset_idx": 2, "end_col_offset_idx": 3 }
                        ]
                    }
                }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), false).unwrap();
        assert!(parsed.figures.is_empty());
        assert_eq!(parsed.sections.len(), 1);
        let tbl = &parsed.sections[0];
        assert_eq!(tbl.element_type, ElementType::Table);
        assert_eq!(tbl.page, Some(4));
        assert_eq!(tbl.caption.as_deref(), Some("Table 1: Quarterly Revenue"));
        assert!(tbl.text.contains("| Region | FY2026 / Q1 | FY2026 / Q2 |"));
        assert!(tbl.text.contains("| --- | --- | --- |"));
        assert!(tbl.text.contains("| US \\| East | $10M | $12M |"));
        assert!(tbl.text.contains("| EMEA | $8M | $9M |"));
    }

    #[test]
    fn maps_ocr_text_preserving_1_based_page_numbers() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/texts/1" }
                ]
            },
            "texts": [
                { "label": "paragraph", "text": "Scanned invoice page one.", "prov": [{ "page_no": 1 }] },
                { "label": "paragraph", "text": "Scanned invoice page two.", "prov": [{ "page_no": 2 }] }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), false).unwrap();
        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(parsed.sections[0].page, Some(1));
        assert_eq!(parsed.sections[1].page, Some(2));
    }

    #[test]
    fn recovers_spilled_figure_caption_classified_as_next_page_header() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/pictures/0" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 2, "text": "2. Incident distribution", "prov": [{ "page_no": 1 }] },
                { "label": "page_header", "content_layer": "furniture", "text": "Figure 2. Reported events by category.", "prov": [{ "page_no": 2 }] }
            ],
            "pictures": [
                {
                    "prov": [{ "page_no": 1, "bbox": { "l": 72.0, "t": 400.0, "r": 500.0, "b": 100.0, "coord_origin": "BOTTOMLEFT" } }],
                    "captions": [],
                    "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() }
                }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), true).unwrap();
        assert_eq!(parsed.figures.len(), 1);
        assert_eq!(
            parsed.figures[0].caption.as_deref(),
            Some("Figure 2. Reported events by category.")
        );
    }

    #[test]
    fn attaches_table_footnotes_and_extracts_picture_children_embedded_text() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/tables/0" },
                    { "$ref": "#/texts/2" },
                    { "$ref": "#/pictures/0" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 1, "text": "11. Financial Specifications", "prov": [{ "page_no": 18 }] },
                { "label": "footnote", "text": "* All prices are exclusive of VAT. A 5% VAT applies at invoicing.", "prov": [{ "page_no": 18 }] },
                { "label": "section_header", "level": 1, "text": "Client Trust & Reputation", "prov": [{ "page_no": 4 }] },
                { "label": "text", "text": "TechBehemoths", "prov": [{ "page_no": 4 }] },
                { "label": "text", "text": "★5.0/5", "prov": [{ "page_no": 4 }] }
            ],
            "tables": [
                {
                    "prov": [{ "page_no": 18 }],
                    "footnotes": [{ "$ref": "#/texts/1" }],
                    "children": [{ "$ref": "#/texts/1" }],
                    "data": {
                        "num_rows": 2,
                        "num_cols": 2,
                        "grid": [
                            [
                                { "text": "Item", "column_header": true },
                                { "text": "Cost", "column_header": true }
                            ],
                            [
                                { "text": "Base Package", "column_header": false },
                                { "text": "485,000", "column_header": false }
                            ]
                        ]
                    }
                }
            ],
            "pictures": [
                {
                    "prov": [{ "page_no": 4, "bbox": { "l": 176.0, "t": 688.0, "r": 252.0, "b": 654.0, "coord_origin": "BOTTOMLEFT" } }],
                    "children": [{ "$ref": "#/texts/3" }, { "$ref": "#/texts/4" }],
                    "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() }
                }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), true).unwrap();
        assert_eq!(parsed.sections.len(), 1);
        assert!(parsed.sections[0].text.contains("485,000"));
        assert!(
            parsed.sections[0]
                .text
                .contains("All prices are exclusive of VAT"),
            "{}",
            parsed.sections[0].text
        );
        assert_eq!(parsed.figures.len(), 1);
        assert_eq!(
            parsed.figures[0].embedded_text,
            vec!["TechBehemoths", "★5.0/5"]
        );
    }

    #[test]
    fn strips_repeated_margin_logos_and_overlapping_ocr_noise() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "pages": {
                "1": { "size": { "width": 595.0, "height": 842.0 } },
                "2": { "size": { "width": 595.0, "height": 842.0 } },
                "3": { "size": { "width": 595.0, "height": 842.0 } }
            },
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/pictures/0" },
                    { "$ref": "#/texts/1" },
                    { "$ref": "#/texts/2" },
                    { "$ref": "#/pictures/1" },
                    { "$ref": "#/texts/3" },
                    { "$ref": "#/texts/4" },
                    { "$ref": "#/pictures/2" },
                    { "$ref": "#/texts/5" }
                ]
            },
            "texts": [
                { "label": "paragraph", "text": "Page one body.", "prov": [{ "page_no": 1, "bbox": { "l": 72.0, "t": 600.0, "r": 300.0, "b": 580.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "text", "text": "0", "prov": [{ "page_no": 1, "bbox": { "l": 478.0, "t": 822.0, "r": 530.0, "b": 770.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "paragraph", "text": "Page two body.", "prov": [{ "page_no": 2, "bbox": { "l": 72.0, "t": 600.0, "r": 300.0, "b": 580.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "text", "text": "0", "prov": [{ "page_no": 2, "bbox": { "l": 478.0, "t": 822.0, "r": 530.0, "b": 770.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "paragraph", "text": "Page three body.", "prov": [{ "page_no": 3, "bbox": { "l": 72.0, "t": 600.0, "r": 300.0, "b": 580.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "text", "text": "0", "prov": [{ "page_no": 3, "bbox": { "l": 478.0, "t": 822.0, "r": 530.0, "b": 770.0, "coord_origin": "BOTTOMLEFT" } }] }
            ],
            "pictures": [
                { "prov": [{ "page_no": 1, "bbox": { "l": 486.0, "t": 815.0, "r": 524.0, "b": 778.0, "coord_origin": "BOTTOMLEFT" } }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } },
                { "prov": [{ "page_no": 2, "bbox": { "l": 486.5, "t": 815.5, "r": 524.5, "b": 777.5, "coord_origin": "BOTTOMLEFT" } }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } },
                { "prov": [{ "page_no": 3, "bbox": { "l": 485.8, "t": 815.2, "r": 524.2, "b": 777.8, "coord_origin": "BOTTOMLEFT" } }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), true).unwrap();
        assert!(
            parsed.figures.is_empty(),
            "repeated margin logos should be stripped"
        );
        assert_eq!(parsed.sections.len(), 3);
        for sec in &parsed.sections {
            assert!(
                !sec.text.contains("\n0"),
                "stray OCR 0 should be stripped: {}",
                sec.text
            );
        }
    }

    #[test]
    fn repairs_single_column_vertical_band_order_for_out_of_order_strip_badges() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "pages": { "4": { "size": { "width": 595.0, "height": 842.0 } } },
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/pictures/0" },
                    { "$ref": "#/texts/1" },
                    { "$ref": "#/pictures/1" },
                    { "$ref": "#/pictures/2" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 1, "text": "Client Trust & Reputation", "prov": [{ "page_no": 4, "bbox": { "l": 72.0, "t": 717.0, "r": 210.0, "b": 706.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "section_header", "level": 1, "text": "Global Recognition & Awards", "prov": [{ "page_no": 4, "bbox": { "l": 72.0, "t": 611.0, "r": 232.0, "b": 600.0, "coord_origin": "BOTTOMLEFT" } }] },
                { "label": "text", "text": "★4.9/5", "prov": [{ "page_no": 4 }] },
                { "label": "text", "text": "★5.0/5", "prov": [{ "page_no": 4 }] }
            ],
            "pictures": [
                { "prov": [{ "page_no": 4, "bbox": { "l": 95.0, "t": 689.0, "r": 158.0, "b": 653.0, "coord_origin": "BOTTOMLEFT" } }], "children": [{ "$ref": "#/texts/2" }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } },
                { "prov": [{ "page_no": 4, "bbox": { "l": 89.0, "t": 582.0, "r": 523.0, "b": 445.0, "coord_origin": "BOTTOMLEFT" } }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } },
                { "prov": [{ "page_no": 4, "bbox": { "l": 270.0, "t": 690.0, "r": 334.0, "b": 652.0, "coord_origin": "BOTTOMLEFT" } }], "children": [{ "$ref": "#/texts/3" }], "image": { "mimetype": "image/png", "uri": png_120x80_data_uri() } }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), true).unwrap();
        assert_eq!(parsed.figures.len(), 3);
        // Both top-band badges belong to Client Trust & Reputation in left-to-right order!
        assert_eq!(
            parsed.figures[0].heading.as_deref(),
            Some("Client Trust & Reputation")
        );
        assert_eq!(
            parsed.figures[1].heading.as_deref(),
            Some("Client Trust & Reputation")
        );
        assert_eq!(parsed.figures[1].embedded_text, vec!["★5.0/5"]);
        assert_eq!(
            parsed.figures[2].heading.as_deref(),
            Some("Global Recognition & Awards")
        );
    }

    #[test]
    fn infers_outline_hierarchy_and_keeps_mid_sequence_lettered_subitems_attached() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/texts/1" },
                    { "$ref": "#/texts/2" },
                    { "$ref": "#/texts/3" },
                    { "$ref": "#/texts/4" },
                    { "$ref": "#/texts/5" },
                    { "$ref": "#/texts/6" },
                    { "$ref": "#/texts/7" },
                    { "$ref": "#/texts/8" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 1, "text": "4. Scope of Work", "prov": [{ "page_no": 6 }] },
                { "label": "section_header", "level": 1, "text": "4.1. Website Design & Development", "prov": [{ "page_no": 6 }] },
                { "label": "list_item", "marker": "a.", "text": "Discovery & Planning", "prov": [{ "page_no": 6 }] },
                { "label": "list_item", "marker": "b.", "text": "Design & UX", "prov": [{ "page_no": 6 }] },
                { "label": "list_item", "marker": "c.", "text": "Development", "prov": [{ "page_no": 6 }] },
                { "label": "list_item", "marker": "d.", "text": "SEO Optimization", "prov": [{ "page_no": 6 }] },
                { "label": "section_header", "level": 1, "text": "e. Performance Optimization", "prov": [{ "page_no": 6 }] },
                { "label": "list_item", "marker": "-", "text": "UX and load testing", "prov": [{ "page_no": 6 }] },
                { "label": "section_header", "level": 1, "text": "f. Launch & Handover", "prov": [{ "page_no": 6 }] }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), false).unwrap();
        assert_eq!(parsed.sections.len(), 1, "all 6 stages stay in one section");
        assert_eq!(
            parsed.sections[0].heading_path,
            vec!["4. Scope of Work", "4.1. Website Design & Development"]
        );
        assert!(parsed.sections[0]
            .text
            .contains("e. Performance Optimization"));
        assert!(parsed.sections[0].text.contains("f. Launch & Handover"));
    }

    #[test]
    fn splits_spanned_banner_tables_and_merges_multipage_continuation_rows() {
        let json = serde_json::json!({
            "schema_name": "DoclingDocument",
            "version": "1.13.0",
            "body": {
                "children": [
                    { "$ref": "#/texts/0" },
                    { "$ref": "#/tables/0" },
                    { "$ref": "#/tables/1" }
                ]
            },
            "texts": [
                { "label": "section_header", "level": 1, "text": "5. Technical Specifications", "prov": [{ "page_no": 11 }] }
            ],
            "tables": [
                {
                    "prov": [{ "page_no": 11 }],
                    "data": {
                        "num_rows": 4,
                        "num_cols": 3,
                        "grid": [
                            [
                                { "text": "5.1. Development Platform", "col_span": 3, "column_header": true },
                                { "text": "5.1. Development Platform", "col_span": 3, "column_header": true },
                                { "text": "5.1. Development Platform", "col_span": 3, "column_header": true }
                            ],
                            [
                                { "text": "A" },
                                { "text": "UX Design" },
                                { "text": "Figma, Photoshop" }
                            ],
                            [
                                { "text": "5.2. Server Requirements", "col_span": 3 },
                                { "text": "5.2. Server Requirements", "col_span": 3 },
                                { "text": "5.2. Server Requirements", "col_span": 3 }
                            ],
                            [
                                { "text": "B" },
                                { "text": "Required PHP Extensions" },
                                { "text": "Fileinfo, Mbstring, OpenSSL" }
                            ]
                        ]
                    }
                },
                {
                    "prov": [{ "page_no": 12 }],
                    "data": {
                        "num_rows": 4,
                        "num_cols": 3,
                        "grid": [
                            [
                                { "text": "" },
                                { "text": "" },
                                { "text": "MySQL Extension, Libxml, Imagick, Curl" }
                            ],
                            [
                                { "text": "C" },
                                { "text": "Open Network Ports" },
                                { "text": "80, 443, 3306, 587" }
                            ],
                            [
                                { "text": "5.3. Performance & Security Optimization", "col_span": 3 },
                                { "text": "5.3. Performance & Security Optimization", "col_span": 3 },
                                { "text": "5.3. Performance & Security Optimization", "col_span": 3 }
                            ],
                            [
                                { "text": "B" },
                                { "text": "Web Security" },
                                { "text": "OWASP Top 10" }
                            ]
                        ]
                    }
                }
            ]
        });

        let parsed = map_docling_json(&json, &limits(), false).unwrap();
        assert_eq!(parsed.sections.len(), 4);
        // 5.1 on page 11
        assert_eq!(parsed.sections[0].page, Some(11));
        assert_eq!(
            parsed.sections[0].heading_path,
            vec!["5. Technical Specifications", "5.1. Development Platform"]
        );
        assert!(parsed.sections[0].text.contains("Figma, Photoshop"));

        // 5.2 (p.11) merged the page-12 PHP extension continuation onto the same row!
        assert_eq!(parsed.sections[1].page, Some(11));
        assert_eq!(
            parsed.sections[1].heading_path,
            vec!["5. Technical Specifications", "5.2. Server Requirements"]
        );
        assert!(parsed.sections[1]
            .text
            .contains("Fileinfo, Mbstring, OpenSSL MySQL Extension, Libxml, Imagick, Curl"));

        // 5.2 continuation (p.12) carries Open Network Ports with inherited 5.2 header!
        assert_eq!(parsed.sections[2].page, Some(12));
        assert_eq!(
            parsed.sections[2].heading_path,
            vec!["5. Technical Specifications", "5.2. Server Requirements"]
        );
        assert!(parsed.sections[2].text.contains("Open Network Ports"));

        // 5.3 sits cleanly on page 12 ONLY!
        assert_eq!(parsed.sections[3].page, Some(12));
        assert_eq!(
            parsed.sections[3].heading_path,
            vec![
                "5. Technical Specifications",
                "5.3. Performance & Security Optimization"
            ]
        );
        assert!(parsed.sections[3].text.contains("OWASP Top 10"));
    }
}
