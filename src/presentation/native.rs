use std::ops::Range;

use html_escape::decode_html_entities;
use percent_encoding::percent_decode_str;

const CLOZE: &str =
    ".cloze { font-weight: bold; color: blue; } .nightMode .cloze { color: lightblue; }";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct NativeFace {
    pub text: String,
    pub spans: Vec<Span>,
    pub image: Option<String>,
    pub sounds: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub attrs: Attributes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributes(u16);

impl Attributes {
    const BOLD: u16 = 1 << 0;
    const ITALIC: u16 = 1 << 1;
    const UNDERLINE: u16 = 1 << 2;
    const STRIKE: u16 = 1 << 3;
    const CLOZE: u16 = Self::BOLD | (1 << 4);
    const CODE: u16 = 1 << 5;
    const SUB: u16 = 1 << 6;
    const SUP: u16 = 1 << 7;
    const HEADING: u16 = 1 << 8;
    const QUOTE: u16 = 1 << 9;

    pub fn bold(self) -> bool {
        self.0 & Self::BOLD != 0
    }
    pub fn italic(self) -> bool {
        self.0 & Self::ITALIC != 0
    }
    pub fn underline(self) -> bool {
        self.0 & Self::UNDERLINE != 0
    }
    pub fn strike(self) -> bool {
        self.0 & Self::STRIKE != 0
    }
    pub fn cloze(self) -> bool {
        self.0 & (1 << 4) != 0
    }
    pub fn code(self) -> bool {
        self.0 & Self::CODE != 0
    }
    pub fn sub(self) -> bool {
        self.0 & Self::SUB != 0
    }
    pub fn sup(self) -> bool {
        self.0 & Self::SUP != 0
    }
    pub fn heading(self) -> bool {
        self.0 & Self::HEADING != 0
    }
    pub fn quote(self) -> bool {
        self.0 & Self::QUOTE != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeStyle {
    pub size: f32,
    pub line_height: f32,
    pub align: Align,
    pub font: &'static str,
    pub text_color: Option<u32>,
    pub background: Option<u32>,
    pub margin: Option<f32>,
    pub padding: Option<f32>,
    pub cloze_color: Option<u32>,
    pub night_cloze_color: Option<u32>,
}

impl Default for NativeStyle {
    fn default() -> Self {
        Self {
            size: 20.,
            line_height: 30.,
            align: Align::Center,
            font: "Arial",
            text_color: None,
            background: None,
            margin: None,
            padding: None,
            cloze_color: None,
            night_cloze_color: None,
        }
    }
}

pub(super) fn parse_style(css: &str, current: &str, legacy: &str) -> Option<NativeStyle> {
    if stock_style(css, current, legacy) {
        return Some(NativeStyle::default());
    }

    let stripped_owned;
    let stripped = if css.contains("/*") {
        stripped_owned = strip_css_comments(css);
        stripped_owned.as_str()
    } else {
        css
    };
    let mut style = NativeStyle::default();
    let mut multiplier = 1.5;
    let mut saw_rule = false;

    let mut rest = stripped.trim();
    while !rest.is_empty() {
        let (selector, after_open) = rest.split_once('{')?;
        let (body, after_close) = after_open.split_once('}')?;
        rest = after_close.trim();
        let selector = selector.trim();
        saw_rule = true;

        match selector {
            ".card" => parse_card_declarations(body, &mut style, &mut multiplier)?,
            ".cloze" => parse_cloze_declarations(body, &mut style.cloze_color)?,
            ".nightMode .cloze" | ".night_mode .cloze" => {
                parse_cloze_declarations(body, &mut style.night_cloze_color)?;
            }
            ".cloze-inactive" => parse_cloze_declarations(body, &mut None)?,
            _ => return None,
        }
    }

    if !saw_rule {
        return None;
    }
    style.line_height = multiplier * style.size;
    Some(style)
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        if let Some((_, after_end)) = after.split_once("*/") {
            rest = after_end;
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn parse_card_declarations(
    body: &str,
    style: &mut NativeStyle,
    multiplier: &mut f32,
) -> Option<()> {
    for declaration in body.split(';').map(str::trim).filter(|l| !l.is_empty()) {
        let (property, value) = declaration.split_once(':')?;
        let value = value.trim();
        match property.trim() {
            "font-family" => {
                style.font = match value.to_ascii_lowercase().as_str() {
                    "arial" | "arial, sans-serif" | "sans-serif" | "helvetica"
                    | "helvetica neue" | "system-ui" | "-apple-system" => "Arial",
                    "georgia" | "serif" | "times" | "times new roman" => "Georgia",
                    "menlo" | "monospace" | "courier" | "courier new" | "sf mono" => "Menlo",
                    _ => return None,
                }
            }
            "font-size" => {
                let size: f32 = value.strip_suffix("px")?.parse().ok()?;
                if !(10. ..=72.).contains(&size) {
                    return None;
                }
                style.size = size;
            }
            "line-height" => {
                let mult: f32 = value.parse().ok()?;
                if !(1. ..=3.).contains(&mult) {
                    return None;
                }
                *multiplier = mult;
            }
            "text-align" => {
                style.align = match value {
                    "left" => Align::Left,
                    "right" => Align::Right,
                    "center" => Align::Center,
                    _ => return None,
                }
            }
            "color" => style.text_color = Some(hex(value)?),
            "background-color" | "background" => style.background = Some(hex(value)?),
            "margin" => style.margin = Some(parse_spacing(value)?),
            "padding" => style.padding = Some(parse_spacing(value)?),
            _ => return None,
        }
    }
    Some(())
}

fn parse_cloze_declarations(body: &str, color_out: &mut Option<u32>) -> Option<()> {
    for declaration in body.split(';').map(str::trim).filter(|l| !l.is_empty()) {
        let (property, value) = declaration.split_once(':')?;
        let value = value.trim();
        match property.trim() {
            "color" => *color_out = Some(hex(value)?),
            "font-weight" if matches!(value, "bold" | "700" | "600" | "normal") => {}
            _ => return None,
        }
    }
    Some(())
}

fn parse_spacing(value: &str) -> Option<f32> {
    let first = value.split_whitespace().next()?;
    if first == "0" {
        return Some(0.);
    }
    let px_val: f32 = first.strip_suffix("px")?.parse().ok()?;
    (0. ..=200.).contains(&px_val).then_some(px_val)
}

fn hex(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok(),
        3 => {
            let mut full = 0u32;
            for b in hex.bytes() {
                let digit = (b as char).to_digit(16)?;
                full = (full << 8) | (digit << 4) | digit;
            }
            Some(full)
        }
        _ => None,
    }
}

pub(super) fn stock_style(css: &str, current: &str, legacy: &str) -> bool {
    fn compact(s: &str) -> impl Iterator<Item = u8> + '_ {
        s.bytes().filter(|byte| !byte.is_ascii_whitespace())
    }
    let css = css.trim();
    css.is_empty()
        || [current, legacy].into_iter().any(|stock| {
            compact(css).eq(compact(stock)) || compact(css).eq(compact(stock).chain(compact(CLOZE)))
        })
}

fn strip_sounds(input: &str) -> Option<(String, Vec<String>)> {
    if !input.contains("[sound:") {
        return None;
    }
    let mut cleaned = String::with_capacity(input.len());
    let mut sounds = Vec::new();
    let mut rest = input;
    while let Some((before, after)) = rest.split_once("[sound:") {
        cleaned.push_str(before);
        let (name, tail) = after.split_once(']')?;
        let name = name.trim();
        if !name.is_empty() && !name.contains(['/', '\\', '\0']) {
            sounds.push(name.to_owned());
        }
        rest = tail;
    }
    cleaned.push_str(rest);
    Some((cleaned, sounds))
}

#[derive(Clone, Copy)]
enum ListKind {
    Unordered,
    Ordered(u32),
}

struct StackFrame {
    tag: &'static str,
    attrs: u16,
    list: Option<ListKind>,
}

fn ensure_newline(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}

pub(super) fn parse(html: &str) -> Option<NativeFace> {
    let trimmed = html.trim();
    if trimmed.len() > 48 * 1024
        || ["[anki:", "[latex]", "[$", "[[type:", r"\(", r"\["]
            .into_iter()
            .any(|token| trimmed.contains(token))
    {
        return None;
    }

    let (owned_clean, sounds) = if trimmed.contains("[sound:") {
        let (c, s) = strip_sounds(trimmed)?;
        (Some(c), s)
    } else {
        (None, Vec::new())
    };
    let mut rest = owned_clean.as_deref().unwrap_or(trimmed).trim();

    if !rest.contains(['<', '&'])
        && !rest
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() && byte != b' ')
        && !rest.as_bytes().windows(2).any(|pair| pair == b"  ")
    {
        return Some(NativeFace {
            text: rest.to_owned(),
            sounds,
            ..Default::default()
        });
    }

    let mut face = NativeFace {
        text: String::with_capacity(rest.len()),
        sounds,
        ..Default::default()
    };
    const EMPTY_FRAME: StackFrame = StackFrame {
        tag: "",
        attrs: 0,
        list: None,
    };
    let mut stack: [StackFrame; 24] = [EMPTY_FRAME; 24];
    let mut depth = 0;
    let mut pending_space = false;

    loop {
        let (content, next) = rest.split_once('<').unwrap_or((rest, ""));
        let in_pre = stack[..=depth].iter().any(|f| f.tag == "pre");
        append(
            &mut face,
            content,
            Attributes(stack[depth].attrs),
            &mut pending_space,
            in_pre,
        );
        if content.len() == rest.len() {
            break;
        }
        let (tag, remaining) = next.split_once('>')?;
        let tag = tag.trim();
        rest = remaining;

        if matches!(tag, "br" | "br/" | "br /") {
            face.text.push('\n');
            pending_space = false;
            continue;
        }
        if matches!(tag, "hr" | "hr/" | "hr /") {
            ensure_newline(&mut face.text);
            face.text.push_str("────────\n");
            pending_space = false;
            continue;
        }
        if tag.starts_with("img ") {
            if face.image.is_some() {
                return None;
            }
            face.image = Some(parse_img_tag(tag)?);
            pending_space = false;
            continue;
        }

        if let Some(end_tag) = tag.strip_prefix('/') {
            if depth == 0 || stack[depth].tag != end_tag {
                return None;
            }
            if matches!(
                end_tag,
                "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li"
                    | "blockquote" | "pre"
            ) {
                ensure_newline(&mut face.text);
            }
            pending_space = false;
            depth -= 1;
            continue;
        }

        let (name, flags, list): (&'static str, u16, Option<ListKind>) = match tag {
            "b" | "strong" => (
                if tag == "b" { "b" } else { "strong" },
                Attributes::BOLD,
                None,
            ),
            "i" | "em" => (if tag == "i" { "i" } else { "em" }, Attributes::ITALIC, None),
            "u" => ("u", Attributes::UNDERLINE, None),
            "s" | "strike" | "del" => (
                match tag {
                    "s" => "s",
                    "strike" => "strike",
                    _ => "del",
                },
                Attributes::STRIKE,
                None,
            ),
            "code" => ("code", Attributes::CODE, None),
            "sub" => ("sub", Attributes::SUB, None),
            "sup" => ("sup", Attributes::SUP, None),
            "pre" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("pre", Attributes::CODE, None)
            }
            "blockquote" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("blockquote", Attributes::QUOTE | Attributes::ITALIC, None)
            }
            "div" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("div", 0, None)
            }
            "p" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("p", 0, None)
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                let static_name = match tag {
                    "h1" => "h1",
                    "h2" => "h2",
                    "h3" => "h3",
                    "h4" => "h4",
                    "h5" => "h5",
                    _ => "h6",
                };
                (static_name, Attributes::BOLD | Attributes::HEADING, None)
            }
            "ul" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("ul", 0, Some(ListKind::Unordered))
            }
            "ol" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                ("ol", 0, Some(ListKind::Ordered(0)))
            }
            "li" => {
                ensure_newline(&mut face.text);
                pending_space = false;
                let prefix = match stack[..=depth].iter().rev().find_map(|f| f.list.as_ref()) {
                    Some(ListKind::Ordered(_)) => {
                        for f in stack[..=depth].iter_mut().rev() {
                            if let Some(ListKind::Ordered(n)) = &mut f.list {
                                *n += 1;
                                face.text.push_str(&format!("{n}. "));
                                break;
                            }
                        }
                        true
                    }
                    Some(ListKind::Unordered) | None => {
                        face.text.push_str("• ");
                        true
                    }
                };
                let _ = prefix;
                ("li", 0, None)
            }
            "span" => ("span", 0, None),
            _ if tag.starts_with("span ") => {
                let class = cloze_attributes(tag.strip_prefix("span ")?)?;
                ("span", if class { Attributes::CLOZE } else { 0 }, None)
            }
            _ => return None,
        };
        if depth + 1 >= stack.len() {
            return None;
        }
        stack[depth + 1] = StackFrame {
            tag: name,
            attrs: stack[depth].attrs | flags,
            list,
        };
        depth += 1;
    }
    if depth != 0 {
        return None;
    }
    if face.image.is_some() {
        let trimmed_len = face.text.trim().len();
        if trimmed_len == 0 {
            face.text.clear();
            face.spans.clear();
        }
    }
    Some(face)
}

fn append(
    face: &mut NativeFace,
    html: &str,
    attrs: Attributes,
    pending_space: &mut bool,
    in_pre: bool,
) {
    let start = face.text.len();
    if in_pre {
        if html.contains('&') {
            face.text.push_str(&decode_html_entities(html));
        } else {
            face.text.push_str(html);
        }
    } else {
        for token in html.split_inclusive(|c: char| c.is_ascii_whitespace()) {
            let trimmed = token.trim_end_matches(|c: char| c.is_ascii_whitespace());
            if !trimmed.is_empty() {
                if *pending_space && !face.text.is_empty() && !face.text.ends_with('\n') {
                    face.text.push(' ');
                }
                if trimmed.contains('&') {
                    face.text.push_str(&decode_html_entities(trimmed));
                } else {
                    face.text.push_str(trimmed);
                }
            }
            if trimmed.len() != token.len() {
                *pending_space = true;
            } else if !trimmed.is_empty() {
                *pending_space = false;
            }
        }
    }
    let end = face.text.len();
    if attrs != Attributes::default() && start != end {
        if let Some(span) = face.spans.last_mut()
            && span.range.end == start
            && span.attrs == attrs
        {
            span.range.end = end;
        } else {
            face.spans.push(Span {
                range: start..end,
                attrs,
            });
        }
    }
}

fn attribute(input: &str) -> Option<(&str, &str, &str)> {
    let (name, rest) = input.trim_start().split_once('=')?;
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (value, remaining) = rest[1..].split_once(quote)?;
    Some((name, value, remaining))
}

fn cloze_attributes(mut input: &str) -> Option<bool> {
    let mut class = None;
    while !input.trim().is_empty() {
        let (name, value, rest) = attribute(input)?;
        match name {
            "class" if class.is_none() => {
                class = Some(match value {
                    "cloze" => true,
                    "cloze-inactive" => false,
                    _ => return None,
                })
            }
            "data-cloze" => {}
            "data-ordinal" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {}
            _ => return None,
        }
        input = rest;
    }
    class
}

fn parse_img_tag(tag: &str) -> Option<String> {
    let raw = tag.strip_prefix("img ")?;
    let mut src = None;
    let mut rest = raw.strip_suffix('/').unwrap_or(raw).trim();
    while !rest.trim().is_empty() {
        let (name, value, next) = attribute(rest)?;
        match name {
            "src" if src.is_none() => src = Some(value),
            "alt" => {}
            _ => return None,
        }
        rest = next;
    }
    let decoded = decode_html_entities(src?);
    let path = percent_decode_str(&decoded).decode_utf8().ok()?;
    if path.contains(['/', '\\', ':', '\0', '?', '#']) {
        return None;
    }
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp").then(|| path.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_have_nonoverlapping_utf8_spans() {
        let face = parse("<b>caf&eacute; <i>日本語</i></b><br> next").unwrap();
        assert_eq!(face.text, "café 日本語\nnext");
        assert_eq!(face.spans.len(), 2);
        assert!(face.spans[1].attrs.bold() && face.spans[1].attrs.italic());
        assert_eq!(&face.text[face.spans[1].range.clone()], " 日本語");
    }

    #[test]
    fn only_local_simple_raster_images_take_fast_path() {
        assert_eq!(
            parse(r#"<img src="caf%C3%A9.png">"#)
                .unwrap()
                .image
                .as_deref(),
            Some("café.png")
        );
        for html in [
            r#"<img src="%2e%2e%2fa.png">"#,
            r#"<img src="x.png" width="100">"#,
            "<b>unclosed",
        ] {
            assert!(parse(html).is_none(), "{html}");
        }
    }

    #[test]
    fn parses_expanded_html_tags_and_text_with_image() {
        let face = parse(
            r#"<h2>Title</h2><p>Hello <code>world</code> and H<sub>2</sub>O + x<sup>2</sup></p><ul><li>One</li><li>Two</li></ul><ol><li>First</li><li>Second</li></ol><hr><blockquote>Quote</blockquote><pre>  keep  spaces</pre><img src="pic.webp">"#,
        )
        .unwrap();
        assert_eq!(face.image.as_deref(), Some("pic.webp"));
        assert!(face.text.contains("Title\n"));
        assert!(face.text.contains("Hello world"));
        assert!(face.text.contains("• One\n• Two\n"));
        assert!(face.text.contains("1. First\n2. Second\n"));
        assert!(face.text.contains("────────\n"));
        assert!(face.text.contains("Quote\n"));
        assert!(face.text.contains("  keep  spaces"));
        assert!(face.spans.iter().any(|s| s.attrs.heading() && s.attrs.bold()));
        assert!(face.spans.iter().any(|s| s.attrs.code()));
        assert!(face.spans.iter().any(|s| s.attrs.sub()));
        assert!(face.spans.iter().any(|s| s.attrs.sup()));
        assert!(face.spans.iter().any(|s| s.attrs.quote()));
    }

    #[test]
    fn parses_rgb_hex_spacing_and_custom_cloze_css() {
        let style = parse_style(
            ".card { color: #f0a; background-color: #123; margin: 12px; padding: 8px 16px; } .cloze { color: #abc; font-weight: bold; } .nightMode .cloze { color: #def; }",
            "",
            "",
        )
        .unwrap();
        assert_eq!(style.text_color, Some(0xff00aa));
        assert_eq!(style.background, Some(0x112233));
        assert_eq!(style.margin, Some(12.));
        assert_eq!(style.padding, Some(8.));
        assert_eq!(style.cloze_color, Some(0xaabbcc));
        assert_eq!(style.night_cloze_color, Some(0xddeeff));
    }
}
