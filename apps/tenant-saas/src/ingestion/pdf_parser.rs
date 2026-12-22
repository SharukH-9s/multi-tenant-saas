//! Async PDF parser abstraction (`BuiltinPdfParser` and `DoclingPdfParser`).

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use common_config::IngestionConfig;
use common_errors::AppError;
use reqwest::{multipart, StatusCode};

use super::docling_mapper::{map_docling_document, DoclingConvertResponse};
use super::parser::{
    parse, parse_pdf_isolated, preflight_pdf, resolve_pdf_worker_exe, CorruptReason,
    IsolatedParseError, ParseError, ParseLimits, ParsedDocument,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_DOCLING_RESPONSE_BYTES: usize = 64 * 1024 * 1024; // 64 MiB

#[derive(Debug, thiserror::Error)]
pub enum PdfParseBackendError {
    #[error("pdf parse timed out")]
    Timeout,
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("pdf parser unavailable: {0}")]
    Unavailable(String),
    #[error("isolated pdf parser failed: {0}")]
    Subprocess(String),
}

#[async_trait]
pub trait PdfParser: Send + Sync {
    fn parser_name(&self) -> &'static str;

    async fn parse_pdf(
        &self,
        bytes: &[u8],
        limits: &ParseLimits,
        timeout: Duration,
    ) -> Result<ParsedDocument, PdfParseBackendError>;
}

/// Default Rust `pdf-extract` parser running inside the isolated subprocess
/// (when `tenant-saas-worker` executable is available) or `spawn_blocking`.
pub struct BuiltinPdfParser;

#[async_trait]
impl PdfParser for BuiltinPdfParser {
    fn parser_name(&self) -> &'static str {
        "builtin"
    }

    async fn parse_pdf(
        &self,
        bytes: &[u8],
        limits: &ParseLimits,
        timeout: Duration,
    ) -> Result<ParsedDocument, PdfParseBackendError> {
        if let Some(worker_exe) = resolve_pdf_worker_exe() {
            let mut doc = parse_pdf_isolated(&worker_exe, bytes, limits, timeout)
                .await
                .map_err(|err| match err {
                    IsolatedParseError::Timeout => PdfParseBackendError::Timeout,
                    IsolatedParseError::Parse(pe) => PdfParseBackendError::Parse(pe),
                    IsolatedParseError::Subprocess(why) => PdfParseBackendError::Subprocess(why),
                })?;
            if doc.parser_name.is_empty() {
                doc.parser_name = "builtin".to_owned();
            }
            if doc.parser_version.is_empty() {
                doc.parser_version = "builtin".to_owned();
            }
            return Ok(doc);
        }

        let owned_bytes = bytes.to_vec();
        let owned_limits = limits.clone();
        let handle = tokio::task::spawn_blocking(move || {
            parse(&owned_bytes, "application/pdf", &owned_limits)
        });
        match tokio::time::timeout(timeout, handle).await {
            Err(_) => Err(PdfParseBackendError::Timeout),
            Ok(Err(join)) if join.is_panic() => {
                Err(PdfParseBackendError::Subprocess("parser panic".into()))
            }
            Ok(Err(_)) => Err(PdfParseBackendError::Subprocess(
                "parser task cancelled".into(),
            )),
            Ok(Ok(res)) => res.map_err(PdfParseBackendError::Parse),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DoclingConfig {
    pub base_url: String,
    pub timeout: Duration,
    pub do_ocr: bool,
    pub force_ocr: bool,
    pub table_mode: String,
    pub include_images: bool,
    pub do_picture_classification: bool,
    pub images_scale: f64,
}

impl DoclingConfig {
    pub fn from_ingestion_config(cfg: &IngestionConfig) -> Self {
        Self {
            base_url: cfg.docling_base_url.clone(),
            timeout: Duration::from_secs(cfg.docling_timeout_secs),
            do_ocr: cfg.docling_do_ocr,
            force_ocr: cfg.docling_force_ocr,
            table_mode: cfg.docling_table_mode.clone(),
            include_images: cfg.vision_provider != "disabled",
            do_picture_classification: cfg.docling_do_picture_classification,
            images_scale: cfg.docling_images_scale,
        }
    }
}

/// Hardened HTTP client for `docling-serve` (`POST /v1/convert/file`).
/// Runs Rust structural/stream pre-flight checks in-process before sending any
/// PDF bytes over HTTP.
pub struct DoclingPdfParser {
    client: reqwest::Client,
    convert_url: String,
    cfg: DoclingConfig,
}

impl DoclingPdfParser {
    pub fn new(cfg: DoclingConfig) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;
        let base = cfg.base_url.trim().trim_end_matches('/');
        let convert_url = format!("{base}/v1/convert/file");
        Ok(Self {
            client,
            convert_url,
            cfg,
        })
    }

    async fn read_capped(
        mut resp: reqwest::Response,
        cap: usize,
    ) -> Result<Vec<u8>, PdfParseBackendError> {
        if resp.content_length().is_some_and(|len| len > cap as u64) {
            return Err(PdfParseBackendError::Parse(ParseError::TooLarge));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| {
            PdfParseBackendError::Unavailable("failed to read docling response".into())
        })? {
            if body.len().saturating_add(chunk.len()) > cap {
                return Err(PdfParseBackendError::Parse(ParseError::TooLarge));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    fn build_multipart_form(
        &self,
        bytes: Vec<u8>,
    ) -> Result<multipart::Form, PdfParseBackendError> {
        let file_part = multipart::Part::bytes(bytes)
            .file_name("document.pdf")
            .mime_str("application/pdf")
            .map_err(|e| PdfParseBackendError::Unavailable(format!("invalid mime: {e}")))?;

        let bool_str = |b: bool| if b { "true" } else { "false" }.to_owned();
        let mut form = multipart::Form::new()
            .part("files", file_part)
            .text("to_formats", "json")
            .text("do_ocr", bool_str(self.cfg.do_ocr))
            .text("force_ocr", bool_str(self.cfg.force_ocr))
            .text("do_table_structure", "true")
            .text("table_mode", self.cfg.table_mode.clone())
            .text("include_images", bool_str(self.cfg.include_images))
            .text(
                "image_export_mode",
                if self.cfg.include_images {
                    "embedded"
                } else {
                    "placeholder"
                },
            );

        if self.cfg.include_images {
            form = form
                .text(
                    "do_picture_classification",
                    bool_str(self.cfg.do_picture_classification),
                )
                .text("images_scale", self.cfg.images_scale.to_string());
        }
        Ok(form)
    }
}

#[async_trait]
impl PdfParser for DoclingPdfParser {
    fn parser_name(&self) -> &'static str {
        "docling"
    }

    async fn parse_pdf(
        &self,
        bytes: &[u8],
        limits: &ParseLimits,
        timeout: Duration,
    ) -> Result<ParsedDocument, PdfParseBackendError> {
        // 1. Fast in-process pre-flight validation before any bytes leave the worker.
        let preflight_bytes = bytes.to_vec();
        let preflight_limits = limits.clone();
        let preflight_handle =
            tokio::task::spawn_blocking(move || preflight_pdf(&preflight_bytes, &preflight_limits));
        match preflight_handle.await {
            Ok(Ok(_page_count)) => {}
            Ok(Err(parse_err)) => return Err(PdfParseBackendError::Parse(parse_err)),
            Err(join) if join.is_panic() => {
                return Err(PdfParseBackendError::Parse(ParseError::Corrupt(
                    CorruptReason::PdfParseError,
                )));
            }
            Err(_) => {
                return Err(PdfParseBackendError::Unavailable(
                    "preflight task cancelled".into(),
                ));
            }
        }

        // 2. Post multipart form to docling-serve.
        let request_timeout = timeout.max(self.cfg.timeout);
        let form = self.build_multipart_form(bytes.to_vec())?;
        let resp = self
            .client
            .post(&self.convert_url)
            .timeout(request_timeout)
            .multipart(form)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    PdfParseBackendError::Unavailable("docling request timed out".into())
                } else if e.is_connect() {
                    PdfParseBackendError::Unavailable("docling connection failed".into())
                } else {
                    PdfParseBackendError::Unavailable("docling request failed".into())
                }
            })?;

        let status = resp.status();
        if !status.is_success() {
            return Err(match status {
                StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
                    PdfParseBackendError::Parse(ParseError::Corrupt(CorruptReason::PdfParseError))
                }
                StatusCode::PAYLOAD_TOO_LARGE => PdfParseBackendError::Parse(ParseError::TooLarge),
                StatusCode::TOO_MANY_REQUESTS => {
                    PdfParseBackendError::Unavailable("docling rate limited (429)".into())
                }
                s if s.is_server_error() => PdfParseBackendError::Unavailable(format!(
                    "docling returned HTTP {}",
                    s.as_u16()
                )),
                s => PdfParseBackendError::Unavailable(format!(
                    "docling returned unexpected HTTP {}",
                    s.as_u16()
                )),
            });
        }

        // 3. Read capped response body and decode DoclingDocument.
        let body = Self::read_capped(resp, MAX_DOCLING_RESPONSE_BYTES).await?;
        let parsed_resp: DoclingConvertResponse = serde_json::from_slice(&body).map_err(|_| {
            PdfParseBackendError::Unavailable("invalid docling JSON response".into())
        })?;

        if parsed_resp.status.eq_ignore_ascii_case("failure") {
            return Err(PdfParseBackendError::Parse(ParseError::Corrupt(
                CorruptReason::PdfParseError,
            )));
        }
        if !parsed_resp.errors.is_empty() {
            tracing::warn!(
                error_count = parsed_resp.errors.len(),
                status = %parsed_resp.status,
                "docling returned non-fatal conversion errors"
            );
        }

        let Some(doc) = parsed_resp.document.and_then(|d| d.json_content) else {
            return Err(PdfParseBackendError::Parse(ParseError::Corrupt(
                CorruptReason::PdfParseError,
            )));
        };

        let limits_clone = limits.clone();
        let include_images = self.cfg.include_images;
        let map_handle = tokio::task::spawn_blocking(move || {
            map_docling_document(&doc, &limits_clone, include_images)
        });
        match map_handle.await {
            Ok(Ok(doc)) => Ok(doc),
            Ok(Err(parse_err)) => Err(PdfParseBackendError::Parse(parse_err)),
            Err(_) => Err(PdfParseBackendError::Unavailable(
                "docling mapper task failed".into(),
            )),
        }
    }
}

/// Builds the PDF parser selected by `IngestionConfig` (`builtin` or `docling`).
pub fn build_pdf_parser(cfg: &IngestionConfig) -> Result<Arc<dyn PdfParser>, AppError> {
    match cfg.pdf_parser.as_str() {
        "builtin" => Ok(Arc::new(BuiltinPdfParser)),
        "docling" => {
            let parser = DoclingPdfParser::new(DoclingConfig::from_ingestion_config(cfg))
                .map_err(|e| AppError::Internal(format!("docling client init failed: {e}")))?;
            Ok(Arc::new(parser))
        }
        other => Err(AppError::Internal(format!("unknown pdf parser '{other}'"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };

    use axum::extract::Multipart;
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use axum::Router;

    const TWO_PAGES: &[u8] = include_bytes!("../../tests/fixtures/ingestion/two_pages.pdf");
    const CORRUPT: &[u8] = include_bytes!("../../tests/fixtures/ingestion/corrupt.pdf");

    fn limits() -> ParseLimits {
        ParseLimits {
            max_pdf_pages: 100,
            max_chars: 1_000_000,
        }
    }

    async fn serve_docling(
        handler: Arc<dyn Fn(HashMap<String, String>, usize) -> Response + Send + Sync>,
    ) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();
        let app = Router::new().route(
            "/v1/convert/file",
            post(move |mut mp: Multipart| {
                let h = handler.clone();
                let hits = hits_clone.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let mut fields = HashMap::new();
                    let mut file_len = 0usize;
                    while let Some(field) = mp.next_field().await.unwrap() {
                        let name = field.name().unwrap_or("").to_owned();
                        let data = field.bytes().await.unwrap();
                        if name == "files" {
                            file_len = data.len();
                        } else {
                            fields.insert(name, String::from_utf8_lossy(&data).into_owned());
                        }
                    }
                    h(fields, file_len)
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}"), hits)
    }

    fn docling_parser(base_url: String, include_images: bool) -> DoclingPdfParser {
        DoclingPdfParser::new(DoclingConfig {
            base_url,
            timeout: Duration::from_secs(5),
            do_ocr: true,
            force_ocr: false,
            table_mode: "accurate".into(),
            include_images,
            do_picture_classification: false,
            images_scale: 2.0,
        })
        .unwrap()
    }

    #[tokio::test]
    async fn preflight_rejects_corrupt_and_over_page_pdfs_before_http() {
        let (base_url, hits) = serve_docling(Arc::new(|_, _| StatusCode::OK.into_response())).await;
        let parser = docling_parser(base_url, false);

        let err = parser
            .parse_pdf(CORRUPT, &limits(), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(
            matches!(err, PdfParseBackendError::Parse(ParseError::Corrupt(_))),
            "{err:?}"
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "must not hit HTTP on corrupt PDF"
        );

        let err = parser
            .parse_pdf(
                TWO_PAGES,
                &ParseLimits {
                    max_pdf_pages: 1,
                    max_chars: 1_000_000,
                },
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, PdfParseBackendError::Parse(ParseError::TooManyPages)),
            "{err:?}"
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "must not hit HTTP on page limit"
        );
    }

    #[tokio::test]
    async fn sends_expected_multipart_fields_and_maps_docling_json() {
        let captured = Arc::new(Mutex::new(None));
        let cap_clone = captured.clone();
        let (base_url, hits) = serve_docling(Arc::new(move |fields, file_len| {
            *cap_clone.lock().unwrap() = Some((fields, file_len));
            axum::Json(serde_json::json!({
                "status": "success",
                "errors": [],
                "document": {
                    "schema_name": "DoclingDocument",
                    "version": "1.13.0",
                    "json_content": {
                        "schema_name": "DoclingDocument",
                        "version": "1.13.0",
                        "body": { "children": [{ "$ref": "#/texts/0" }] },
                        "texts": [
                            { "label": "paragraph", "text": "Hello from Docling.", "prov": [{ "page_no": 2 }] }
                        ]
                    }
                }
            }))
            .into_response()
        }))
        .await;

        let parser = docling_parser(base_url, false);
        let doc = parser
            .parse_pdf(TWO_PAGES, &limits(), Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(doc.parser_name, "docling");
        assert_eq!(doc.parser_version, "docling-1.13.0");
        assert_eq!(doc.sections.len(), 1);
        assert_eq!(doc.sections[0].page, Some(2));
        assert_eq!(doc.sections[0].text, "Hello from Docling.");

        let (fields, file_len) = captured.lock().unwrap().take().unwrap();
        assert_eq!(file_len, TWO_PAGES.len());
        assert_eq!(fields.get("to_formats").map(String::as_str), Some("json"));
        assert_eq!(fields.get("do_ocr").map(String::as_str), Some("true"));
        assert_eq!(fields.get("force_ocr").map(String::as_str), Some("false"));
        assert_eq!(
            fields.get("do_table_structure").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            fields.get("table_mode").map(String::as_str),
            Some("accurate")
        );
        assert_eq!(
            fields.get("include_images").map(String::as_str),
            Some("false")
        );
        assert_eq!(
            fields.get("image_export_mode").map(String::as_str),
            Some("placeholder")
        );
    }

    #[tokio::test]
    async fn maps_503_and_timeout_to_unavailable_and_422_to_corrupt() {
        let (url_503, _) = serve_docling(Arc::new(|_, _| {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }))
        .await;
        let err = docling_parser(url_503, false)
            .parse_pdf(TWO_PAGES, &limits(), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(
            matches!(err, PdfParseBackendError::Unavailable(_)),
            "{err:?}"
        );

        let (url_422, _) = serve_docling(Arc::new(|_, _| {
            StatusCode::UNPROCESSABLE_ENTITY.into_response()
        }))
        .await;
        let err = docling_parser(url_422, false)
            .parse_pdf(TWO_PAGES, &limits(), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(
            matches!(err, PdfParseBackendError::Parse(ParseError::Corrupt(_))),
            "{err:?}"
        );

        let app = Router::new().route(
            "/v1/convert/file",
            post(|| async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                StatusCode::OK
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let mut parser = docling_parser(format!("http://{addr}"), false);
        parser.cfg.timeout = Duration::from_millis(100);
        let err = parser
            .parse_pdf(TWO_PAGES, &limits(), Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(
            matches!(err, PdfParseBackendError::Unavailable(_)),
            "{err:?}"
        );
    }
}
