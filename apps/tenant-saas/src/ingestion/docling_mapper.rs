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
    // Track caption $refs claimed by tables/pictures so we don't emit them
    // a second time as standalone orphan prose paragraphs.
    let mut claimed_captions: HashSet<String> = HashSet::new();
    for t in &doc.tables {
        for c in &t.captions {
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

    let mut mapper = MapperState::new(doc, limits, include_images, claimed_captions);
    for child in &doc.body.children {
        mapper.visit_ref(&child.ref_path, 0)?;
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

struct MapperState<'a> {
    doc: &'a DoclingDocument,
    limits: &'a ParseLimits,
    include_images: bool,
    claimed_captions: HashSet<String>,
    visited_refs: HashSet<String>,
    sections: Vec<Section>,
    figures: Vec<ExtractedFigure>,
    heading_stack: Vec<(u8, String)>,
    prose_buf: String,
    prose_page: Option<u32>,
    has_body: bool,
    pending_heading_line: Option<String>,
    running_chars: usize,
}

impl<'a> MapperState<'a> {
    fn new(
        doc: &'a DoclingDocument,
        limits: &'a ParseLimits,
        include_images: bool,
        claimed_captions: HashSet<String>,
    ) -> Self {
        Self {
            doc,
            limits,
            include_images,
            claimed_captions,
            visited_refs: HashSet::new(),
            sections: Vec::new(),
            figures: Vec::new(),
            heading_stack: Vec::new(),
            prose_buf: String::new(),
            prose_page: None,
            has_body: false,
            pending_heading_line: None,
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
                self.handle_picture(picture)?;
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
        if label == "caption" && self.claimed_captions.contains(ref_path) {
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
        }

        if label == "title" || label == "section_header" {
            let level = if label == "title" {
                item.level.unwrap_or(1).clamp(1, 6)
            } else {
                item.level.unwrap_or(2).clamp(1, 6)
            };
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

    fn handle_table(&mut self, table: &DoclingTable) -> Result<(), ParseError> {
        if is_furniture(table.content_layer.as_deref(), table.label.as_deref()) {
            return Ok(());
        }
        let Some(data) = table.data.as_ref() else {
            return Ok(());
        };
        let Some(md_table) = render_markdown_table(data) else {
            return Ok(());
        };

        let pending_heading = if !self.has_body {
            self.pending_heading_line.take()
        } else {
            None
        };
        self.flush_prose();

        let caption = self.resolve_captions(&table.captions);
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

        let mut parts = Vec::new();
        if let Some(h) = pending_heading {
            parts.push(h);
        }
        if let Some(cap) = caption.as_deref() {
            parts.push(cap.to_owned());
        }
        parts.push(md_table);
        let text = parts.join("\n\n");
        self.track_chars(&text)?;

        let (heading, heading_path, heading_level) = self.current_heading_meta();
        self.sections.push(Section {
            text,
            page,
            heading,
            heading_path,
            heading_level,
            element_type: ElementType::Table,
            source_type: SourceType::Extracted,
            figure_id: None,
            caption,
            bbox,
        });
        Ok(())
    }

    fn handle_picture(&mut self, picture: &DoclingPicture) -> Result<(), ParseError> {
        if !self.include_images {
            return Ok(());
        }
        if is_furniture(picture.content_layer.as_deref(), picture.label.as_deref()) {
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

        let page = prov_page(&picture.prov).unwrap_or(1);
        if page > self.limits.max_pdf_pages {
            return Err(ParseError::TooManyPages);
        }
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

fn render_markdown_table(data: &DoclingTableData) -> Option<String> {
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

    // Trim completely empty trailing/all-empty rows.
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

    // Count leading column_header rows (if every row is marked header, treat only row 0 as header).
    let mut header_rows = rows
        .iter()
        .take_while(|r| r.iter().any(|c| c.column_header))
        .count();
    if header_rows == 0 || header_rows >= rows.len() {
        header_rows = 1;
    } else {
        header_rows = header_rows.min(3);
    }

    let mut header_cells = Vec::with_capacity(num_cols);
    for col in 0..num_cols {
        let mut parts: Vec<String> = Vec::new();
        for row in rows.iter().take(header_rows) {
            let text = clean_table_cell(&row[col].text);
            if !text.is_empty() && parts.last().map(String::as_str) != Some(text.as_str()) {
                parts.push(text);
            }
        }
        header_cells.push(parts.join(" / "));
    }

    let mut lines = Vec::with_capacity(rows.len() - header_rows + 2);
    lines.push(format!("| {} |", header_cells.join(" | ")));
    lines.push(format!("| {} |", vec!["---"; num_cols].join(" | ")));
    for row in rows.iter().skip(header_rows) {
        let cells: Vec<String> = row.iter().map(|c| clean_table_cell(&c.text)).collect();
        lines.push(format!("| {} |", cells.join(" | ")));
    }
    Some(lines.join("\n"))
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
}
