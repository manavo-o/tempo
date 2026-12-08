use std::borrow::Cow;
use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path};
use std::rc::Rc;
use std::sync::Arc;

use crate::theme::Palette;
use anyhow::{Result, bail, ensure};
use futures_channel::oneshot;
use gpui::{App, Bounds, Pixels, Window};
use percent_encoding::percent_decode_str;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Method, Request, Response, StatusCode, header};
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder};

const ORIGIN: &str = "tempo-card://review";
const SHELL_PATH: &str = "/.tempo-shell";
const DOCUMENT_PATH: &str = "/.tempo-review-";
const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct CardPayload {
    pub html_class: String,
    pub body_class: String,
    pub side: String,
    pub css: String,
    pub html: String,
    pub dark: bool,
    pub has_math: bool,
}

impl CardPayload {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "htmlClass": self.html_class,
            "bodyClass": self.body_class,
            "side": self.side,
            "css": self.css,
            "html": self.html,
            "dark": self.dark,
            "hasMath": self.has_math,
        })
    }
}

#[derive(Clone)]
struct Page {
    path: String,
    html: Option<Arc<[u8]>>,
    payload: CardPayload,
    media: Arc<Path>,
}

type Body = Cow<'static, [u8]>;
type IpcWaker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Surface {
    webview: Option<WebView>,
    current: Rc<RefCell<Option<Page>>>,
    ipc_messages: Rc<RefCell<Vec<String>>>,
    ipc_waker: Rc<RefCell<Option<IpcWaker>>>,
    surface_rgb: Option<(u8, u8, u8)>,
    revision: u64,
    loaded_revision: u64,
    shell_loaded: bool,
    bounds: Option<Bounds<Pixels>>,
    last_logical_rect: Option<(f32, f32, f32, f32)>,
    pub error: Option<String>,
    visible: bool,
}

impl Surface {
    /// Overrides the WebView background RGB used before CSS paints; defaults to `Palette::surface_rgb()`.
    #[allow(dead_code)]
    pub fn set_surface_rgb(&mut self, rgb: (u8, u8, u8)) {
        self.surface_rgb = Some(rgb);
    }

    /// Registers a callback invoked immediately when the WebView posts an IPC message.
    #[allow(dead_code)]
    pub fn set_ipc_waker(&mut self, waker: impl Fn() + Send + Sync + 'static) {
        self.ipc_waker.replace(Some(Arc::new(waker)));
    }

    pub fn show(&mut self, document: String, media: Arc<Path>) {
        self.revision += 1;
        let payload = extract_card_payload(&document);
        let page = Page {
            path: format!("{DOCUMENT_PATH}{}", self.revision),
            html: Some(Arc::from(document.into_bytes())),
            payload,
            media,
        };
        self.current.replace(Some(page));
        self.error = None;
    }

    /// Updates the card directly from a pre-parsed `CardPayload`, avoiding HTML re-parsing.
    #[allow(dead_code)]
    pub fn show_payload(&mut self, payload: CardPayload, media: Arc<Path>) {
        self.revision += 1;
        let page = Page {
            path: format!("{DOCUMENT_PATH}{}", self.revision),
            html: None,
            payload,
            media,
        };
        self.current.replace(Some(page));
        self.error = None;
    }

    #[allow(dead_code)]
    pub fn take_ipc_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut *self.ipc_messages.borrow_mut())
    }

    pub fn typed_input(&self) -> Result<oneshot::Receiver<String>> {
        let view = self
            .webview
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("The card is still loading."))?;
        let (response, received) = oneshot::channel();
        let response = std::sync::Mutex::new(Some(response));
        view.evaluate_script_with_callback(
            "document.getElementById('typeans')?.value?.slice(0, 4096) ?? ''",
            move |json| {
                if let Some(response) = response.lock().expect("single callback").take() {
                    let input = serde_json::from_str::<String>(&json).unwrap_or_default();
                    let _ = response.send(input);
                }
            },
        )?;
        Ok(received)
    }

    pub fn hide(&mut self) -> bool {
        self.current.replace(None);
        self.error = None;
        if !self.visible {
            return false;
        }
        if let Some(view) = &self.webview {
            let _ = view.evaluate_script("window.__tempoClear?.()");
            let _ = view.set_visible(false);
            let _ = view.focus_parent();
        }
        self.visible = false;
        self.bounds = None;
        self.last_logical_rect = None;
        true
    }

    pub fn release_if_hidden(&mut self) {
        if !self.visible {
            self.webview = None;
            self.shell_loaded = false;
            self.last_logical_rect = None;
        }
    }

    pub fn place(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &App) {
        if self.error.is_some() || f32::from(bounds.size.height) < 1.0 {
            return;
        }
        if let Err(error) = self.place_inner(bounds, window, cx) {
            self.hide();
            self.error = Some(format!("WebView could not display this card · {error}"));
        }
    }

    fn place_inner(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &App) -> Result<()> {
        let logical_rect = (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        if self.visible
            && (self.bounds == Some(bounds) || self.last_logical_rect == Some(logical_rect))
            && self.loaded_revision == self.revision
        {
            return Ok(());
        }
        let Some(page) = self.current.borrow().clone() else {
            return Ok(());
        };
        let rect = Rect {
            position: LogicalPosition::new(logical_rect.0, logical_rect.1).into(),
            size: LogicalSize::new(logical_rect.2, logical_rect.3).into(),
        };
        let (r, g, b) = self
            .surface_rgb
            .or_else(|| cx.try_global::<Palette>().map(|p| p.surface_rgb()))
            .unwrap_or(if page.payload.dark {
                (44, 44, 46)
            } else {
                (255, 255, 255)
            });
        let bg = (r, g, b, 255);
        if let Some(webview) = &self.webview {
            if self.bounds != Some(bounds) && self.last_logical_rect != Some(logical_rect) {
                webview.set_bounds(rect)?;
            }
            if self.loaded_revision != self.revision {
                let _ = webview.set_background_color(bg);
                if self.shell_loaded {
                    let json = page.payload.to_json().to_string();
                    webview.evaluate_script(&format!("window.__tempoUpdate({json});"))?;
                } else {
                    let shell_url = format!("{ORIGIN}{SHELL_PATH}");
                    webview.load_url(&shell_url)?;
                    self.shell_loaded = true;
                }
            }
            if !self.visible {
                webview.set_visible(true)?;
            }
        } else {
            let page_for_protocol = self.current.clone();
            let page_for_navigation = self.current.clone();
            let ipc_queue = self.ipc_messages.clone();
            let ipc_waker = self.ipc_waker.clone();
            let executor = cx.background_executor().clone();
            let shell_url = format!("{ORIGIN}{SHELL_PATH}");
            let view = WebViewBuilder::new()
                .with_incognito(true)
                .with_background_color(bg)
                .with_bounds(rect)
                .with_url(&shell_url)
                .with_navigation_handler(move |url| {
                    is_allowed_navigation(
                        &url,
                        page_for_navigation
                            .borrow()
                            .as_ref()
                            .map(|p| p.path.as_str()),
                    )
                })
                .with_ipc_handler(move |req| {
                    ipc_queue.borrow_mut().push(req.into_body());
                    if let Some(waker) = ipc_waker.borrow().as_ref() {
                        waker();
                    }
                })
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_asynchronous_custom_protocol(
                    "tempo-card".into(),
                    move |_, request, responder| {
                        let page = page_for_protocol.borrow().clone();
                        executor
                            .spawn(async move {
                                responder.respond(serve(page.as_ref(), &request));
                            })
                            .detach();
                    },
                )
                .build_as_child(window)?;
            view.focus_parent()?;
            self.webview = Some(view);
            self.shell_loaded = true;
        }
        self.loaded_revision = self.revision;
        self.visible = true;
        self.bounds = Some(bounds);
        self.last_logical_rect = Some(logical_rect);
        Ok(())
    }
}

fn is_allowed_navigation(url: &str, page_path: Option<&str>) -> bool {
    if url == "about:blank" {
        return true;
    }
    let base = url.split('#').next().unwrap_or(url);
    let Some(path) = base.strip_prefix(ORIGIN) else {
        return false;
    };
    path == SHELL_PATH || page_path == Some(path)
}

fn extract_card_payload(document: &str) -> CardPayload {
    let dark = document.contains("nightMode");
    let html_class = extract_attr_around(document, "<html class=\"", "\"")
        .unwrap_or(if dark { "mac nightMode night_mode" } else { "mac" })
        .to_owned();
    let body_class = extract_attr_around(document, "<body class=\"", "\"")
        .unwrap_or(if dark { "card nightMode night_mode" } else { "card" })
        .to_owned();
    let side = extract_attr_around(document, "data-side=\"", "\"")
        .unwrap_or("question")
        .to_owned();
    let css = extract_attr_around(document, "<style id=\"card-css\">", "</style>")
        .unwrap_or("")
        .to_owned();
    let html = document
        .split_once("<div id=\"qa\">")
        .and_then(|(_, rest)| rest.rsplit_once("</div>"))
        .map(|(inner, _)| inner)
        .unwrap_or("")
        .to_owned();
    let has_math = html.contains(r"\(") || html.contains(r"\[");
    CardPayload {
        html_class,
        body_class,
        side,
        css,
        html,
        dark,
        has_math,
    }
}

fn extract_attr_around<'a>(haystack: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    let (_, after) = haystack.split_once(prefix)?;
    let (value, _) = after.split_once(suffix)?;
    Some(value)
}

fn shell_html(initial: Option<&CardPayload>) -> Vec<u8> {
    let base_css = tempo_review::presentation::BASE_WEB_CSS;
    let runtime_js = tempo_review::presentation::CARD_RUNTIME_JS;
    let initial_json = initial
        .map(|p| p.to_json().to_string())
        .unwrap_or_else(|| "null".to_owned());
    let dark_class = if initial.is_some_and(|p| p.dark) {
        " nightMode night_mode"
    } else {
        ""
    };
    format!(
        r#"<!doctype html><html class="mac{dark_class}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'">
<style>{base_css}</style>
<style>
@keyframes tempoFadeUp {{
  from {{ opacity: 0; transform: translateY(6px); }}
  to {{ opacity: 1; transform: translateY(0); }}
}}
#qa.tempo-enter {{
  animation: tempoFadeUp 190ms cubic-bezier(0.20, 0.0, 0.0, 1.0) both;
}}
#image-occlusion-container {{ position:relative; display:inline-block; max-width:100%; }}
#image-occlusion-container img {{ display:block; height:auto; max-height:calc(100vh - 144px); }}
#image-occlusion-canvas {{ position:absolute; inset:0; width:100%; height:100%; pointer-events:none; }}
</style>
<style id="card-css"></style>
<script>
window.MathJax = {{
  startup: {{ typeset: false }},
  tex: {{ inlineMath: [['\\(', '\\)']], displayMath: [['\\[', '\\]']] }}
}};
</script>
<script defer src="/.tempo-mathjax.js"></script>
<script defer src="/.tempo-image-occlusion.js"></script>
</head><body class="card{dark_class}" data-side="question">
<div id="qa"></div>
<script>
{runtime_js}
window.__tempoClear = function() {{
  const qa = document.getElementById('qa');
  if (qa) qa.innerHTML = '';
  const css = document.getElementById('card-css');
  if (css) css.textContent = '';
  if (window.speechSynthesis) window.speechSynthesis.cancel();
  if (window._tempoAudio) {{ window._tempoAudio.pause(); window._tempoAudio.src = ''; }}
}};
window.__tempoUpdate = function(payload) {{
  if (!payload) return;
  document.documentElement.className = payload.htmlClass || 'mac';
  document.body.className = payload.bodyClass || 'card';
  document.body.dataset.side = payload.side || 'question';
  const cssEl = document.getElementById('card-css');
  if (cssEl) cssEl.textContent = payload.css || '';
  const qa = document.getElementById('qa');
  if (!qa) return;
  qa.classList.remove('tempo-enter');
  qa.innerHTML = payload.html || '';
  void qa.offsetWidth;
  qa.classList.add('tempo-enter');
  qa.querySelectorAll('script').forEach(old => {{
    const next = document.createElement('script');
    for (const attr of old.attributes) next.setAttribute(attr.name, attr.value);
    next.textContent = old.textContent;
    old.replaceWith(next);
  }});
  window.tempoAttachTypeans();
  for (const fn of window.onUpdateHook || []) {{
    try {{ fn(); }} catch (_) {{}}
  }}
  const runShown = () => {{
    for (const fn of window.onShownHook || []) {{
      try {{ fn(); }} catch (_) {{}}
    }}
  }};
  if (payload.hasMath && window.MathJax?.typesetPromise) {{
    window.MathJax.typesetClear?.([qa]);
    window.MathJax.typesetPromise([qa]).then(runShown).catch(runShown);
  }} else {{
    requestAnimationFrame(runShown);
  }}
  window.scrollTo(0, 0);
}};
(function() {{
  const initial = {initial_json};
  if (initial) {{
    if (document.readyState === 'loading') {{
      document.addEventListener('DOMContentLoaded', () => window.__tempoUpdate(initial));
    }} else {{
      window.__tempoUpdate(initial);
    }}
  }}
}})();
</script></body></html>"#
    )
    .into_bytes()
}

fn serve(page: Option<&Page>, request: &Request<Vec<u8>>) -> Response<Body> {
    if request.uri().host() != Some("review")
        || !matches!(*request.method(), Method::GET | Method::HEAD)
    {
        return empty(StatusCode::FORBIDDEN);
    }

    let path = request.uri().path();
    if let Some(script) = tempo_review::presentation::web_asset(path) {
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .body(Cow::Borrowed(script))
            .expect("valid built-in asset headers");
    }
    if path == SHELL_PATH {
        let body = if request.method() == Method::HEAD {
            vec![]
        } else {
            shell_html(page.map(|p| &p.payload))
        };
        return Response::builder()
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Cow::Owned(body))
            .expect("valid shell document headers");
    }
    let Some(page) = page else {
        return empty(StatusCode::NOT_FOUND);
    };
    if path == page.path {
        let Some(html) = page.html.as_ref() else {
            return empty(StatusCode::NOT_FOUND);
        };
        let body = if request.method() == Method::HEAD {
            vec![]
        } else {
            html.to_vec()
        };
        return Response::builder()
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Cow::Owned(body))
            .expect("valid card document headers");
    }
    if path.starts_with(DOCUMENT_PATH) {
        return empty(StatusCode::NOT_FOUND);
    }

    match media_response(&page.media, path, request) {
        Ok(response) => response,
        Err(_) => empty(StatusCode::NOT_FOUND),
    }
}

fn media_response(
    root: &Path,
    url_path: &str,
    request: &Request<Vec<u8>>,
) -> Result<Response<Body>> {
    let encoded = url_path.strip_prefix('/').unwrap_or(url_path);
    let decoded = percent_decode_str(encoded).decode_utf8()?;
    ensure!(
        !decoded.contains(['/', '\\', '\0']) && !decoded.is_empty(),
        "Invalid media name"
    );
    let mut parts = Path::new(decoded.as_ref()).components();
    let Some(Component::Normal(name)) = parts.next() else {
        bail!("Invalid media path");
    };
    ensure!(parts.next().is_none(), "Invalid media path");
    let named_path = root.join(name);
    ensure!(
        named_path.symlink_metadata()?.file_type().is_file(),
        "Not a media file"
    );
    let mut file = File::open(&named_path)?;
    let length = file.metadata()?.len();
    let range_header = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    let (offset, limit, content_range) = if let Some(value) = range_header {
        let Some((start, end)) = byte_range(value, length) else {
            return Ok(Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{length}"))
                .body(Cow::Borrowed(&[] as &[u8]))?);
        };
        let end = end.min(start.saturating_add(MAX_ASSET_BYTES - 1));
        (
            start,
            end - start + 1,
            Some(format!("bytes {start}-{end}/{length}")),
        )
    } else {
        if length > MAX_ASSET_BYTES && request.method() != Method::HEAD {
            return Ok(empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        (0, length, None)
    };

    let mut body = Vec::new();
    if request.method() == Method::GET {
        file.seek(SeekFrom::Start(offset))?;
        file.take(limit).read_to_end(&mut body)?;
    }
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::CONTENT_LENGTH, limit.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .header("x-content-type-options", "nosniff");
    if let Some(range) = content_range {
        response = response
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, range);
    }
    Ok(response.body(Cow::Owned(body))?)
}

fn byte_range(header: &str, length: u64) -> Option<(u64, u64)> {
    let last = length.checked_sub(1)?;
    let (start, end) = header.strip_prefix("bytes=")?.split_once('-')?;
    if start.is_empty() {
        let count: u64 = end.parse().ok()?;
        return (count > 0).then_some((length.saturating_sub(count), last));
    }
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        last
    } else {
        end.parse::<u64>().ok()?.min(last)
    };
    (start <= end).then_some((start, end))
}

fn empty(status: StatusCode) -> Response<Body> {
    Response::builder()
        .status(status)
        .body(Cow::Borrowed(&[] as &[u8]))
        .expect("valid error status")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_media_accepts_ranges_and_rejects_traversal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("a b.mp3"), b"0123456789")?;
        let request = Request::builder()
            .header("range", "bytes=2-4")
            .body(Vec::new())?;
        let response = media_response(dir.path(), "/a%20b.mp3", &request)?;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("public, max-age=3600")
        );
        assert_eq!(response.body().as_ref(), b"234");
        assert_eq!(byte_range("bytes=-2", 10), Some((8, 9)));
        assert_eq!(byte_range("bytes=10-", 10), None);
        assert!(media_response(dir.path(), "/%2e%2e%2fa", &request).is_err());
        std::os::unix::fs::symlink("/etc/passwd", dir.path().join("escape.mp3"))?;
        assert!(media_response(dir.path(), "/escape.mp3", &request).is_err());
        Ok(())
    }

    #[test]
    fn navigation_allows_fragments_on_shell_and_blocks_external_urls() {
        assert!(is_allowed_navigation("about:blank", None));
        assert!(is_allowed_navigation(
            "tempo-card://review/.tempo-shell",
            None
        ));
        assert!(is_allowed_navigation(
            "tempo-card://review/.tempo-shell#hint-anchor",
            None
        ));
        assert!(is_allowed_navigation(
            "tempo-card://review/.tempo-review-1#top",
            Some("/.tempo-review-1")
        ));
        assert!(!is_allowed_navigation("https://example.com/", None));
        assert!(!is_allowed_navigation(
            "tempo-card://review/other.html",
            Some("/.tempo-review-1")
        ));
    }

    #[test]
    fn extracts_card_payload_for_persistent_shell() {
        let doc = r#"<!doctype html><html class="mac nightMode night_mode"><head><style id="card-css">.card { color: #eee; }</style></head><body class="card card1 nightMode night_mode" data-side="answer"><div id="qa">Hello \(x^2\)</div><script></script></body></html>"#;
        let payload = extract_card_payload(doc);
        assert!(payload.dark);
        assert!(payload.has_math);
        assert_eq!(payload.side, "answer");
        assert_eq!(payload.css, ".card { color: #eee; }");
        assert_eq!(payload.html, r"Hello \(x^2\)");
    }
}
