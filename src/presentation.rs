mod native;
pub use native::{Align, Attributes, NativeFace, NativeStyle, Span};

use anki::card_rendering::extract_av_tags;
use anki::latex::extract_latex;
use anki::prelude::I18n;
use anki_proto::card_rendering::av_tag::Value;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

const STOCK_CSS: &str = ".card { font-family: arial; font-size: 20px; line-height: 1.5; text-align: center; color: black; background-color: white; }";
const OLDER_STOCK_CSS: &str = ".card { font-family: arial; font-size: 20px; text-align: center; color: black; background-color: white; }";

#[derive(Debug, Clone, PartialEq)]
pub struct TtsSpec {
    pub field_text: String,
    pub lang: String,
    pub speed: f32,
}

#[derive(Debug)]
pub enum Presentation {
    Native(NativeCard),
    Web(WebCard),
}

impl Presentation {
    pub fn sounds(&self, answer: bool) -> &[String] {
        match self {
            Presentation::Native(card) => {
                if answer {
                    &card.back.sounds
                } else {
                    &card.front.sounds
                }
            }
            Presentation::Web(card) => {
                if answer {
                    &card.back_sounds
                } else {
                    &card.front_sounds
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct NativeCard {
    pub front: NativeFace,
    pub back: NativeFace,
    pub repeats_front: bool,
    pub style: NativeStyle,
}

#[derive(Debug)]
pub struct WebCard {
    pub front: String,
    pub back: String,
    pub css: String,
    pub template_number: u32,
    pub has_typing: bool,
    pub front_sounds: Vec<String>,
    pub back_sounds: Vec<String>,
    pub front_tts: Vec<TtsSpec>,
    pub back_tts: Vec<TtsSpec>,
    pub has_hints: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPayload {
    pub html: String,
    pub css: String,
    pub side: &'static str,
    pub template_number: u32,
    pub dark: bool,
    pub needs_mathjax: bool,
    pub needs_image_occlusion: bool,
}

impl WebCard {
    /// Produces an isolated document. The host must supply the matching local-media origin.
    pub fn document(&self, answer: bool, comparison: Option<&str>) -> String {
        self.document_with_appearance(answer, comparison, false)
    }

    pub fn payload_with_appearance(
        &self,
        answer: bool,
        comparison: Option<&str>,
        dark: bool,
    ) -> CardPayload {
        let html = self.qa_html(answer, comparison);
        let needs_mathjax = html.contains(r"\(") || html.contains(r"\[");
        let needs_image_occlusion = html.contains("anki.imageOcclusion.setup");
        CardPayload {
            html,
            css: self.css.clone(),
            side: if answer { "answer" } else { "question" },
            template_number: self.template_number,
            dark,
            needs_mathjax,
            needs_image_occlusion,
        }
    }

    pub fn document_with_appearance(
        &self,
        answer: bool,
        comparison: Option<&str>,
        dark: bool,
    ) -> String {
        let payload = self.payload_with_appearance(answer, comparison, dark);
        let dark_class = if payload.dark {
            " nightMode night_mode"
        } else {
            ""
        };
        let math = if payload.needs_mathjax {
            r#"<script defer src="/.tempo-mathjax.js"></script>"#
        } else {
            ""
        };
        let occlusion = if payload.needs_image_occlusion {
            r#"<style>
#image-occlusion-container { position:relative; display:inline-block; max-width:100%; }
#image-occlusion-container img { display:block; height:auto; max-height:calc(100vh - 144px); }
#image-occlusion-canvas { position:absolute; inset:0; width:100%; height:100%; pointer-events:none; }
</style><script src="/.tempo-image-occlusion.js"></script>"#
        } else {
            ""
        };
        format!(
            r#"<!doctype html><html class="mac{dark_class}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'">
<style>{BASE_WEB_CSS}</style>
<style id="card-css">{css}</style>{math}{occlusion}</head><body class="card card{number}{dark_class}" data-side="{side}">
<div id="qa">{html}</div>
<script>{CARD_RUNTIME_JS}</script>
</body></html>"#,
            css = payload.css,
            number = payload.template_number,
            side = payload.side,
            html = payload.html
        )
    }

    pub fn qa_html(&self, answer: bool, comparison: Option<&str>) -> String {
        let raw = if answer { &self.back } else { &self.front };
        let (first, rest) = if answer {
            let cmp = comparison.unwrap_or_default();
            (cmp, cmp)
        } else if self.has_typing {
            (
                r#"<input type="text" id="typeans" autocomplete="off" aria-label="Your answer">"#,
                r#"<input type="text" class="typeans" autocomplete="off" aria-label="Your answer">"#,
            )
        } else {
            ("", "")
        };
        replace_type_markers(raw, first, rest)
    }
}

pub const BASE_WEB_CSS: &str = r#"body { overflow-wrap: anywhere; margin: 24px; }
img, video, audio { max-width: 100%; }
#typeans, .typeans { font: inherit; max-width: 100%; }
.typeGood { background: #b3edc2; color: #093817; }
.typeBad { background: #f3bec5; color: #4e0d17; }
.typeMissed { background: #e1e0ee; color: #292838; }
.nightMode .typeGood, .night_mode .typeGood { background: #1c5b31; color: #c8f5d5; }
.nightMode .typeBad, .night_mode .typeBad { background: #6b1d28; color: #ffd4da; }
.nightMode .typeMissed, .night_mode .typeMissed { background: #3a3a4a; color: #d8d8ec; }
.cloze { font-weight: bold; color: #0000ff; }
.nightMode .cloze, .night_mode .cloze { color: #add8e6; }
a.hint { display: inline-block; color: #3b82f6; text-decoration: none; cursor: pointer; }
a.hint:hover { text-decoration: underline; }
.nightMode a.hint, .night_mode a.hint { color: #60a5fa; }
.replay-button { display: inline-flex; align-items: center; justify-content: center; width: 32px; height: 32px; border-radius: 50%; text-decoration: none; vertical-align: middle; margin: 0 4px; color: inherit; cursor: pointer; }
.replay-button svg { width: 28px; height: 28px; fill: currentColor; opacity: 0.8; }
.replay-button svg circle { fill: none; stroke: currentColor; stroke-width: 3; }
.replay-button:hover svg { opacity: 1; }
.card.nightMode, .card.night_mode { color: #eee; background: #232323; }"#;

pub const CARD_RUNTIME_JS: &str = r#"window.onUpdateHook ??= [];
window.onShownHook ??= [];
window.pycmd ??= function(cmd) {
  try { window.ipc?.postMessage(String(cmd)); } catch (_) {}
};
window.tempoPlayAudio ??= function(el, src) {
  if (!window._tempoAudio) window._tempoAudio = new Audio();
  window._tempoAudio.src = src;
  window._tempoAudio.play().catch(() => {});
  const name = el?.dataset?.sound;
  if (name) window.pycmd('play:' + name);
};
window.tempoPlayTts ??= function(el) {
  if (!window.speechSynthesis || !el?.dataset?.ttsText) return;
  window.speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(el.dataset.ttsText);
  if (el.dataset.ttsLang) u.lang = el.dataset.ttsLang;
  const spd = parseFloat(el.dataset.ttsSpeed);
  if (Number.isFinite(spd) && spd > 0) u.rate = spd;
  window.speechSynthesis.speak(u);
};
window.tempoAttachTypeans ??= function() {
  const input = document.getElementById('typeans');
  if (!input || input.dataset.tempoBound) return;
  input.dataset.tempoBound = '1';
  input.addEventListener('keydown', function(e) {
    if (e.key === 'Enter') {
      e.preventDefault();
      window.pycmd('ans');
    } else if (e.key === 'Escape') {
      input.blur();
    }
  });
};
window.tempoAttachTypeans();"#;

/// Shared card runtime assets for a desktop or mobile WebView scheme handler.
pub fn web_asset(path: &str) -> Option<&'static [u8]> {
    match path {
        "/.tempo-mathjax.js" => Some(include_bytes!("../assets/mathjax/tex-svg-full.js")),
        "/.tempo-image-occlusion.js" => Some(include_bytes!("../assets/image-occlusion.js")),
        _ => None,
    }
}

pub fn classify(
    front: &str,
    back: &str,
    css: &str,
    latex_svg: bool,
    template_number: u32,
    tr: &I18n,
) -> Presentation {
    if let Some(card) = native_card(front, back, css) {
        return Presentation::Native(card);
    }

    web_card(front, back, css, latex_svg, template_number, tr)
}

pub(crate) fn web_card(
    front: &str,
    back: &str,
    css: &str,
    latex_svg: bool,
    template_number: u32,
    tr: &I18n,
) -> Presentation {
    let (front_html, front_sounds, front_tts) = web_side(front, true, latex_svg, tr);
    let (back_html, back_sounds, back_tts) = web_side(back, false, latex_svg, tr);
    let has_hints = front_html.contains("class=\"hint\"")
        || back_html.contains("class=\"hint\"")
        || front_html.contains("class='hint'")
        || back_html.contains("class='hint'");
    Presentation::Web(WebCard {
        front: front_html,
        back: back_html,
        css: css.to_owned(),
        template_number,
        has_typing: false,
        front_sounds,
        back_sounds,
        front_tts,
        back_tts,
        has_hints,
    })
}

fn native_card(front: &str, back: &str, css: &str) -> Option<NativeCard> {
    let style = native::parse_style(css, STOCK_CSS, OLDER_STOCK_CSS)?;
    let back = back.trim();
    let (back, repeats_front) = match split_answer_rule(back) {
        Some((repeated, answer)) if repeated.trim() == front.trim() => (answer, true),
        Some(_) => return None,
        None => (back, false),
    };

    Some(NativeCard {
        front: native::parse(front)?,
        back: native::parse(back)?,
        repeats_front,
        style,
    })
}

/// Splits `back` at `<hr id=answer>` (including quoted, self-closing, and whitespace variants).
pub(crate) fn split_answer_rule(back: &str) -> Option<(&str, &str)> {
    let bytes = back.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b'h')
            && bytes[i + 2].eq_ignore_ascii_case(&b'r')
            && bytes[i + 3].is_ascii_whitespace()
            && let Some(rel_end) = back[i..].find('>')
        {
            let tag_end = i + rel_end;
            let attrs = back[i + 3..tag_end].trim();
            let attrs = attrs.strip_suffix('/').unwrap_or(attrs).trim();
            if is_answer_hr_attrs(attrs) {
                return Some((&back[..i], &back[tag_end + 1..]));
            }
        }
        i += 1;
    }
    None
}

fn is_answer_hr_attrs(attrs: &str) -> bool {
    let Some((name, rest)) = attrs.split_once('=') else {
        return false;
    };
    if !name.trim().eq_ignore_ascii_case("id") {
        return false;
    }
    let val = rest.trim();
    let val = val
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(val);
    val.eq_ignore_ascii_case("answer")
}

fn escape_html_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn web_side(
    input: &str,
    question: bool,
    svg: bool,
    tr: &I18n,
) -> (String, Vec<String>, Vec<TtsSpec>) {
    let (html, tags) = extract_av_tags(input, question, tr);
    let (html, _) = extract_latex(&html, svg);
    let mut sounds = Vec::new();
    let mut tts_list = Vec::new();
    if tags.is_empty() {
        return (html.into_owned(), sounds, tts_list);
    }

    let mut controls = Vec::with_capacity(tags.len());
    for tag in tags {
        let control = match tag.value {
            Some(Value::SoundOrVideo(filename)) => {
                let url = utf8_percent_encode(&filename, NON_ALPHANUMERIC).to_string();
                let extension = filename
                    .rsplit('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(extension.as_str(), "mp4" | "m4v" | "mov" | "webm") {
                    sounds.push(filename);
                    format!(r#"<video controls preload="none" src="/{url}"></video>"#)
                } else {
                    let escaped = escape_html_attr(&filename);
                    sounds.push(filename);
                    format!(
                        r##"<a class="replay-button soundLink" href="#" onclick="tempoPlayAudio(this,'/{url}');return false;" data-sound="{escaped}" aria-label="Play {escaped}"><svg viewBox="0 0 64 64"><circle cx="32" cy="32" r="29"/><path d="M26 20 L46 32 L26 44 Z"/></svg></a>"##
                    )
                }
            }
            Some(Value::Tts(tts)) => {
                let escaped_text = escape_html_attr(&tts.field_text);
                let escaped_lang = escape_html_attr(&tts.lang);
                let speed = tts.speed;
                tts_list.push(TtsSpec {
                    field_text: tts.field_text,
                    lang: tts.lang,
                    speed,
                });
                format!(
                    r##"<a class="replay-button soundLink tts-button" href="#" onclick="tempoPlayTts(this);return false;" data-tts-text="{escaped_text}" data-tts-lang="{escaped_lang}" data-tts-speed="{speed}" aria-label="Speak"><svg viewBox="0 0 64 64"><circle cx="32" cy="32" r="29"/><path d="M26 20 L46 32 L26 44 Z"/></svg></a>"##
                )
            }
            None => String::new(),
        };
        controls.push(control);
    }

    let prefix = if question { "[anki:play:q:" } else { "[anki:play:a:" };
    let mut out = String::with_capacity(html.len() + controls.len() * 128);
    let mut rest: &str = &html;
    while let Some(pos) = rest.find(prefix) {
        out.push_str(&rest[..pos]);
        let after_prefix = &rest[pos + prefix.len()..];
        if let Some(close) = after_prefix.find(']')
            && let Ok(index) = after_prefix[..close].parse::<usize>()
            && let Some(control) = controls.get(index)
        {
            out.push_str(control);
            rest = &after_prefix[close + 1..];
        } else {
            out.push_str(prefix);
            rest = after_prefix;
        }
    }
    out.push_str(rest);

    (out, sounds, tts_list)
}

pub(crate) fn type_field(html: &str) -> Option<&str> {
    let (_, pattern) = html.split_once("[[type:")?;
    let (field, _) = pattern.split_once("]]")?;
    Some(field)
}

pub fn type_fields(html: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut rest = html;
    while let Some((_, marker)) = rest.split_once("[[type:") {
        let Some((field, suffix)) = marker.split_once("]]") else {
            break;
        };
        fields.push(field);
        rest = suffix;
    }
    fields
}

fn replace_type_markers(html: &str, first: &str, subsequent: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut rest = html;
    let mut replacement = first;
    while let Some((prefix, marker)) = rest.split_once("[[type:") {
        let Some((_, suffix)) = marker.split_once("]]") else {
            break;
        };
        result.push_str(prefix);
        result.push_str(replacement);
        replacement = subsequent;
        rest = suffix;
    }
    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_basic_card_and_decodes_entities() {
        let card = native_card("x &lt; y", "x &lt; y\n<hr id=answer>\nTrue", STOCK_CSS).unwrap();
        assert_eq!(card.front.text, "x < y");
        assert_eq!(card.back.text, "True");
        assert!(card.repeats_front);
    }

    #[test]
    fn recognizes_frontside_answer_rule_variants() {
        for rule in [
            "<hr id=answer>",
            "<hr id=\"answer\">",
            "<hr id='answer'>",
            "<hr id=answer/>",
            "<hr id=answer />",
            "<hr  id = \"answer\"  />",
            "<HR ID=\"ANSWER\">",
        ] {
            let back = format!("Front\n{rule}\nBack");
            let card = native_card("Front", &back, STOCK_CSS).unwrap();
            assert!(card.repeats_front, "failed for {rule}");
            assert_eq!(card.back.text, "Back");
        }
    }

    #[test]
    fn extracts_sounds_natively_without_forcing_webview() {
        let card = native_card(
            "bonjour [sound:bonjour.mp3]",
            "hello [sound:hello.ogg]",
            STOCK_CSS,
        )
        .unwrap();
        assert_eq!(card.front.text, "bonjour");
        assert_eq!(card.front.sounds, vec!["bonjour.mp3"]);
        assert_eq!(card.back.text, "hello");
        assert_eq!(card.back.sounds, vec!["hello.ogg"]);
    }

    #[test]
    fn web_card_extracts_sounds_and_handles_tts() {
        let tr = I18n::template_only();
        let Presentation::Web(web) = web_card(
            "Listen [sound:clip.mp3]",
            "Speak [anki:tts lang=en_US]hello world[/anki:tts]",
            "",
            false,
            1,
            &tr,
        ) else {
            panic!("expected web card");
        };
        assert_eq!(web.front_sounds, vec!["clip.mp3"]);
        assert!(web.front.contains("replay-button"));
        assert!(web.front.contains("tempoPlayAudio"));
        assert_eq!(web.back_tts.len(), 1);
        assert_eq!(web.back_tts[0].field_text, "hello world");
        assert_eq!(web.back_tts[0].lang, "en_US");
        assert!(web.back.contains("tempoPlayTts"));
    }

    #[test]
    fn preserves_multiple_type_markers_and_injects_default_css() {
        let tr = I18n::template_only();
        let Presentation::Web(mut web) = web_card(
            "{{hint}}<a class=\"hint\">Hint</a> [[type:First]] and [[type:Second]]",
            "[[type:First]] / [[type:Second]]",
            "",
            false,
            1,
            &tr,
        ) else {
            panic!("expected web card");
        };
        web.has_typing = true;
        assert_eq!(type_fields("[[type:First]] [[type:Second]]"), vec!["First", "Second"]);
        let q_doc = web.document_with_appearance(false, None, true);
        assert!(q_doc.contains(r#"id="typeans""#));
        assert!(q_doc.contains(r#"class="typeans""#));
        assert!(q_doc.contains(".cloze"));
        assert!(q_doc.contains("a.hint"));
        assert!(q_doc.contains(".replay-button"));
        assert!(q_doc.contains(".nightMode .typeGood"));
        assert!(q_doc.contains("pycmd"));
        let a_doc = web.document_with_appearance(true, Some("<span>ok</span>"), false);
        assert_eq!(a_doc.matches("<span>ok</span>").count(), 2);
        let payload = web.payload_with_appearance(true, Some("<span>ok</span>"), true);
        assert_eq!(payload.side, "answer");
        assert!(payload.dark);
        assert_eq!(payload.html.matches("<span>ok</span>").count(), 2);
    }

    #[test]
    fn web_side_single_pass_replaces_multiple_av_tags() {
        let tr = I18n::template_only();
        let Presentation::Web(web) = web_card(
            "One [sound:a.mp3] Two [sound:b.mp3] Three [anki:tts lang=en_US]hi[/anki:tts]",
            "Back",
            "",
            false,
            1,
            &tr,
        ) else {
            panic!("expected web card");
        };
        assert_eq!(web.front_sounds, vec!["a.mp3", "b.mp3"]);
        assert_eq!(web.front_tts.len(), 1);
        assert!(!web.front.contains("[anki:play:"));
        assert!(web.front.contains("a.mp3"));
        assert!(web.front.contains("b.mp3"));
        assert!(web.front.contains("tempoPlayTts"));
    }

    #[test]
    fn preserves_supported_custom_css_without_a_webview() {
        let card = native_card(
            "bonjour",
            "<b>hello</b>",
            ".card {font-size:24px; line-height: 1.25; text-align:left; color:#123456}",
        )
        .unwrap();
        assert_eq!(card.style.align, Align::Left);
        assert_eq!(card.style.line_height, 30.);
        assert_eq!(card.style.text_color, Some(0x123456));
        assert!(native_card("a", "b", ".card { font-size: 20px } p { margin: 5px }").is_none());
    }

    #[test]
    #[ignore = "release native renderer throughput probe"]
    fn profile_native_formatting() {
        use std::{hint::black_box, time::Instant};
        let start = Instant::now();
        for _ in 0..10_000 {
            let result = native_card(
                black_box("<div><b>Comment</b> allez-vous?</div><i>Example</i>"),
                black_box("<div>How are <u>you</u>?</div>"),
                black_box(STOCK_CSS),
            );
            assert!(black_box(result).is_some());
        }
        eprintln!(
            "10,000 formatted native cards: {:.2?} total",
            start.elapsed()
        );
    }

    #[test]
    fn falls_back_for_markup_css_and_special_renderers() {
        for front in [
            "<img src=https://example.org/a.png>",
            "<script>void 0</script>",
            "[[type:Back]]",
            r"\(a+b\)",
        ] {
            assert!(native_card(front, "back", STOCK_CSS).is_none(), "{front}");
        }
        assert!(native_card("front", "back", ".card { color: green }").is_none());
    }
}
