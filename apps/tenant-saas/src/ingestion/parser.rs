//! Turns raw document bytes into normalized text sections.
//!
//! Synchronous and CPU-bound. The ingestion service runs it inside
//! `spawn_blocking` under a timeout and a semaphore permit.

use std::{
    collections::{BTreeMap, HashSet},
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use flate2::read::ZlibDecoder;
use pdf_extract::{
    content::Content, output_doc_page, Dictionary, Document, Object, ObjectId, PlainTextOutput,
    Stream,
};
use serde::{Deserialize, Serialize};

use super::normalize::{
    decompose_pdf_ligatures, normalize, normalize_newlines, strip_control_chars,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ElementType {
    #[default]
    Text,
    Table,
    Figure,
    Mixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    #[default]
    Extracted,
    VisionGenerated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
    pub coord_origin: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Section {
    pub text: String,
    pub page: Option<u32>,
    pub heading: Option<String>,
    /// Full hierarchical heading breadcrumb (e.g. `["Rule Book", "9. Code Management"]`).
    pub heading_path: Vec<String>,
    /// Heading depth (`1..=6` for Markdown ATX, `2..=4` for detected numbered headings).
    pub heading_level: Option<u8>,
    #[serde(default)]
    pub element_type: ElementType,
    #[serde(default)]
    pub source_type: SourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<BoundingBox>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ParsedDocument {
    pub sections: Vec<Section>,
    pub char_count: usize,
    #[serde(default)]
    pub parser_name: String,
    #[serde(default)]
    pub parser_version: String,
    #[serde(default)]
    pub figures: Vec<ExtractedFigure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractedFigure {
    pub figure_id: String,
    pub figure_index: usize,
    pub page: u32,
    /// Reading-order insertion index into `ParsedDocument::sections`.
    pub insert_after_section: usize,
    /// Inherited from Docling's structural reading order.
    pub heading: Option<String>,
    pub heading_path: Vec<String>,
    pub surrounding_text: String,
    pub caption: Option<String>,
    pub classification: Option<String>,
    /// OCR/PDF text nodes Docling attached as `children` of this picture.
    #[serde(default)]
    pub embedded_text: Vec<String>,
    pub width_px: u32,
    pub height_px: u32,
    pub page_area_bps: u32,
    pub bbox: Option<BoundingBox>,
    pub mime_type: String,
    pub image_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParseLimits {
    pub max_pdf_pages: u32,
    pub max_chars: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum CorruptReason {
    #[error("invalid utf-8")]
    InvalidUtf8,
    #[error("encrypted pdf")]
    EncryptedPdf,
    #[error("nested pdf stream filters")]
    NestedStreamFilters,
    #[error("pdf page tree cycle")]
    PageTreeCycle,
    #[error("pdf missing mediabox")]
    MissingMediaBox,
    #[error("pdf xobject cycle")]
    XObjectCycle,
    #[error("pdf xobject limit exceeded")]
    XObjectLimitExceeded,
    #[error("pdf parse error")]
    PdfParseError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ParseError {
    #[error("unsupported format")]
    Unsupported,
    #[error("document too large")]
    TooLarge,
    #[error("pdf exceeds maximum page count")]
    TooManyPages,
    #[error("document is empty")]
    Empty,
    /// Static reason only, never parser output.
    #[error("corrupt document: {0}")]
    Corrupt(CorruptReason),
}

#[derive(Debug, thiserror::Error)]
pub enum IsolatedParseError {
    #[error("pdf parse timed out")]
    Timeout,
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("isolated pdf parser failed: {0}")]
    Subprocess(String),
}

pub fn parse(
    bytes: &[u8],
    mime_type: &str,
    limits: &ParseLimits,
) -> Result<ParsedDocument, ParseError> {
    let sections = match mime_type {
        "text/plain" => parse_text(bytes)?,
        "text/markdown" => parse_markdown(bytes)?,
        "application/pdf" => parse_pdf(bytes, limits)?,
        _ => return Err(ParseError::Unsupported),
    };

    let sections: Vec<Section> = sections
        .into_iter()
        .filter(|s| !s.text.is_empty())
        .collect();
    let char_count: usize = sections.iter().map(|s| s.text.chars().count()).sum();
    if char_count > limits.max_chars {
        return Err(ParseError::TooLarge);
    }
    if sections.is_empty() {
        return Err(ParseError::Empty);
    }
    let parser_name = match mime_type {
        "text/plain" => "plain_text",
        "text/markdown" => "markdown",
        "application/pdf" => "builtin",
        _ => unreachable!(),
    };
    Ok(ParsedDocument {
        sections,
        char_count,
        parser_name: parser_name.to_owned(),
        parser_version: "builtin".to_owned(),
        figures: Vec::new(),
    })
}

fn decode(bytes: &[u8]) -> Result<&str, ParseError> {
    std::str::from_utf8(bytes).map_err(|_| ParseError::Corrupt(CorruptReason::InvalidUtf8))
}

fn parse_text(bytes: &[u8]) -> Result<Vec<Section>, ParseError> {
    let text = strip_control_chars(&normalize_newlines(decode(bytes)?));
    let mut stack: Vec<(u8, String)> = Vec::new();
    Ok(split_plain_sections(&text, false, None, &mut stack))
}

fn parse_markdown(bytes: &[u8]) -> Result<Vec<Section>, ParseError> {
    // Line endings and control characters first so heading detection sees clean lines.
    let text = strip_control_chars(&normalize_newlines(decode(bytes)?));

    let mut sections = Vec::new();
    let mut buf = String::new();
    let mut stack: Vec<(u8, String)> = Vec::new();
    let mut heading: Option<String> = None;
    let mut heading_path: Vec<String> = Vec::new();
    let mut heading_level: Option<u8> = None;
    let mut has_body = false;
    let mut fence: Option<(char, usize)> = None;

    let mut flush = |buf: &mut String,
                     heading: &Option<String>,
                     heading_path: &[String],
                     heading_level: Option<u8>| {
        let normalized = normalize(buf, false);
        if !normalized.is_empty() {
            sections.push(Section {
                text: normalized,
                page: None,
                heading: heading.clone(),
                heading_path: heading_path.to_vec(),
                heading_level,
                ..Section::default()
            });
        }
        buf.clear();
    };

    for line in text.split('\n') {
        if let Some(marker) = fence_marker(line) {
            match fence {
                None => fence = Some(marker),
                Some((c, n)) if marker.0 == c && marker.1 >= n && line.trim().len() == marker.1 => {
                    fence = None
                }
                Some(_) => {}
            }
            has_body = true;
        } else if fence.is_none() {
            if let Some((level, title)) = atx_heading(line) {
                // Fold container-only parent headings (e.g. `# Document Title` immediately
                // followed by `## 1. Purpose`) into the heading breadcrumb instead of
                // emitting a degenerate heading-only chunk.
                let is_container_parent = !has_body && heading_level.is_some_and(|cl| cl < level);
                if is_container_parent {
                    buf.clear();
                } else {
                    flush(&mut buf, &heading, &heading_path, heading_level);
                }
                push_heading(&mut stack, level, title.clone());
                heading = Some(title);
                heading_path = stack.iter().map(|(_, t)| t.clone()).collect();
                heading_level = Some(level);
                has_body = false;
            } else if !line.trim().is_empty() {
                has_body = true;
            }
        } else if !line.trim().is_empty() {
            has_body = true;
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(&mut buf, &heading, &heading_path, heading_level);
    Ok(sections)
}

fn push_heading(stack: &mut Vec<(u8, String)>, level: u8, title: String) {
    while stack.last().is_some_and(|(l, _)| *l >= level) {
        stack.pop();
    }
    stack.push((level, title));
}

/// Returns the fence character and run length for a line opening or closing a code fence.
fn fence_marker(line: &str) -> Option<(char, usize)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let c = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = rest.chars().take_while(|x| *x == c).count();
    if n < 3 {
        return None;
    }
    // CommonMark §4.5: backtick info strings cannot contain backticks
    // (prevents treating inline `` ```foo``` `` on one line as an open fence).
    if c == '`' && rest[n..].contains('`') {
        return None;
    }
    Some((c, n))
}

/// Matches `^#{1,6} ` and returns `(level, title)` without the hashes.
pub(crate) fn atx_heading(line: &str) -> Option<(u8, String)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) || line.as_bytes().get(hashes) != Some(&b' ') {
        return None;
    }
    let title = line[hashes..].trim().trim_end_matches('#').trim_end();
    if title.is_empty() {
        return None;
    }
    Some((hashes as u8, title.to_string()))
}

const PDF_SUBPROCESS_FLAG: &str = "--internal-parse-pdf";
const PDF_SENTINEL_BEGIN: &str = "__ANTIGRAVITY_PDF_BEGIN__";
const PDF_SENTINEL_END: &str = "__ANTIGRAVITY_PDF_END__";
const MAX_SUBPROCESS_PDF_BYTES: usize = 256 * 1024 * 1024; // 256 MiB stdin safety ceiling
const MAX_PDF_DECOMPRESSED_FLOOR: usize = 1024 * 1024; // 1 MiB minimum stream cap
const MAX_PDF_DECOMPRESSED_CEIL: usize = 64 * 1024 * 1024; // 64 MiB hard stream cap
const MAX_PDF_PARENT_DEPTH: usize = 32;
const MAX_PDF_XOBJECT_DEPTH: usize = 16;
const MAX_PDF_XOBJECT_VISITS_PER_PAGE: usize = 256;

/// Locates the executable supporting `--internal-parse-pdf`.
///
/// Inside `tenant-saas-worker`, returns `current_exe` strictly. When invoked
/// from a test harness or `tenant-saas-api`, checks sibling / parent Cargo
/// target directories for `tenant-saas-worker`.
pub fn resolve_pdf_worker_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let stem = exe.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if stem.starts_with("tenant-saas-worker") {
        return Some(exe);
    }

    let worker_name = format!("tenant-saas-worker{}", std::env::consts::EXE_SUFFIX);
    let found = [exe.parent(), exe.parent().and_then(Path::parent)]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(&worker_name))
        .find(|p| p.is_file());
    found
}

/// Entrypoint executed when `tenant-saas-worker --internal-parse-pdf <max_pages> <max_chars>`
/// runs. Reads raw PDF bytes from stdin, parses synchronously under pre-flight caps, and emits
/// framed JSON `Result<ParsedDocument, ParseError>` between sentinels.
pub fn run_pdf_subprocess_main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(2);
    let max_pdf_pages: u32 = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing max_pdf_pages arg"))?
        .parse()?;
    let max_chars: usize = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("missing max_chars arg"))?
        .parse()?;

    let mut pdf_bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_SUBPROCESS_PDF_BYTES as u64 + 1)
        .read_to_end(&mut pdf_bytes)?;

    let payload: Result<ParsedDocument, ParseError> = if pdf_bytes.len() > MAX_SUBPROCESS_PDF_BYTES
    {
        Err(ParseError::TooLarge)
    } else {
        let limits = ParseLimits {
            max_pdf_pages,
            max_chars,
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            parse(&pdf_bytes, "application/pdf", &limits)
        })) {
            Ok(res) => res,
            Err(_) => Err(ParseError::Corrupt(CorruptReason::PdfParseError)),
        }
    };

    let encoded = serde_json::to_string(&payload)?;
    let mut stdout = std::io::stdout().lock();
    writeln!(
        stdout,
        "{PDF_SENTINEL_BEGIN}\n{encoded}\n{PDF_SENTINEL_END}"
    )?;
    stdout.flush()?;
    Ok(())
}

/// Parses a PDF inside an isolated child process (`worker --internal-parse-pdf`)
/// with cleared environment, `kill_on_drop(true)`, and Unix `rlimit` caps.
pub async fn parse_pdf_isolated(
    worker_exe: &Path,
    bytes: &[u8],
    limits: &ParseLimits,
    timeout: Duration,
) -> Result<ParsedDocument, IsolatedParseError> {
    let mut cmd = tokio::process::Command::new(worker_exe);
    cmd.arg(PDF_SUBPROCESS_FLAG)
        .arg(limits.max_pdf_pages.to_string())
        .arg(limits.max_chars.to_string())
        .env_clear()
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    {
        let cpu_secs = timeout.as_secs().saturating_add(5).max(5);
        // SAFETY: `pre_exec` runs right after `fork()` and only calls async-signal-safe
        // `getrlimit` / `setrlimit` syscalls to cap address space and CPU time.
        unsafe {
            cmd.pre_exec(move || {
                apply_rlimit(libc::RLIMIT_AS, 512 * 1024 * 1024)?;
                apply_rlimit(libc::RLIMIT_CPU, cpu_secs)?;
                Ok(())
            });
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| IsolatedParseError::Subprocess(format!("spawn failed: {e}")))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| IsolatedParseError::Subprocess("missing subprocess stdin".into()))?;

    let owned_bytes = bytes.to_vec();
    let wait_fut = async move {
        use tokio::io::AsyncWriteExt as _;
        // Write stdin concurrently while waiting so large PDFs cannot deadlock on full pipe buffers.
        let write_task = tokio::spawn(async move {
            stdin.write_all(&owned_bytes).await?;
            stdin.shutdown().await
        });

        let output = child
            .wait_with_output()
            .await
            .map_err(|e| IsolatedParseError::Subprocess(format!("wait failed: {e}")))?;

        match write_task.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
            Ok(Err(e)) => {
                return Err(IsolatedParseError::Subprocess(format!("stdin write: {e}")));
            }
            Err(e) => {
                return Err(IsolatedParseError::Subprocess(format!("stdin task: {e}")));
            }
        }
        Ok(output)
    };

    let output = tokio::time::timeout(timeout, wait_fut)
        .await
        .map_err(|_| IsolatedParseError::Timeout)??;

    if !output.status.success() {
        return Err(IsolatedParseError::Parse(ParseError::Corrupt(
            CorruptReason::PdfParseError,
        )));
    }

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let json_line = stdout_str
        .split_once(PDF_SENTINEL_BEGIN)
        .and_then(|(_, rest)| rest.split_once(PDF_SENTINEL_END))
        .map(|(body, _)| body.trim())
        .ok_or_else(|| IsolatedParseError::Subprocess("missing pdf parser sentinels".into()))?;

    let decoded: Result<ParsedDocument, ParseError> = serde_json::from_str(json_line)
        .map_err(|e| IsolatedParseError::Subprocess(format!("invalid parser json: {e}")))?;
    decoded.map_err(IsolatedParseError::Parse)
}

#[cfg(unix)]
fn apply_rlimit(resource: libc::__rlimit_resource_t, limit: u64) -> std::io::Result<()> {
    let mut cur = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(resource, &mut cur) } == 0 {
        let target = (limit as libc::rlim_t).min(cur.rlim_max);
        let next = libc::rlimit {
            rlim_cur: target,
            rlim_max: cur.rlim_max,
        };
        if unsafe { libc::setrlimit(resource, &next) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

fn max_pdf_decompressed_budget(limits: &ParseLimits) -> usize {
    limits
        .max_chars
        .saturating_mul(8)
        .clamp(MAX_PDF_DECOMPRESSED_FLOOR, MAX_PDF_DECOMPRESSED_CEIL)
}

/// Runs fast in-process PDF security and structural pre-flight validation
/// (encryption, stream decompression bombs, page-tree cycles, missing MediaBox,
/// `max_pdf_pages`, and XObject `/Do` graph cycles) and returns the page count.
pub fn preflight_pdf(bytes: &[u8], limits: &ParseLimits) -> Result<u32, ParseError> {
    let (_doc, pages) = load_and_preflight_pdf(bytes, limits)?;
    Ok(pages.len() as u32)
}

fn load_and_preflight_pdf(
    bytes: &[u8],
    limits: &ParseLimits,
) -> Result<(Document, BTreeMap<u32, ObjectId>), ParseError> {
    let mut doc =
        Document::load_mem(bytes).map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
    if doc.is_encrypted() {
        doc.decrypt(b"")
            .map_err(|_| ParseError::Corrupt(CorruptReason::EncryptedPdf))?;
    }

    let decompressed_budget = max_pdf_decompressed_budget(limits);
    preflight_pdf_streams(&doc, decompressed_budget)?;
    let pages = preflight_pdf_structure(&doc, limits, decompressed_budget)?;
    Ok((doc, pages))
}

fn parse_pdf(bytes: &[u8], limits: &ParseLimits) -> Result<Vec<Section>, ParseError> {
    let (doc, pages) = load_and_preflight_pdf(bytes, limits)?;

    let mut stack: Vec<(u8, String)> = Vec::new();
    let mut out = Vec::new();
    let mut running_chars = 0usize;

    for &page_num in pages.keys() {
        let mut raw_page = String::new();
        {
            let mut dev = PlainTextOutput::new(&mut raw_page);
            output_doc_page(&doc, &mut dev, page_num)
                .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
        }
        let cleaned = decompose_pdf_ligatures(&strip_control_chars(&normalize_newlines(&raw_page)));
        running_chars = running_chars.saturating_add(cleaned.chars().count());
        if running_chars > limits.max_chars.saturating_mul(2) {
            // Early exit on runaway extraction before building sections.
            return Err(ParseError::TooLarge);
        }
        out.extend(split_plain_sections(
            &cleaned,
            true,
            Some(page_num),
            &mut stack,
        ));
    }
    Ok(out)
}

fn read_zlib_bounded(
    compressed: &[u8],
    max_bytes: usize,
    mut on_chunk: impl FnMut(&[u8]),
) -> Result<usize, ParseError> {
    let mut dec = ZlibDecoder::new(compressed).take(max_bytes as u64 + 1);
    let mut buf = [0u8; 8192];
    let mut total = 0usize;
    loop {
        match dec.read(&mut buf) {
            Ok(0) => return Ok(total),
            Ok(n) => {
                total = total.saturating_add(n);
                if total > max_bytes {
                    return Err(ParseError::TooLarge);
                }
                on_chunk(&buf[..n]);
            }
            Err(_) => return Ok(total),
        }
    }
}

fn preflight_pdf_streams(doc: &Document, max_total_bytes: usize) -> Result<(), ParseError> {
    let mut total = 0usize;
    for obj in doc.objects.values() {
        let Ok(stream) = obj.as_stream() else {
            continue;
        };
        if stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name_str)
            .ok()
            == Some("Image")
        {
            continue;
        }
        let filters = stream.filters().unwrap_or_default();
        if filters.len() > 2 {
            return Err(ParseError::Corrupt(CorruptReason::NestedStreamFilters));
        }
        let remaining = max_total_bytes.saturating_sub(total);
        let added = if filters.iter().any(|f| f == "FlateDecode") {
            read_zlib_bounded(&stream.content, remaining, |_| {})?
        } else {
            stream.content.len()
        };
        total = total.saturating_add(added);
        if total > max_total_bytes {
            return Err(ParseError::TooLarge);
        }
    }
    Ok(())
}

fn preflight_pdf_structure(
    doc: &Document,
    limits: &ParseLimits,
    max_stream_bytes: usize,
) -> Result<BTreeMap<u32, ObjectId>, ParseError> {
    // 1. Verify /Root -> /Pages tree has no /Kids cycles and enforces max_pdf_pages early.
    let catalog = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .and_then(|id| doc.get_dictionary(id).ok())
        .ok_or(ParseError::Corrupt(CorruptReason::PdfParseError))?;
    let pages_root_id = catalog
        .get(b"Pages")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or(ParseError::Corrupt(CorruptReason::PdfParseError))?;

    let mut page_tree_seen = HashSet::new();
    let mut leaf_count = 0u64;
    validate_pages_node(
        doc,
        pages_root_id,
        0,
        &mut page_tree_seen,
        &mut leaf_count,
        u64::from(limits.max_pdf_pages),
    )?;

    let pages = doc.get_pages();
    if pages.len() as u64 > u64::from(limits.max_pdf_pages) {
        return Err(ParseError::TooManyPages);
    }

    // 2. For every page: walk /Parent once (cycle guard), verify inherited /MediaBox,
    //    and guard /XObject /Do cycles & DAG bombs.
    for &page_id in pages.values() {
        let page_dict = doc
            .get_dictionary(page_id)
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
        let ancestors = page_ancestors(doc, page_id, page_dict)?;

        let mediabox = ancestors
            .iter()
            .find_map(|d| d.get(b"MediaBox").ok())
            .ok_or(ParseError::Corrupt(CorruptReason::MissingMediaBox))?;
        let arr = deref_obj(doc, mediabox)?
            .as_array()
            .map_err(|_| ParseError::Corrupt(CorruptReason::MissingMediaBox))?;
        if arr.len() < 4
            || arr[..4].iter().any(|item| {
                !matches!(
                    deref_obj(doc, item),
                    Ok(Object::Integer(_)) | Ok(Object::Real(_))
                )
            })
        {
            return Err(ParseError::Corrupt(CorruptReason::MissingMediaBox));
        }

        let page_resources = ancestors.iter().find_map(|d| {
            d.get(b"Resources")
                .ok()
                .and_then(|o| deref_obj(doc, o).ok())
                .and_then(|o| o.as_dict().ok())
        });
        let mut combined = Vec::new();
        for sid in doc.get_page_contents(page_id) {
            if let Ok(stream) = doc.get_object(sid).and_then(Object::as_stream) {
                let bytes = safe_stream_bytes(stream, max_stream_bytes)?;
                if combined.len().saturating_add(bytes.len()) > max_stream_bytes {
                    return Err(ParseError::TooLarge);
                }
                combined.extend_from_slice(&bytes);
            }
        }
        let mut active_xobjs = HashSet::new();
        let mut visits = 0usize;
        check_xobject_do_graph(
            doc,
            &combined,
            page_resources,
            max_stream_bytes,
            0,
            &mut visits,
            &mut active_xobjs,
        )?;
    }

    Ok(pages)
}

fn validate_pages_node(
    doc: &Document,
    node_id: ObjectId,
    depth: usize,
    seen: &mut HashSet<ObjectId>,
    leaf_count: &mut u64,
    max_pages: u64,
) -> Result<(), ParseError> {
    if depth > MAX_PDF_PARENT_DEPTH || !seen.insert(node_id) {
        return Err(ParseError::Corrupt(CorruptReason::PageTreeCycle));
    }
    let dict = doc
        .get_dictionary(node_id)
        .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
    if let Ok(kids) = dict.get(b"Kids").and_then(Object::as_array) {
        for kid in kids {
            let kid_id = kid
                .as_reference()
                .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
            validate_pages_node(doc, kid_id, depth + 1, seen, leaf_count, max_pages)?;
        }
    } else {
        *leaf_count += 1;
        if *leaf_count > max_pages {
            return Err(ParseError::TooManyPages);
        }
    }
    Ok(())
}

fn page_ancestors<'a>(
    doc: &'a Document,
    page_id: ObjectId,
    page_dict: &'a Dictionary,
) -> Result<Vec<&'a Dictionary>, ParseError> {
    let mut visited = HashSet::from([page_id]);
    let mut chain = vec![page_dict];
    let mut cur = page_dict;
    while let Ok(parent_obj) = cur.get(b"Parent") {
        let parent_id = parent_obj
            .as_reference()
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
        if chain.len() > MAX_PDF_PARENT_DEPTH || !visited.insert(parent_id) {
            return Err(ParseError::Corrupt(CorruptReason::PageTreeCycle));
        }
        cur = doc
            .get_dictionary(parent_id)
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
        chain.push(cur);
    }
    Ok(chain)
}

fn deref_obj<'a>(doc: &'a Document, obj: &'a Object) -> Result<&'a Object, ParseError> {
    match obj {
        Object::Reference(id) => doc
            .get_object(*id)
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError)),
        other => Ok(other),
    }
}

fn safe_stream_bytes(stream: &Stream, max_bytes: usize) -> Result<Vec<u8>, ParseError> {
    let filters = stream.filters().unwrap_or_default();
    if filters.is_empty() {
        if stream.content.len() > max_bytes {
            return Err(ParseError::TooLarge);
        }
        return Ok(stream.content.clone());
    }
    if filters == ["FlateDecode"] {
        let mut out = Vec::new();
        read_zlib_bounded(&stream.content, max_bytes, |chunk| {
            out.extend_from_slice(chunk);
        })?;
        return Ok(out);
    }
    stream
        .decompressed_content()
        .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))
}

fn check_xobject_do_graph(
    doc: &Document,
    content_bytes: &[u8],
    resources: Option<&Dictionary>,
    max_stream_bytes: usize,
    depth: usize,
    visits: &mut usize,
    active: &mut HashSet<ObjectId>,
) -> Result<(), ParseError> {
    let Some(res) = resources else {
        return Ok(());
    };
    let Ok(xobj_raw) = res.get(b"XObject") else {
        return Ok(());
    };
    let Ok(xobjs) = deref_obj(doc, xobj_raw).and_then(|o| {
        o.as_dict()
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))
    }) else {
        return Ok(());
    };

    let Ok(content) = Content::decode(content_bytes) else {
        return Ok(());
    };

    for op in content.operations {
        if op.operator != "Do" {
            continue;
        }
        let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
            continue;
        };
        let Ok(entry) = xobjs.get(name) else {
            continue;
        };
        let Object::Reference(xid) = *entry else {
            continue;
        };
        let stream = doc
            .get_object(xid)
            .and_then(Object::as_stream)
            .map_err(|_| ParseError::Corrupt(CorruptReason::PdfParseError))?;
        if stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name_str)
            .ok()
            != Some("Form")
        {
            continue;
        }
        if !active.insert(xid) {
            return Err(ParseError::Corrupt(CorruptReason::XObjectCycle));
        }
        if depth >= MAX_PDF_XOBJECT_DEPTH {
            active.remove(&xid);
            return Err(ParseError::Corrupt(CorruptReason::XObjectLimitExceeded));
        }
        *visits += 1;
        if *visits > MAX_PDF_XOBJECT_VISITS_PER_PAGE {
            active.remove(&xid);
            return Err(ParseError::Corrupt(CorruptReason::XObjectLimitExceeded));
        }

        let sub_resources = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(|o| deref_obj(doc, o).ok())
            .and_then(|o| o.as_dict().ok())
            .or(Some(res));
        let sub_bytes = safe_stream_bytes(stream, max_stream_bytes)?;
        let res_sub = check_xobject_do_graph(
            doc,
            &sub_bytes,
            sub_resources,
            max_stream_bytes,
            depth + 1,
            visits,
            active,
        );
        active.remove(&xid);
        res_sub?;
    }
    Ok(())
}

/// Conservative numbered-heading splitter for `text/plain` and `application/pdf`.
///
/// Only splits on unambiguous standalone section headings (such as
/// `3. Working Hours, Attendance and Leave`, `3.1 Overtime`, or
/// `Section 7: Passwords and Account Security`) that are preceded by a blank
/// line (or start of text) and followed by non-heading body text, avoiding
/// false splits on inline or double-spaced numbered lists.
fn split_plain_sections(
    text: &str,
    is_pdf: bool,
    page: Option<u32>,
    stack: &mut Vec<(u8, String)>,
) -> Vec<Section> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut sections = Vec::new();
    let mut buf = String::new();
    let mut has_body = false;

    let current_meta = |stack: &[(u8, String)]| {
        let heading = stack.last().map(|(_, t)| t.clone());
        let path: Vec<String> = stack.iter().map(|(_, t)| t.clone()).collect();
        let level = stack.last().map(|(l, _)| *l);
        (heading, path, level)
    };

    let mut flush = |buf: &mut String, stack: &[(u8, String)]| {
        let normalized = normalize(buf, is_pdf);
        if !normalized.is_empty() {
            let (heading, heading_path, heading_level) = current_meta(stack);
            sections.push(Section {
                text: normalized,
                page,
                heading,
                heading_path,
                heading_level,
                ..Section::default()
            });
        }
        buf.clear();
    };

    for (idx, &line) in lines.iter().enumerate() {
        let prev_blank_or_start = idx == 0 || lines[idx - 1].trim().is_empty();
        let mut matched_heading = false;
        if prev_blank_or_start {
            if let Some((level, title)) = plain_numbered_heading(line) {
                // Guard against numbered lists: require both (a) a following non-blank line
                // that is body prose (or a deeper subheading), not a sibling numbered item,
                // and (b) not immediately following a sibling numbered item with no prose
                // between them (prevents misclassifying the final item of a double-spaced list).
                let prev_non_blank = lines[..idx]
                    .iter()
                    .rev()
                    .copied()
                    .find(|l| !l.trim().is_empty());
                let prev_is_sibling_numbered = prev_non_blank.is_some_and(|prev| {
                    plain_numbered_heading(prev).is_some_and(|(prev_level, _)| prev_level >= level)
                });
                let next_non_blank = lines[idx + 1..]
                    .iter()
                    .copied()
                    .find(|l| !l.trim().is_empty());
                let looks_like_list_item = prev_is_sibling_numbered
                    || match next_non_blank {
                        None => true,
                        Some(next) => plain_numbered_heading(next)
                            .is_some_and(|(next_level, _)| next_level <= level),
                    };
                if !looks_like_list_item {
                    let is_container_parent =
                        !has_body && stack.last().is_some_and(|(cl, _)| *cl < level);
                    if is_container_parent {
                        buf.clear();
                    } else {
                        flush(&mut buf, stack);
                    }
                    push_heading(stack, level, title);
                    has_body = false;
                    matched_heading = true;
                }
            }
        }
        if !matched_heading && !line.trim().is_empty() {
            has_body = true;
        }
        buf.push_str(line);
        buf.push('\n');
    }
    flush(&mut buf, stack);
    sections
}

/// Conservatively matches standalone numbered headings in plain text / PDFs:
/// - `3. Working Hours, Attendance and Leave` (level 2)
/// - `3.1 Overtime Policy` (level 3)
/// - `3.1.2 Approval Process` (level 4)
/// - `Section 7: Passwords and Account Security` / `Article 2 - Scope` (level 2)
fn plain_numbered_heading(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.len() > 100 {
        return None;
    }
    if trimmed.split_whitespace().count() > 12 {
        return None;
    }
    if matches!(
        trimmed.chars().last(),
        Some('.' | ',' | ';' | ':' | '?' | '!')
    ) {
        return None;
    }

    // Pattern A: `Section 7: Title`, `Article 2. Title`, `Chapter 1 - Title`
    for kw in ["section ", "article ", "chapter "] {
        if trimmed
            .as_bytes()
            .get(..kw.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(kw.as_bytes()))
        {
            let after_kw = trimmed[kw.len()..].trim_start();
            let (level, rest) = parse_section_number(after_kw, true)?;
            let rest = rest
                .trim_start_matches([':', '.', '-', '\u{2013}', '\u{2014}'])
                .trim_start();
            if is_valid_heading_title(rest) {
                return Some((level, trimmed.to_string()));
            }
            return None;
        }
    }

    // Pattern B: `3. Title`, `3.1 Title`, `3.1.2 Title`
    let (level, rest) = parse_section_number(trimmed, false)?;
    if is_valid_heading_title(rest) {
        Some((level, trimmed.to_string()))
    } else {
        None
    }
}

/// Parses `N.`, `N.M`, `N.M.K` (with optional trailing `.` for multi-part) followed by whitespace.
/// When `allow_bare_int` is `false`, a single integer MUST have a trailing dot (`3. `).
fn parse_section_number(s: &str, allow_bare_int: bool) -> Option<(u8, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut parts = 0u8;
    let mut has_dot = false;

    loop {
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let digits = i - start;
        if digits == 0 || digits > 2 {
            return None;
        }
        parts += 1;
        if parts > 3 {
            return None;
        }
        if bytes.get(i) == Some(&b'.') {
            has_dot = true;
            i += 1;
            if i < bytes.len() && bytes[i].is_ascii_digit() {
                continue;
            }
        }
        break;
    }

    if parts == 1 && !has_dot && !allow_bare_int {
        return None;
    }
    // Must be followed by whitespace (or separator when `allow_bare_int`).
    let rest = &s[i..];
    if !allow_bare_int && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    if allow_bare_int
        && !rest.starts_with(|c: char| {
            c.is_whitespace() || matches!(c, ':' | '.' | '-' | '\u{2013}' | '\u{2014}')
        })
    {
        return None;
    }
    let level = (parts + 1).min(4);
    Some((level, rest.trim_start()))
}

fn is_valid_heading_title(title: &str) -> bool {
    let mut chars = title.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase() && title.chars().any(|c| c.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &[u8] = include_bytes!("../../tests/fixtures/ingestion/simple.txt");
    const HEADINGS: &[u8] = include_bytes!("../../tests/fixtures/ingestion/headings.md");
    const TWO_PAGES: &[u8] = include_bytes!("../../tests/fixtures/ingestion/two_pages.pdf");
    const EMPTY_PDF: &[u8] = include_bytes!("../../tests/fixtures/ingestion/empty_text_layer.pdf");
    const CORRUPT: &[u8] = include_bytes!("../../tests/fixtures/ingestion/corrupt.pdf");
    const CRLF: &[u8] = include_bytes!("../../tests/fixtures/ingestion/crlf.txt");
    const BOM: &[u8] = include_bytes!("../../tests/fixtures/ingestion/bom_control_chars.txt");

    fn limits() -> ParseLimits {
        ParseLimits {
            max_pdf_pages: 100,
            max_chars: 1_000_000,
        }
    }

    #[test]
    fn plain_text_is_one_section_without_page() {
        let doc = parse(SIMPLE, "text/plain", &limits()).unwrap();
        assert_eq!(doc.sections.len(), 1);
        assert_eq!(doc.sections[0].page, None);
        assert_eq!(doc.sections[0].heading, None);
        assert!(doc.sections[0].text.starts_with("Hello"));
        assert_eq!(doc.char_count, doc.sections[0].text.chars().count());
    }

    #[test]
    fn invalid_utf8_is_corrupt() {
        for mime in ["text/plain", "text/markdown"] {
            let err = parse(&[0xff, 0xfe, 0xfd], mime, &limits()).unwrap_err();
            assert!(matches!(
                err,
                ParseError::Corrupt(CorruptReason::InvalidUtf8)
            ));
        }
    }

    #[test]
    fn markdown_splits_at_headings_and_ignores_fenced_hashes() {
        let doc = parse(HEADINGS, "text/markdown", &limits()).unwrap();
        let headings: Vec<_> = doc.sections.iter().map(|s| s.heading.as_deref()).collect();
        assert_eq!(
            headings,
            vec![None, Some("Title"), Some("Second"), Some("Third")]
        );
        assert!(doc.sections[1].text.starts_with("# Title"));
        let second = &doc.sections[2];
        assert!(second.text.contains("# not a heading"));
        assert!(second.text.contains("```"));
    }

    #[test]
    fn markdown_hash_without_space_is_not_a_heading() {
        let doc = parse(b"#nope\nbody", "text/markdown", &limits()).unwrap();
        assert_eq!(doc.sections.len(), 1);
        assert_eq!(doc.sections[0].heading, None);
    }

    #[test]
    fn pdf_gives_one_section_per_page() {
        let doc = parse(TWO_PAGES, "application/pdf", &limits()).unwrap();
        assert_eq!(doc.sections.len(), 2);
        assert_eq!(doc.sections[0].page, Some(1));
        assert_eq!(doc.sections[1].page, Some(2));
        assert!(doc.sections[0].text.contains("First page"));
        assert!(doc.sections[1].text.contains("Second page"));
    }

    #[test]
    fn pdf_without_text_layer_is_empty() {
        let err = parse(EMPTY_PDF, "application/pdf", &limits()).unwrap_err();
        assert!(matches!(err, ParseError::Empty), "{err:?}");
    }

    #[test]
    fn corrupt_pdf_is_corrupt() {
        let err = parse(CORRUPT, "application/pdf", &limits()).unwrap_err();
        assert!(
            matches!(err, ParseError::Corrupt(CorruptReason::PdfParseError)),
            "{err:?}"
        );
    }

    #[test]
    fn pdf_page_limit_is_enforced() {
        let l = ParseLimits {
            max_pdf_pages: 1,
            ..limits()
        };
        let err = parse(TWO_PAGES, "application/pdf", &l).unwrap_err();
        assert!(matches!(err, ParseError::TooManyPages));
    }

    #[test]
    fn crlf_is_normalized() {
        let doc = parse(CRLF, "text/plain", &limits()).unwrap();
        assert!(!doc.sections[0].text.contains('\r'));
        assert!(doc.sections[0].text.contains("line one\nline two"));
    }

    #[test]
    fn bom_and_control_chars_are_removed() {
        let doc = parse(BOM, "text/plain", &limits()).unwrap();
        let t = &doc.sections[0].text;
        assert!(t.starts_with("Visible"));
        assert!(!t
            .chars()
            .any(|c| c == '\u{FEFF}' || c == '\0' || c == '\u{7}'));
    }

    #[test]
    fn max_chars_is_enforced() {
        let l = ParseLimits {
            max_chars: 5,
            ..limits()
        };
        let err = parse(b"123456", "text/plain", &l).unwrap_err();
        assert!(matches!(err, ParseError::TooLarge));
        assert!(parse(b"12345", "text/plain", &l).is_ok());
    }

    #[test]
    fn unknown_mime_is_unsupported() {
        let err = parse(b"x", "image/png", &limits()).unwrap_err();
        assert!(matches!(err, ParseError::Unsupported));
    }

    #[test]
    fn markdown_tracks_heading_hierarchy_and_folds_container_headings() {
        let md = b"# IT COMPANY RULE BOOK\n\n\
## 1. Purpose and Scope\n\n\
Applies to all staff.\n\n\
## 2. Security\n\n\
### 2.1 Passwords\n\n\
Never share passwords.\n\n\
## 3. Leave\n\n\
Request leave in advance.\n";
        let doc = parse(md, "text/markdown", &limits()).unwrap();
        let meta: Vec<_> = doc
            .sections
            .iter()
            .map(|s| {
                (
                    s.heading.as_deref(),
                    s.heading_path.clone(),
                    s.heading_level,
                )
            })
            .collect();
        assert_eq!(
            meta,
            vec![
                (
                    Some("1. Purpose and Scope"),
                    vec!["IT COMPANY RULE BOOK".into(), "1. Purpose and Scope".into()],
                    Some(2)
                ),
                (
                    Some("2.1 Passwords"),
                    vec![
                        "IT COMPANY RULE BOOK".into(),
                        "2. Security".into(),
                        "2.1 Passwords".into()
                    ],
                    Some(3)
                ),
                (
                    Some("3. Leave"),
                    vec!["IT COMPANY RULE BOOK".into(), "3. Leave".into()],
                    Some(2)
                ),
            ]
        );
    }

    #[test]
    fn plain_text_detects_numbered_section_headings_conservatively() {
        let txt = b"IT COMPANY RULE BOOK\n\n\
1. Purpose and Scope\n\
Applies to everyone working with Northstar.\n\n\
2. Security Policy\n\n\
2.1 Passwords\n\
Never share passwords or tokens.\n\n\
Section 3: Incident Reporting\n\
Report lost devices immediately.\n";
        let doc = parse(txt, "text/plain", &limits()).unwrap();
        let headings: Vec<_> = doc.sections.iter().map(|s| s.heading.as_deref()).collect();
        assert_eq!(
            headings,
            vec![
                None,
                Some("1. Purpose and Scope"),
                Some("2.1 Passwords"),
                Some("Section 3: Incident Reporting"),
            ]
        );
        assert_eq!(
            doc.sections[2].heading_path,
            vec!["2. Security Policy", "2.1 Passwords"]
        );
    }

    #[test]
    fn plain_text_does_not_split_numbered_lists_as_headings() {
        let single_spaced = b"Follow these steps:\n\n\
1. Open the portal\n\
2. Click submit\n\
3. Wait for approval\n";
        let doc1 = parse(single_spaced, "text/plain", &limits()).unwrap();
        assert_eq!(doc1.sections.len(), 1);
        assert_eq!(doc1.sections[0].heading, None);

        let double_spaced = b"Follow these steps:\n\n\
1. Open the portal\n\n\
2. Click submit\n\n\
3. Wait for approval\n\n\
Contact IT if you encounter issues.\n";
        let doc2 = parse(double_spaced, "text/plain", &limits()).unwrap();
        assert_eq!(doc2.sections.len(), 1);
        assert_eq!(doc2.sections[0].heading, None);
    }

    #[test]
    fn pdf_plain_sections_carry_heading_across_pages() {
        let mut stack = Vec::new();
        let p1 = split_plain_sections(
            "7. Passwords and Account Security\n\nNever share passwords.",
            true,
            Some(1),
            &mut stack,
        );
        let p2 = split_plain_sections(
            "Enable MFA wherever supported.\n\n8. Confidentiality\n\nProtect customer data.",
            true,
            Some(2),
            &mut stack,
        );
        assert_eq!(p1.len(), 1);
        assert_eq!(
            p1[0].heading.as_deref(),
            Some("7. Passwords and Account Security")
        );
        assert_eq!(p1[0].page, Some(1));
        assert_eq!(p2.len(), 2);
        assert_eq!(
            p2[0].heading.as_deref(),
            Some("7. Passwords and Account Security")
        );
        assert_eq!(p2[0].page, Some(2));
        assert_eq!(p2[1].heading.as_deref(), Some("8. Confidentiality"));
        assert_eq!(p2[1].page, Some(2));
    }

    #[test]
    fn whitespace_only_is_empty() {
        let err = parse(b" \r\n\t\n", "text/plain", &limits()).unwrap_err();
        assert!(matches!(err, ParseError::Empty));
    }

    #[test]
    fn plain_numbered_heading_handles_cjk_and_unicode_without_panic() {
        let txt = "公司员工手册\n\nCafés — Overview\n\n1. 公司员工手册\nBody one.\n\nSection 3: Cafés — Overview\nBody two.\n";
        let doc = parse(txt.as_bytes(), "text/plain", &limits()).unwrap();
        assert!(!doc.sections.is_empty());
        assert!(plain_numbered_heading("公司员工手册").is_none());
        assert!(plain_numbered_heading("Cafés — Overview").is_none());
    }

    #[test]
    fn markdown_ignores_backticks_in_fence_info_string() {
        // CommonMark spec: backtick info strings cannot contain backticks, so inline ```foo```
        // must NOT open a fence that swallows the following ATX heading.
        let md = b"```inline`code\n\n# Visible Heading\n\nContent under heading.\n";
        let doc = parse(md, "text/markdown", &limits()).unwrap();
        assert!(
            doc.sections
                .iter()
                .any(|s| s.heading.as_deref() == Some("Visible Heading")),
            "heading must not be swallowed: {:?}",
            doc.sections
        );
    }

    fn build_minimal_pdf(page_texts: &[&str]) -> Vec<u8> {
        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Font".to_vec())),
            ("Subtype", Object::Name(b"Type1".to_vec())),
            ("BaseFont", Object::Name(b"Helvetica".to_vec())),
            ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
        ]));
        let resources = Dictionary::from_iter(vec![(
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![("F1", font_id.into())])),
        )]);

        let mut kid_ids = Vec::with_capacity(page_texts.len());
        for text in page_texts {
            let content = format!("BT\n/F1 12 Tf\n72 720 Td\n({text}) Tj\nET\n");
            let content_id = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
            let page_id = doc.add_object(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Page".to_vec())),
                ("Parent", pages_id.into()),
                (
                    "MediaBox",
                    Object::Array(vec![0.into(), 0.into(), 612.into(), 792.into()]),
                ),
                ("Resources", Object::Dictionary(resources.clone())),
                ("Contents", content_id.into()),
            ]));
            kid_ids.push(page_id.into());
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Count", (page_texts.len() as i64).into()),
                ("Kids", Object::Array(kid_ids)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", pages_id.into()),
        ]));
        doc.trailer.set("Root", catalog_id);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn preflight_rejects_flate_bomb_parent_cycle_xobject_cycle_and_mid_page_corruption() {
        // 0. Baseline valid 2-page PDF parses cleanly.
        let valid = build_minimal_pdf(&["Page One Text", "Page Two Text"]);
        let parsed = parse(&valid, "application/pdf", &limits()).unwrap();
        assert_eq!(parsed.sections.len(), 2);

        // Enforce max_pdf_pages -> TooManyPages
        let err = parse(
            &valid,
            "application/pdf",
            &ParseLimits {
                max_pdf_pages: 1,
                max_chars: 1_000_000,
            },
        )
        .unwrap_err();
        assert!(matches!(err, ParseError::TooManyPages), "{err:?}");

        // 1. FlateDecode decompression bomb (> MAX_PDF_DECOMPRESSED_FLOOR = 1 MiB) -> TooLarge
        {
            use flate2::{write::ZlibEncoder, Compression};
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
            enc.write_all(&vec![b'A'; 2 * 1024 * 1024]).unwrap();
            let compressed = enc.finish().unwrap();

            let mut doc = Document::load_mem(&valid).unwrap();
            let bomb_dict = Dictionary::from_iter(vec![
                ("Filter", Object::Name(b"FlateDecode".to_vec())),
                ("Length", (compressed.len() as i64).into()),
            ]);
            doc.add_object(Stream::new(bomb_dict, compressed));
            let mut bomb_bytes = Vec::new();
            doc.save_to(&mut bomb_bytes).unwrap();

            let bomb_limits = ParseLimits {
                max_pdf_pages: 100,
                max_chars: 100_000, // budget = MAX_PDF_DECOMPRESSED_FLOOR (1 MiB)
            };
            let err = parse(&bomb_bytes, "application/pdf", &bomb_limits).unwrap_err();
            assert!(matches!(err, ParseError::TooLarge), "{err:?}");
        }

        // 2. /Parent cycle -> ParseError::Corrupt
        {
            let mut doc = Document::load_mem(&valid).unwrap();
            let pages_id = doc
                .trailer
                .get(b"Root")
                .unwrap()
                .as_reference()
                .and_then(|id| doc.get_dictionary(id))
                .unwrap()
                .get(b"Pages")
                .unwrap()
                .as_reference()
                .unwrap();
            doc.get_dictionary_mut(pages_id)
                .unwrap()
                .set("Parent", pages_id);
            let mut cyc_bytes = Vec::new();
            doc.save_to(&mut cyc_bytes).unwrap();

            let err = parse(&cyc_bytes, "application/pdf", &limits()).unwrap_err();
            assert!(matches!(err, ParseError::Corrupt(_)), "{err:?}");
        }

        // 3. /XObject /Do cycle -> ParseError::Corrupt
        {
            let mut doc = Document::load_mem(&valid).unwrap();
            let x_id = doc.new_object_id();
            let x_resources = Dictionary::from_iter(vec![(
                "XObject",
                Object::Dictionary(Dictionary::from_iter(vec![("LoopX", x_id.into())])),
            )]);
            let x_dict = Dictionary::from_iter(vec![
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Form".to_vec())),
                (
                    "BBox",
                    Object::Array(vec![0.into(), 0.into(), 100.into(), 100.into()]),
                ),
                ("Resources", Object::Dictionary(x_resources)),
            ]);
            doc.objects.insert(
                x_id,
                Object::Stream(Stream::new(x_dict, b"/LoopX Do".to_vec())),
            );
            let p1 = *doc.get_pages().values().next().unwrap();
            let page_dict = doc.get_dictionary_mut(p1).unwrap();
            page_dict.set(
                "Resources",
                Object::Dictionary(Dictionary::from_iter(vec![(
                    "XObject",
                    Object::Dictionary(Dictionary::from_iter(vec![("LoopX", x_id.into())])),
                )])),
            );
            let c_id = doc.add_object(Stream::new(Dictionary::new(), b"/LoopX Do".to_vec()));
            doc.get_dictionary_mut(p1).unwrap().set("Contents", c_id);
            let mut xcyc_bytes = Vec::new();
            doc.save_to(&mut xcyc_bytes).unwrap();

            let err = parse(&xcyc_bytes, "application/pdf", &limits()).unwrap_err();
            assert!(matches!(err, ParseError::Corrupt(_)), "{err:?}");
        }

        // 4. Mid-document page corruption (Page 1 valid, Page 2 missing MediaBox) fails instead of truncating!
        {
            let mut doc = Document::load_mem(&valid).unwrap();
            let p2 = *doc.get_pages().values().nth(1).unwrap();
            doc.get_dictionary_mut(p2).unwrap().remove(b"MediaBox");
            let mut bad_p2_bytes = Vec::new();
            doc.save_to(&mut bad_p2_bytes).unwrap();

            let err = parse(&bad_p2_bytes, "application/pdf", &limits()).unwrap_err();
            assert!(matches!(err, ParseError::Corrupt(_)), "{err:?}");
        }
    }

    #[tokio::test]
    async fn isolated_pdf_subprocess_parses_valid_rejects_corrupt_and_times_out() {
        let Some(worker_exe) = resolve_pdf_worker_exe() else {
            eprintln!("skipping isolated PDF subprocess test: build `tenant-saas-worker` first");
            return;
        };

        let valid = build_minimal_pdf(&["Isolated Worker Page"]);
        let parsed = parse_pdf_isolated(&worker_exe, &valid, &limits(), Duration::from_secs(10))
            .await
            .expect("valid PDF must parse via --internal-parse-pdf");
        assert_eq!(parsed.sections.len(), 1);
        assert!(parsed.sections[0].text.contains("Isolated Worker Page"));

        let err = parse_pdf_isolated(&worker_exe, CORRUPT, &limits(), Duration::from_secs(10))
            .await
            .unwrap_err();
        assert!(
            matches!(err, IsolatedParseError::Parse(ParseError::Corrupt(_))),
            "{err:?}"
        );

        let timeout_err =
            parse_pdf_isolated(&worker_exe, &valid, &limits(), Duration::from_millis(1))
                .await
                .unwrap_err();
        assert!(
            matches!(timeout_err, IsolatedParseError::Timeout),
            "{timeout_err:?}"
        );
    }
}
