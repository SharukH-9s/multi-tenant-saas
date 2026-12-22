//! Token-aware chunker.
//!
//! Everything is string-level except the hard split, so a chunk can never cut a
//! UTF-8 character. Output is deterministic, which idempotent ingestion needs.

use std::sync::Arc;

use tiktoken_rs::CoreBPE;

use super::parser::{atx_heading, BoundingBox, ElementType, ParsedDocument, Section, SourceType};

/// Version of parser + normalizer + chunker, stored per chunk.
///
/// Bumped from `p4-v2` to `p4-v3` for layout-aware Docling parsing,
/// table-header-preserving chunk splits, figure isolation, and richer
/// provenance metadata (`element_type`, `source_type`, `figure_id`, `caption`, `bbox`).
pub const EMBEDDING_VERSION: &str = "p4-v3";

#[derive(Debug, Clone)]
pub struct ChunkerConfig {
    pub target_tokens: usize,
    pub overlap_tokens: usize,
    pub max_chunks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub index: u32,
    pub content: String,
    pub token_count: u32,
    pub page_start: Option<u32>,
    pub page_end: Option<u32>,
    pub heading: Option<String>,
    /// Hierarchical heading breadcrumb (empty for unheaded documents).
    pub heading_path: Vec<String>,
    /// 0-based position of this chunk within its logical section.
    pub section_chunk_index: u32,
    pub element_type: ElementType,
    pub source_type: SourceType,
    pub figure_id: Option<String>,
    pub caption: Option<String>,
    pub bbox: Option<BoundingBox>,
}

#[derive(Debug, thiserror::Error)]
pub enum ChunkError {
    #[error("too many chunks")]
    TooMany,
    #[error("no content")]
    Empty,
}

pub struct Chunker {
    bpe: Arc<CoreBPE>,
    cfg: ChunkerConfig,
}

/// A unit that is never split further: a paragraph, a sentence, or a hard-split window.
struct Piece {
    text: String,
    /// Exact separator placed before this piece when it is not first in a chunk.
    sep: &'static str,
    tokens: usize,
    page: Option<u32>,
    element_type: ElementType,
    source_type: SourceType,
    figure_id: Option<String>,
    caption: Option<String>,
    bbox: Option<BoundingBox>,
    allow_overlap: bool,
}

const PARA_SEP: &str = "\n\n";

impl Chunker {
    pub fn new(bpe: Arc<CoreBPE>, cfg: ChunkerConfig) -> Self {
        let cfg = ChunkerConfig {
            target_tokens: cfg.target_tokens.max(1),
            ..cfg
        };
        Self { bpe, cfg }
    }

    fn count(&self, s: &str) -> usize {
        self.bpe.encode_ordinary(s).len()
    }

    pub fn chunk(&self, doc: &ParsedDocument) -> Result<Vec<Chunk>, ChunkError> {
        let mut chunks: Vec<Chunk> = Vec::new();

        // Group consecutive sections sharing the exact same logical heading identity
        // (e.g. a single section continuing across PDF pages, or unheaded prose pages).
        // Distinct sections are NEVER merged into the same chunk and overlap NEVER
        // crosses a section boundary.
        let mut start = 0usize;
        while start < doc.sections.len() {
            let head = &doc.sections[start];
            let mut end = start + 1;
            if head.element_type != ElementType::Figure {
                while end < doc.sections.len()
                    && doc.sections[end].element_type != ElementType::Figure
                    && doc.sections[end].heading == head.heading
                    && doc.sections[end].heading_path == head.heading_path
                {
                    end += 1;
                }
            }
            self.chunk_section_run(
                &doc.sections[start..end],
                head.heading.as_deref(),
                &head.heading_path,
                &mut chunks,
            )?;
            start = end;
        }

        if chunks.is_empty() {
            return Err(ChunkError::Empty);
        }
        Ok(chunks)
    }

    fn chunk_section_run(
        &self,
        sections: &[super::parser::Section],
        heading: Option<&str>,
        heading_path: &[String],
        chunks: &mut Vec<Chunk>,
    ) -> Result<(), ChunkError> {
        let continuation_prefix = self.continuation_prefix(heading, heading_path);
        let continuation_prefix_tokens = continuation_prefix
            .as_deref()
            .map(|p| self.count(p))
            .unwrap_or(0);
        let pieces = self.pieces_for_sections(sections, continuation_prefix_tokens);
        if pieces.is_empty() {
            return Ok(());
        }
        let mut section_chunk_index = 0u32;

        // Indices into `pieces` currently in the open chunk, and how many of them are new
        // (not carried over as overlap).
        let mut cur: Vec<usize> = Vec::new();
        let mut cur_text = String::new();
        let mut fresh = 0usize;

        for idx in 0..pieces.len() {
            let piece = &pieces[idx];
            let active_prefix = if section_chunk_index > 0 {
                continuation_prefix.as_deref().unwrap_or("")
            } else {
                ""
            };

            if cur.is_empty() {
                cur.push(idx);
                cur_text = piece.text.clone();
                fresh = 1;
                continue;
            }

            let candidate = format!("{cur_text}{}{}", piece.sep, piece.text);
            let fits = if active_prefix.is_empty() {
                self.count(&candidate) <= self.cfg.target_tokens
            } else {
                self.count(&format!("{active_prefix}{candidate}")) <= self.cfg.target_tokens
            };
            if fits {
                cur.push(idx);
                cur_text = candidate;
                fresh += 1;
                continue;
            }

            if fresh > 0 {
                self.emit(
                    &pieces,
                    &cur,
                    &cur_text,
                    heading,
                    heading_path,
                    active_prefix,
                    section_chunk_index,
                    chunks,
                )?;
                section_chunk_index += 1;

                let next_prefix = continuation_prefix.as_deref().unwrap_or("");
                let carried = self.overlap(&pieces, &cur);
                cur_text = join(&pieces, &carried);
                cur = carried;
                let candidate = if cur.is_empty() {
                    piece.text.clone()
                } else {
                    format!("{cur_text}{}{}", piece.sep, piece.text)
                };
                let candidate_fits = if next_prefix.is_empty() {
                    self.count(&candidate) <= self.cfg.target_tokens
                } else {
                    self.count(&format!("{next_prefix}{candidate}")) <= self.cfg.target_tokens
                };
                if cur.is_empty() || candidate_fits {
                    cur.push(idx);
                    cur_text = candidate;
                } else {
                    cur = vec![idx];
                    cur_text = piece.text.clone();
                }
            } else {
                // Only overlap so far and the next piece does not fit with it: drop the overlap.
                cur = vec![idx];
                cur_text = piece.text.clone();
            }
            fresh = 1;
        }
        if fresh > 0 {
            let active_prefix = if section_chunk_index > 0 {
                continuation_prefix.as_deref().unwrap_or("")
            } else {
                ""
            };
            self.emit(
                &pieces,
                &cur,
                &cur_text,
                heading,
                heading_path,
                active_prefix,
                section_chunk_index,
                chunks,
            )?;
        }
        Ok(())
    }

    fn continuation_prefix(
        &self,
        heading: Option<&str>,
        heading_path: &[String],
    ) -> Option<String> {
        let breadcrumb = if !heading_path.is_empty() {
            heading_path.join(" > ")
        } else {
            heading?.to_owned()
        };
        if breadcrumb.trim().is_empty() {
            return None;
        }
        let prefix = format!("[Section: {breadcrumb}]\n\n");
        (self.count(&prefix) * 2 <= self.cfg.target_tokens).then_some(prefix)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &self,
        pieces: &[Piece],
        cur: &[usize],
        text: &str,
        heading: Option<&str>,
        heading_path: &[String],
        prefix: &str,
        section_chunk_index: u32,
        out: &mut Vec<Chunk>,
    ) -> Result<(), ChunkError> {
        if text.trim().is_empty() {
            return Ok(());
        }
        if out.len() >= self.cfg.max_chunks {
            return Err(ChunkError::TooMany);
        }

        let content = if !prefix.is_empty() {
            let with_prefix = format!("{prefix}{text}");
            if self.count(&with_prefix) <= self.cfg.target_tokens {
                with_prefix
            } else {
                text.to_string()
            }
        } else {
            text.to_string()
        };

        let pages = cur.iter().filter_map(|&i| pieces[i].page);
        let resolved_path = if !heading_path.is_empty() {
            heading_path.to_vec()
        } else {
            heading.map(|h| vec![h.to_owned()]).unwrap_or_default()
        };

        let mut has_text = false;
        let mut has_table = false;
        let mut has_figure = false;
        let mut source_type = SourceType::Extracted;
        let mut figure_id: Option<String> = None;
        let mut caption: Option<String> = None;
        let mut bbox: Option<BoundingBox> = None;

        for &i in cur {
            let p = &pieces[i];
            match p.element_type {
                ElementType::Text => has_text = true,
                ElementType::Table => has_table = true,
                ElementType::Figure => has_figure = true,
                ElementType::Mixed => {
                    has_text = true;
                    has_table = true;
                }
            }
            if p.source_type == SourceType::VisionGenerated {
                source_type = SourceType::VisionGenerated;
            }
            if figure_id.is_none() {
                figure_id = p.figure_id.clone();
            }
            if caption.is_none() {
                caption = p.caption.clone();
            }
            if bbox.is_none() {
                bbox = p.bbox.clone();
            }
        }

        let element_type = if has_figure && !has_text && !has_table {
            ElementType::Figure
        } else if has_table && !has_text && !has_figure {
            ElementType::Table
        } else if has_text && !has_table && !has_figure {
            ElementType::Text
        } else {
            ElementType::Mixed
        };
        if element_type == ElementType::Mixed {
            bbox = None;
        }

        out.push(Chunk {
            index: out.len() as u32,
            token_count: self.count(&content) as u32,
            content,
            page_start: pages.clone().min(),
            page_end: pages.max(),
            heading: heading.map(str::to_owned),
            heading_path: resolved_path,
            section_chunk_index,
            element_type,
            source_type,
            figure_id,
            caption,
            bbox,
        });
        Ok(())
    }

    /// Trailing pieces of the closed chunk whose joined text is at most `overlap` tokens.
    fn overlap(&self, pieces: &[Piece], closed: &[usize]) -> Vec<usize> {
        let mut taken: Vec<usize> = Vec::new();
        if self.cfg.overlap_tokens == 0 {
            return taken;
        }
        for &i in closed.iter().rev() {
            if !pieces[i].allow_overlap || pieces[i].tokens > self.cfg.overlap_tokens {
                break;
            }
            let mut trial = vec![i];
            trial.extend(taken.iter().copied());
            if self.count(&join(pieces, &trial)) > self.cfg.overlap_tokens {
                break;
            }
            taken = trial;
        }
        taken
    }

    fn pieces_for_sections(
        &self,
        sections: &[super::parser::Section],
        continuation_prefix_tokens: usize,
    ) -> Vec<Piece> {
        let target = self.cfg.target_tokens;
        let mut out = Vec::new();
        for section in sections {
            for para in section_paragraphs(&section.text) {
                let mk =
                    |text: String, sep: &'static str, tokens: usize, allow_overlap: bool| Piece {
                        text,
                        sep,
                        tokens,
                        page: section.page,
                        element_type: section.element_type,
                        source_type: section.source_type,
                        figure_id: section.figure_id.clone(),
                        caption: section.caption.clone(),
                        bbox: section.bbox.clone(),
                        allow_overlap,
                    };
                let tokens = self.count(&para);
                if tokens <= target {
                    let allow_overlap = section.element_type == ElementType::Text;
                    out.push(mk(para, PARA_SEP, tokens, allow_overlap));
                    continue;
                }

                if let Some(table_parts) =
                    self.split_markdown_table_para(&para, target, continuation_prefix_tokens)
                {
                    for part in table_parts {
                        let part_tokens = self.count(&part);
                        if part_tokens <= target {
                            out.push(mk(part, PARA_SEP, part_tokens, false));
                        } else {
                            self.push_oversized_text_pieces(
                                &part, section, target, false, &mut out,
                            );
                        }
                    }
                    continue;
                }

                let allow_overlap = section.element_type == ElementType::Text;
                self.push_oversized_text_pieces(&para, section, target, allow_overlap, &mut out);
            }
        }
        out
    }

    fn push_oversized_text_pieces(
        &self,
        para: &str,
        section: &Section,
        target: usize,
        allow_overlap: bool,
        out: &mut Vec<Piece>,
    ) {
        let mk = |text: String, sep: &'static str, tokens: usize| Piece {
            text,
            sep,
            tokens,
            page: section.page,
            element_type: section.element_type,
            source_type: section.source_type,
            figure_id: section.figure_id.clone(),
            caption: section.caption.clone(),
            bbox: section.bbox.clone(),
            allow_overlap,
        };
        let mut first = true;
        for (sentence, sep) in split_sentences(para) {
            let sep = if first { PARA_SEP } else { sep };
            first = false;
            let tokens = self.count(&sentence);
            if tokens <= target {
                out.push(mk(sentence, sep, tokens));
                continue;
            }
            let mut first_window = true;
            for window in self.hard_split(&sentence) {
                let tokens = self.count(&window);
                let sep = if first_window { sep } else { "" };
                first_window = false;
                out.push(mk(window, sep, tokens));
            }
        }
    }

    /// Splits an oversized Markdown pipe-table paragraph on row boundaries while
    /// prepending the 2-line header (`header\nseparator`) to every continuation
    /// sub-table. Returns `None` when `para` does not contain a pipe table.
    fn split_markdown_table_para(
        &self,
        para: &str,
        target: usize,
        continuation_prefix_tokens: usize,
    ) -> Option<Vec<String>> {
        let lines: Vec<&str> = para.split('\n').collect();
        let header_idx = (0..lines.len().saturating_sub(1))
            .find(|&i| is_pipe_row(lines[i]) && is_pipe_separator_row(lines[i + 1]))?;

        let table_end = lines[header_idx + 2..]
            .iter()
            .position(|l| !l.trim().is_empty() && !is_pipe_row(l))
            .map(|rel| header_idx + 2 + rel)
            .unwrap_or(lines.len());

        let prefix = lines[..header_idx].join("\n").trim().to_owned();
        let header_block = format!("{}\n{}", lines[header_idx], lines[header_idx + 1]);
        let data_rows: Vec<&str> = lines[header_idx + 2..table_end]
            .iter()
            .copied()
            .filter(|l| is_pipe_row(l))
            .collect();
        let suffix = lines[table_end..].join("\n").trim().to_owned();

        if data_rows.is_empty() {
            return None;
        }

        let mut parts: Vec<String> = Vec::new();
        let mut current = if prefix.is_empty() {
            header_block.clone()
        } else {
            let with_prefix = format!("{prefix}\n\n{header_block}");
            if self.count(&with_prefix) < target {
                with_prefix
            } else {
                parts.push(prefix);
                header_block.clone()
            }
        };

        let mut has_rows = false;
        for row in data_rows {
            let budget = if parts.is_empty() {
                target
            } else {
                target.saturating_sub(continuation_prefix_tokens).max(1)
            };
            let candidate = format!("{current}\n{row}");
            if self.count(&candidate) <= budget {
                current = candidate;
                has_rows = true;
            } else if has_rows {
                parts.push(current);
                current = format!("{header_block}\n{row}");
                has_rows = true;
            } else {
                // Even a single row + header exceeds budget; include the row and let
                // caller fall back to sentence/hard split if needed.
                current = candidate;
                has_rows = true;
            }
        }
        if has_rows {
            parts.push(current);
        }
        if !suffix.is_empty() {
            parts.push(suffix);
        }
        Some(parts)
    }

    /// Splits by token windows of at most `target` tokens, never cutting a character.
    fn hard_split(&self, text: &str) -> Vec<String> {
        let target = self.cfg.target_tokens;
        let tokens = self.bpe.encode_ordinary(text);
        let mut out = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let remaining = tokens.len() - i;
            let max_w = target.min(remaining);
            let decode = |w: usize| self.bpe.decode(tokens[i..i + w].to_vec()).ok();

            // Shrink until the window ends on a character boundary and re-encodes within target.
            let mut chosen = (1..=max_w).rev().find_map(|w| {
                decode(w)
                    .filter(|s| self.count(s) <= target)
                    .map(|s| (w, s))
            });
            // A lone token may be a partial character; grow until the bytes are valid.
            if chosen.is_none() {
                chosen = (max_w + 1..=remaining).find_map(|w| decode(w).map(|s| (w, s)));
            }
            match chosen {
                Some((w, s)) => {
                    out.push(s);
                    i += w;
                }
                None => {
                    // Unreachable for valid input: the full remainder always decodes.
                    let rest = self.bpe.decode(tokens[i..].to_vec()).unwrap_or_default();
                    out.push(rest);
                    break;
                }
            }
        }
        out
    }
}

fn is_pipe_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.matches('|').count() >= 2
}

fn is_pipe_separator_row(line: &str) -> bool {
    if !is_pipe_row(line) {
        return false;
    }
    let trimmed = line.trim();
    let inner = trimmed.trim_start_matches('|').trim_end_matches('|');
    let cells: Vec<&str> = inner.split('|').collect();
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let c = cell.trim();
            c.len() >= 3 && c.contains('-') && c.chars().all(|ch| ch == '-' || ch == ':')
        })
}

fn join(pieces: &[Piece], idxs: &[usize]) -> String {
    let mut s = String::new();
    for (k, &i) in idxs.iter().enumerate() {
        if k > 0 {
            s.push_str(pieces[i].sep);
        }
        s.push_str(&pieces[i].text);
    }
    s
}

/// Paragraphs of a section. A heading paragraph merges with the paragraph after it so a
/// heading never ends a chunk on its own.
fn section_paragraphs(text: &str) -> Vec<String> {
    let paras: Vec<&str> = text
        .split("\n\n")
        .map(|p| p.trim_matches('\n'))
        .filter(|p| !p.trim().is_empty())
        .collect();

    let is_heading = |p: &str| !p.contains('\n') && atx_heading(p).is_some();
    let mut out = Vec::new();
    let mut pending = String::new();
    for p in paras {
        if !pending.is_empty() {
            pending.push_str(PARA_SEP);
        }
        pending.push_str(p);
        if !is_heading(p) {
            out.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        out.push(pending);
    }
    out
}

/// Breaks after `. `, `? `, `! ` or a single `\n`. Returns each sentence with the
/// whitespace that preceded it (the first one gets a placeholder the caller replaces).
fn split_sentences(para: &str) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let mut start = 0;
    let mut sep: &'static str = PARA_SEP;
    let bytes = para.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (end, next_start, next_sep) = match b {
            b'.' | b'?' | b'!' if bytes.get(i + 1) == Some(&b' ') => {
                let mut j = i + 1;
                while bytes.get(j) == Some(&b' ') {
                    j += 1;
                }
                (i + 1, j, " ")
            }
            b'\n' => (i, i + 1, "\n"),
            _ => {
                i += 1;
                continue;
            }
        };
        let s = &para[start..end];
        if !s.trim().is_empty() {
            out.push((s.to_string(), sep));
            sep = next_sep;
        } else if out.is_empty() {
            // Leading blank: keep the placeholder separator.
        } else {
            sep = next_sep;
        }
        start = next_start;
        i = next_start;
    }
    let s = &para[start..];
    if !s.trim().is_empty() {
        out.push((s.to_string(), sep));
    }
    out
}

/// Encoding bound to the embedding model. `text-embedding-3-*` and `ada-002` use
/// `cl100k_base`. An unknown model falls back to `cl100k_base`, so token counts are approximate.
pub fn tokenizer_for_model(model: &str) -> anyhow::Result<CoreBPE> {
    if model.starts_with("text-embedding-3") || model == "text-embedding-ada-002" {
        return tiktoken_rs::cl100k_base();
    }
    match tiktoken_rs::get_bpe_from_model(model) {
        Ok(bpe) => Ok(bpe),
        Err(_) => {
            tracing::warn!(
                model,
                "unknown embedding model; using cl100k_base, token counts are approximate"
            );
            tiktoken_rs::cl100k_base()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingestion::parser::{parse, ParseLimits, Section};

    const TWO_PAGES: &[u8] = include_bytes!("../../tests/fixtures/ingestion/two_pages.pdf");

    fn bpe() -> Arc<CoreBPE> {
        Arc::new(tokenizer_for_model("text-embedding-3-small").unwrap())
    }

    fn chunker(target: usize, overlap: usize, max_chunks: usize) -> Chunker {
        Chunker::new(
            bpe(),
            ChunkerConfig {
                target_tokens: target,
                overlap_tokens: overlap,
                max_chunks,
            },
        )
    }

    fn doc(sections: Vec<Section>) -> ParsedDocument {
        let char_count = sections.iter().map(|s| s.text.chars().count()).sum();
        ParsedDocument {
            sections,
            char_count,
            ..ParsedDocument::default()
        }
    }

    fn text_doc(text: &str) -> ParsedDocument {
        doc(vec![Section {
            text: text.to_string(),
            ..Section::default()
        }])
    }

    fn no_ws(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// 10k words in paragraphs of sentences, every word unique so overlaps are unambiguous.
    fn big_text() -> String {
        let mut paras = Vec::new();
        let mut n = 0;
        for _ in 0..500 {
            let mut sentences = Vec::new();
            for _ in 0..1 {
                let words: Vec<String> = (0..20)
                    .map(|_| {
                        n += 1;
                        format!("w{n}")
                    })
                    .collect();
                sentences.push(format!("{}.", words.join(" ")));
            }
            paras.push(sentences.join(" "));
        }
        paras.join("\n\n")
    }

    #[test]
    fn token_counts_are_within_target_and_exact() {
        let c = chunker(500, 75, 10_000);
        let chunks = c.chunk(&text_doc(&big_text())).unwrap();
        assert!(chunks.len() > 10);
        for ch in &chunks {
            assert!(ch.token_count as usize <= 500, "chunk {}", ch.index);
            assert_eq!(ch.token_count as usize, c.count(&ch.content));
        }
        for (i, ch) in chunks.iter().enumerate() {
            assert_eq!(ch.index as usize, i);
        }
    }

    #[test]
    fn neighbours_share_overlap_within_limit() {
        let c = chunker(500, 75, 10_000);
        let chunks = c.chunk(&text_doc(&big_text())).unwrap();
        let mut with_overlap = 0;
        for pair in chunks.windows(2) {
            let (a, b) = (&pair[0].content, &pair[1].content);
            let shared = b
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(b.len()))
                .rev()
                .find(|&k| k > 0 && a.ends_with(&b[..k]))
                .map(|k| &b[..k])
                .unwrap_or("");
            assert!(c.count(shared) <= 75);
            if !shared.is_empty() {
                with_overlap += 1;
            }
        }
        assert!(with_overlap > chunks.len() / 2, "{with_overlap}");
    }

    #[test]
    fn output_is_deterministic() {
        let c = chunker(500, 75, 10_000);
        let d = text_doc(&big_text());
        assert_eq!(c.chunk(&d).unwrap(), c.chunk(&d).unwrap());
    }

    #[test]
    fn unicode_is_never_cut_or_lost() {
        let c = chunker(7, 0, 100_000);
        let units = ["漢字仮名交じり文", "😀🎉👨‍👩‍👧", "e\u{301}a\u{308}n\u{303}"];
        for unit in units {
            for reps in [1, 2, 3, 5, 8, 13, 21, 40] {
                let text = unit.repeat(reps);
                let chunks = c.chunk(&text_doc(&text)).unwrap();
                let joined: String = chunks.iter().map(|ch| ch.content.as_str()).collect();
                assert!(!joined.contains('\u{FFFD}'));
                assert_eq!(joined, text, "unit {unit:?} reps {reps}");
                for ch in &chunks {
                    assert!(ch.token_count <= 7);
                }
            }
        }
    }

    #[test]
    fn long_unpunctuated_sentence_is_hard_split() {
        let c = chunker(500, 0, 10_000);
        let text: String = (0..3000).map(|i| format!("x{i} ")).collect();
        assert!(c.count(&text) > 3000);
        let chunks = c.chunk(&text_doc(&text)).unwrap();
        assert!(chunks.len() >= 6);
        for ch in &chunks {
            assert!(ch.token_count <= 500);
        }
        let joined: String = chunks.iter().map(|ch| ch.content.as_str()).collect();
        assert_eq!(no_ws(&joined), no_ws(&text));
    }

    #[test]
    fn heading_stays_with_its_paragraph_at_a_boundary() {
        let c = chunker(30, 0, 1000);
        let filler = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho";
        let body = "Body paragraph text here.";
        for pad in 0..12 {
            let first = format!("{filler}{}", " word".repeat(pad));
            let d = doc(vec![
                Section {
                    text: first,
                    ..Section::default()
                },
                Section {
                    text: format!("# Head\n\n{body}"),
                    page: None,
                    heading: Some("Head".into()),
                    heading_path: vec!["Head".into()],
                    heading_level: Some(1),
                    ..Section::default()
                },
            ]);
            let chunks = c.chunk(&d).unwrap();
            assert!(
                chunks
                    .iter()
                    .all(|ch| !ch.content.trim_end().ends_with("# Head")),
                "pad {pad}: {chunks:?}"
            );
            assert!(
                chunks
                    .iter()
                    .any(|ch| ch.content.contains(&format!("# Head\n\n{body}"))),
                "pad {pad}: {chunks:?}"
            );
        }
    }

    #[test]
    fn pdf_pages_are_tracked() {
        let limits = ParseLimits {
            max_pdf_pages: 10,
            max_chars: 100_000,
        };
        let parsed = parse(TWO_PAGES, "application/pdf", &limits).unwrap();

        let one = chunker(500, 0, 10).chunk(&parsed).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!((one[0].page_start, one[0].page_end), (Some(1), Some(2)));

        let two = chunker(4, 0, 10).chunk(&parsed).unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!((two[0].page_start, two[0].page_end), (Some(1), Some(1)));
        assert_eq!((two[1].page_start, two[1].page_end), (Some(2), Some(2)));
    }

    #[test]
    fn distinct_sections_never_merge_and_overlap_never_crosses_sections() {
        let md = b"# IT COMPANY RULE BOOK\n\n\
## 3. Working Hours, Attendance and Leave\n\n\
Notify your manager if you will arrive late.\n\n\
## 5. Dress and Client Interaction\n\n\
Maintain clean, appropriate attire suitable for your role.\n\n\
## 7. Passwords and Account Security\n\n\
Never share passwords or authentication codes.\n\n\
## 9. Software Development and Code Management\n\n\
Never publish proprietary source code in public repositories.\n";
        let limits = ParseLimits {
            max_pdf_pages: 10,
            max_chars: 100_000,
        };
        let parsed = parse(md, "text/markdown", &limits).unwrap();
        let chunks = chunker(500, 75, 100).chunk(&parsed).unwrap();

        assert_eq!(chunks.len(), 4);
        assert_eq!(
            chunks[0].heading.as_deref(),
            Some("3. Working Hours, Attendance and Leave")
        );
        assert_eq!(
            chunks[1].heading.as_deref(),
            Some("5. Dress and Client Interaction")
        );
        assert_eq!(
            chunks[2].heading.as_deref(),
            Some("7. Passwords and Account Security")
        );
        assert_eq!(
            chunks[3].heading.as_deref(),
            Some("9. Software Development and Code Management")
        );

        // Verify zero cross-section content bleed even with overlap_tokens = 75.
        assert!(!chunks[1].content.contains("arrive late"));
        assert!(!chunks[3].content.contains("Never share passwords"));
        assert_eq!(
            chunks[3].heading_path,
            vec![
                "IT COMPANY RULE BOOK",
                "9. Software Development and Code Management"
            ]
        );
        assert!(chunks.iter().all(|c| c.section_chunk_index == 0));
    }

    #[test]
    fn oversized_section_splits_with_continuation_heading_prefix_within_target() {
        let mut body = String::from("## 9. Software Development and Code Management\n\n");
        for i in 0..18 {
            body.push_str(&format!(
                "Paragraph {i} requires code review, testing, secret management, and approved repositories.\n\n"
            ));
        }
        let d = doc(vec![Section {
            text: body,
            page: None,
            heading: Some("9. Software Development and Code Management".into()),
            heading_path: vec![
                "IT COMPANY RULE BOOK".into(),
                "9. Software Development and Code Management".into(),
            ],
            heading_level: Some(2),
            ..Section::default()
        }]);

        let c = chunker(90, 20, 100);
        let chunks = c.chunk(&d).unwrap();
        assert!(
            chunks.len() >= 3,
            "expected split chunks, got {}",
            chunks.len()
        );
        assert_eq!(chunks[0].section_chunk_index, 0);
        assert!(!chunks[0].content.starts_with("[Section:"));
        for (i, ch) in chunks.iter().enumerate().skip(1) {
            assert_eq!(ch.section_chunk_index, i as u32);
            assert!(
                ch.content.starts_with(
                    "[Section: IT COMPANY RULE BOOK > 9. Software Development and Code Management]\n\n"
                ),
                "continuation chunk {i} missing prefix: {}",
                ch.content
            );
            assert!(ch.token_count as usize <= 90, "chunk {i} exceeded target");
            assert_eq!(ch.token_count as usize, c.count(&ch.content));
            assert_eq!(
                ch.heading.as_deref(),
                Some("9. Software Development and Code Management")
            );
        }
    }

    #[test]
    fn too_many_chunks() {
        let err = chunker(500, 75, 3)
            .chunk(&text_doc(&big_text()))
            .unwrap_err();
        assert!(matches!(err, ChunkError::TooMany));
    }

    #[test]
    fn whitespace_only_is_empty() {
        let err = chunker(500, 75, 10)
            .chunk(&text_doc("  \n\n \t \n\n"))
            .unwrap_err();
        assert!(matches!(err, ChunkError::Empty));
        let err = chunker(500, 75, 10).chunk(&doc(vec![])).unwrap_err();
        assert!(matches!(err, ChunkError::Empty));
    }

    #[test]
    fn overlap_larger_than_last_piece_budget_is_dropped() {
        // Each paragraph is ~10 tokens; overlap 5 can't carry one, so chunks must not overlap.
        let c = chunker(25, 5, 1000);
        let text = (0..10)
            .map(|i| format!("one two three four five six seven eight nine ten{i}"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let chunks = c.chunk(&text_doc(&text)).unwrap();
        let joined: String = chunks.iter().map(|ch| no_ws(&ch.content)).collect();
        assert_eq!(joined, no_ws(&text));
    }

    #[test]
    fn tokenizer_for_embedding_model_is_cl100k() {
        let bpe = tokenizer_for_model("text-embedding-3-small").unwrap();
        let reference = tiktoken_rs::cl100k_base().unwrap();
        assert_eq!(bpe.encode_ordinary("hello world").len(), 2);
        assert_eq!(
            bpe.encode_ordinary("hello world"),
            reference.encode_ordinary("hello world")
        );
        assert!(tokenizer_for_model("some-unknown-model").is_ok());
    }

    #[test]
    fn embedding_version_is_p4_v3() {
        assert_eq!(EMBEDDING_VERSION, "p4-v3");
    }

    #[test]
    fn atomic_markdown_table_stays_intact_with_table_element_type() {
        let table = "| Metric | Q1 | Q2 |\n| --- | --- | --- |\n| Revenue | $10M | $12M |\n| Margin | 72% | 75% |";
        let d = doc(vec![Section {
            text: table.into(),
            page: Some(3),
            heading: Some("Financials".into()),
            heading_path: vec!["Report".into(), "Financials".into()],
            heading_level: Some(2),
            element_type: ElementType::Table,
            caption: Some("Table 1: Key Metrics".into()),
            ..Section::default()
        }]);
        let chunks = chunker(500, 75, 100).chunk(&d).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].element_type, ElementType::Table);
        assert_eq!(chunks[0].page_start, Some(3));
        assert_eq!(chunks[0].caption.as_deref(), Some("Table 1: Key Metrics"));
        assert_eq!(chunks[0].content, table);
    }

    #[test]
    fn oversized_markdown_table_splits_on_rows_and_repeats_two_line_header() {
        let mut table =
            String::from("| Service | Latency ms | Availability |\n| --- | --- | --- |\n");
        for i in 1..=20 {
            table.push_str(&format!(
                "| microservice-node-{i:02} | {ms} | 99.9{i}% |\n",
                ms = 10 + i
            ));
        }
        let d = doc(vec![Section {
            text: table,
            page: Some(5),
            heading: Some("SLO Benchmarks".into()),
            heading_path: vec!["Platform".into(), "SLO Benchmarks".into()],
            heading_level: Some(2),
            element_type: ElementType::Table,
            ..Section::default()
        }]);

        let c = chunker(95, 25, 100);
        let chunks = c.chunk(&d).unwrap();
        assert!(
            chunks.len() >= 3,
            "expected split table chunks, got {}",
            chunks.len()
        );
        for (i, ch) in chunks.iter().enumerate() {
            assert!(
                ch.token_count <= 95,
                "chunk {i} exceeded target: {}",
                ch.token_count
            );
            assert_eq!(ch.element_type, ElementType::Table);
            assert!(
                ch.content
                    .contains("| Service | Latency ms | Availability |\n| --- | --- | --- |"),
                "chunk {i} missing repeated 2-line header: {}",
                ch.content
            );
            // Every data line must be intact (never split mid-row).
            for line in ch.content.lines() {
                if line.starts_with('|') {
                    assert!(line.ends_with('|'), "split mid-row in chunk {i}: {line}");
                }
            }
        }
    }

    #[test]
    fn figure_sections_never_merge_with_prose_and_preserve_heading_and_provenance() {
        let d = doc(vec![
            Section {
                text: "All traffic routes through the regional API gateway.".into(),
                page: Some(10),
                heading: Some("2. Network Security".into()),
                heading_path: vec!["Architecture Guide".into(), "2. Network Security".into()],
                heading_level: Some(2),
                element_type: ElementType::Text,
                ..Section::default()
            },
            Section {
                text: "[Figure fig-001 (Architecture Diagram, p. 11)]\nGateway -> WAF -> Ingress"
                    .into(),
                page: Some(11),
                heading: Some("2. Network Security".into()),
                heading_path: vec!["Architecture Guide".into(), "2. Network Security".into()],
                heading_level: Some(2),
                element_type: ElementType::Figure,
                source_type: SourceType::VisionGenerated,
                figure_id: Some("fig-001".into()),
                caption: Some("Figure 1: Gateway topology".into()),
                bbox: Some(crate::ingestion::parser::BoundingBox {
                    l: 50.0,
                    t: 500.0,
                    r: 550.0,
                    b: 200.0,
                    coord_origin: "BOTTOMLEFT".into(),
                }),
            },
            Section {
                text: "Mutual TLS terminates at the ingress mesh.".into(),
                page: Some(11),
                heading: Some("2. Network Security".into()),
                heading_path: vec!["Architecture Guide".into(), "2. Network Security".into()],
                heading_level: Some(2),
                element_type: ElementType::Text,
                ..Section::default()
            },
        ]);

        let chunks = chunker(500, 75, 100).chunk(&d).unwrap();
        assert_eq!(
            chunks.len(),
            3,
            "figure must stay isolated between prose chunks"
        );
        assert_eq!(chunks[0].element_type, ElementType::Text);
        assert_eq!(chunks[1].element_type, ElementType::Figure);
        assert_eq!(chunks[1].source_type, SourceType::VisionGenerated);
        assert_eq!(chunks[1].figure_id.as_deref(), Some("fig-001"));
        assert_eq!(
            chunks[1].caption.as_deref(),
            Some("Figure 1: Gateway topology")
        );
        assert_eq!(
            chunks[1].heading_path,
            vec!["Architecture Guide", "2. Network Security"]
        );
        assert!(chunks[1].bbox.is_some());
        assert_eq!(chunks[2].element_type, ElementType::Text);
        assert!(!chunks[0].content.contains("fig-001"));
        assert!(!chunks[2].content.contains("fig-001"));
    }

    #[test]
    fn mixed_text_and_table_in_same_chunk_marks_mixed() {
        let d = doc(vec![
            Section {
                text: "Summary of quarterly metrics:".into(),
                page: Some(1),
                heading: Some("Summary".into()),
                heading_path: vec!["Summary".into()],
                heading_level: Some(2),
                element_type: ElementType::Text,
                ..Section::default()
            },
            Section {
                text: "| Metric | Value |\n| --- | --- |\n| ARR | $5M |".into(),
                page: Some(1),
                heading: Some("Summary".into()),
                heading_path: vec!["Summary".into()],
                heading_level: Some(2),
                element_type: ElementType::Table,
                ..Section::default()
            },
        ]);
        let chunks = chunker(500, 0, 10).chunk(&d).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].element_type, ElementType::Mixed);
    }
}
