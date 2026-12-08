// Adapted from Zed Industries’ GPUI 0.2.2 input example, Apache-2.0.
use crate::theme::Palette;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, Hsla, KeyBinding, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    ScrollHandle, SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window,
    WrappedLine, actions, div, fill, point, prelude::*, px, relative, rgb, size,
};
use unicode_segmentation::*;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        DeleteToBeginningOfLine,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectToBeginningOfLine,
        SelectToEndOfLine,
        SelectAll,
        Home,
        End,
        MoveToBeginning,
        MoveToEnd,
        Enter,
        Escape,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
    ]
);

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Vec<WrappedLine>,
    last_line_height: Pixels,
    last_visual_lines: usize,
    last_bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    scroll_handle: ScrollHandle,
    scroll_to_caret: bool,
    is_selecting: bool,
    secret: bool,
    multiline: bool,
    selection_color: Option<Hsla>,
    on_escape: Option<Box<dyn Fn(&mut Window, &mut App) + 'static>>,
}

impl TextInput {
    pub fn new(
        value: String,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: value.into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: Vec::new(),
            last_line_height: px(23.),
            last_visual_lines: 1,
            last_bounds: None,
            scroll_x: px(0.),
            scroll_handle: ScrollHandle::new(),
            scroll_to_caret: false,
            is_selecting: false,
            secret: false,
            multiline: false,
            selection_color: None,
            on_escape: None,
        }
    }

    pub fn multiline(
        value: String,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        let mut field = Self::new(normalized, placeholder, cx);
        field.multiline = true;
        field
    }

    pub fn secure(placeholder: &'static str, cx: &mut Context<Self>) -> Self {
        let mut field = Self::new(String::new(), placeholder, cx);
        field.secret = true;
        field
    }

    /// Sets an optional custom selection highlight color; `None` uses `Palette::selection_bg()`.
    #[allow(dead_code)]
    pub fn set_selection_color(&mut self, color: Option<Hsla>) {
        self.selection_color = color;
    }

    /// Registers a callback invoked when `Escape` is pressed while this input is focused.
    #[allow(dead_code)]
    pub fn set_on_escape(&mut self, callback: impl Fn(&mut Window, &mut App) + 'static) {
        self.on_escape = Some(Box::new(callback));
    }

    pub fn value(&self) -> String {
        self.content.to_string()
    }

    pub fn focus(&self, window: &mut Window) {
        self.focus_handle.focus(window);
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        let value = if self.multiline {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value
        };
        let end = value.len();
        self.content = value.into();
        self.marked_range = None;
        self.move_to(end, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.multiline {
            self.line_start_at(self.cursor_offset())
        } else {
            0
        };
        self.move_to(target, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.multiline {
            self.line_end_at(self.cursor_offset())
        } else {
            self.content.len()
        };
        self.move_to(target, cx);
    }

    fn move_to_beginning(&mut self, _: &MoveToBeginning, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn move_to_end(&mut self, _: &MoveToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_word_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_word_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_word_boundary(self.cursor_offset()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_word_boundary(self.cursor_offset()), cx);
    }

    fn select_to_beginning_of_line(
        &mut self,
        _: &SelectToBeginningOfLine,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = if self.multiline {
            self.line_start_at(self.cursor_offset())
        } else {
            0
        };
        self.select_to(target, cx);
    }

    fn select_to_end_of_line(
        &mut self,
        _: &SelectToEndOfLine,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = if self.multiline {
            self.line_end_at(self.cursor_offset())
        } else {
            self.content.len()
        };
        self.select_to(target, cx);
    }

    fn vertical_target(&self, delta_lines: f32) -> Option<usize> {
        let pos = self.position_for_offset(self.cursor_offset())?;
        if delta_lines < 0.0 {
            if pos.y >= self.last_line_height {
                Some(self.offset_for_local_point(point(
                    pos.x,
                    pos.y - self.last_line_height * 0.5,
                )))
            } else {
                Some(0)
            }
        } else {
            let total_h = self.total_layout_height();
            if pos.y + self.last_line_height < total_h {
                Some(self.offset_for_local_point(point(
                    pos.x,
                    pos.y + self.last_line_height * 1.5,
                )))
            } else {
                Some(self.content.len())
            }
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.propagate();
            return;
        }
        if let Some(target) = self.vertical_target(-1.0) {
            self.move_to(target, cx);
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.propagate();
            return;
        }
        if let Some(target) = self.vertical_target(1.0) {
            self.move_to(target, cx);
        }
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            self.select_to(0, cx);
            return;
        }
        if let Some(target) = self.vertical_target(-1.0) {
            self.select_to(target, cx);
        }
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            self.select_to(self.content.len(), cx);
            return;
        }
        if let Some(target) = self.vertical_target(1.0) {
            self.select_to(target, cx);
        }
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            cx.propagate();
        }
    }

    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(callback) = &self.on_escape {
            callback(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let target = self.previous_word_boundary(self.cursor_offset());
            self.select_to(target, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let target = self.next_word_boundary(self.cursor_offset());
            self.select_to(target, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_to_beginning_of_line(
        &mut self,
        _: &DeleteToBeginningOfLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let target = if self.multiline {
                self.line_start_at(self.cursor_offset())
            } else {
                0
            };
            self.select_to(target, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        let offset = self.index_for_mouse_position(event.position);

        if event.click_count >= 3 {
            let range = self.line_range_at(offset);
            self.selected_range = range;
            self.selection_reversed = false;
            self.scroll_to_caret = true;
            cx.notify();
        } else if event.click_count == 2 {
            let range = self.word_range_at(offset);
            self.selected_range = range;
            self.selection_reversed = false;
            self.scroll_to_caret = true;
            cx.notify();
        } else if event.modifiers.shift {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = if self.multiline {
                text.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                text.replace(['\r', '\n'], " ")
            };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.secret && !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.secret {
            return;
        }
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.scroll_to_caret = true;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn display_offset(&self, content_offset: usize) -> usize {
        let clamped = content_offset.min(self.content.len());
        if self.secret {
            self.content[..clamped].chars().count()
        } else {
            clamped
        }
    }

    fn content_offset_from_display(&self, display_offset: usize) -> usize {
        if self.secret {
            self.content
                .char_indices()
                .nth(display_offset)
                .map(|(i, _)| i)
                .unwrap_or(self.content.len())
        } else {
            self.content
                .floor_char_boundary(display_offset.min(self.content.len()))
        }
    }

    fn total_layout_height(&self) -> Pixels {
        let lines: usize = self
            .last_layout
            .iter()
            .map(|l| l.wrap_boundaries.len() + 1)
            .sum();
        self.last_line_height * lines.max(1) as f32
    }

    fn position_for_offset(&self, content_offset: usize) -> Option<Point<Pixels>> {
        if self.last_layout.is_empty() {
            return None;
        }
        if self.content.is_empty() {
            return Some(point(px(0.), px(0.)));
        }
        let offset = self.display_offset(content_offset);
        let mut byte_start = 0usize;
        let mut y = px(0.);
        for (idx, line) in self.last_layout.iter().enumerate() {
            let line_len = line.text.len();
            let is_last = idx + 1 == self.last_layout.len();
            if offset <= byte_start + line_len || is_last {
                let local_offset = offset.saturating_sub(byte_start).min(line_len);
                if let Some(pos) = line.position_for_index(local_offset, self.last_line_height) {
                    return Some(point(pos.x, y + pos.y));
                }
            }
            byte_start += line_len + 1;
            y += self.last_line_height * (line.wrap_boundaries.len() + 1) as f32;
        }
        None
    }

    fn offset_for_local_point(&self, local_point: Point<Pixels>) -> usize {
        if self.content.is_empty() || self.last_layout.is_empty() {
            return 0;
        }
        let mut byte_start = 0usize;
        let mut y = px(0.);
        for (idx, line) in self.last_layout.iter().enumerate() {
            let h = self.last_line_height * (line.wrap_boundaries.len() + 1) as f32;
            let is_last = idx + 1 == self.last_layout.len();
            if local_point.y < y + h || is_last {
                let rel = point(
                    local_point.x.max(px(0.)),
                    (local_point.y - y).clamp(px(0.), (h - px(1.)).max(px(0.))),
                );
                let local_idx = match line.closest_index_for_position(rel, self.last_line_height) {
                    Ok(i) | Err(i) => i,
                };
                return self.content_offset_from_display(byte_start + local_idx);
            }
            byte_start += line.text.len() + 1;
            y += h;
        }
        self.content.len()
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let Some(bounds) = self.last_bounds.as_ref() else {
            return 0;
        };
        if self.last_layout.is_empty() {
            return 0;
        }
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let scroll_x = if self.multiline { px(0.) } else { self.scroll_x };
        self.offset_for_local_point(point(
            position.x - bounds.left() + scroll_x,
            position.y - bounds.top(),
        ))
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.scroll_to_caret = true;
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn line_start_at(&self, offset: usize) -> usize {
        let clamped = offset.min(self.content.len());
        self.content[..clamped]
            .rfind('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0)
    }

    fn line_end_at(&self, offset: usize) -> usize {
        let clamped = offset.min(self.content.len());
        self.content[clamped..]
            .find('\n')
            .map(|idx| clamped + idx)
            .unwrap_or(self.content.len())
    }

    fn line_range_at(&self, offset: usize) -> Range<usize> {
        self.line_start_at(offset)..self.line_end_at(offset)
    }

    fn word_range_at(&self, offset: usize) -> Range<usize> {
        if self.content.is_empty() {
            return 0..0;
        }
        if self.secret {
            return 0..self.content.len();
        }
        let clamped = offset.min(self.content.len());
        let mut last = 0..0;
        for (start, word) in self.content.split_word_bound_indices() {
            let end = start + word.len();
            last = start..end;
            if clamped >= start && clamped < end {
                return start..end;
            }
        }
        last
    }

    fn previous_word_boundary(&self, offset: usize) -> usize {
        if self.secret {
            return 0;
        }
        let clamped = offset.min(self.content.len());
        let mut candidate = 0;
        for (start, word) in self.content.split_word_bound_indices() {
            if start >= clamped {
                break;
            }
            if word.chars().any(|c| !c.is_whitespace()) {
                candidate = start;
            }
        }
        candidate
    }

    fn next_word_boundary(&self, offset: usize) -> usize {
        if self.secret {
            return self.content.len();
        }
        let clamped = offset.min(self.content.len());
        for (start, word) in self.content.split_word_bound_indices() {
            let end = start + word.len();
            if end > clamped && word.chars().any(|c| !c.is_whitespace()) {
                return end;
            }
        }
        self.content.len()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let normalized;
        let insert = if self.multiline && new_text.contains('\r') {
            normalized = new_text.replace("\r\n", "\n").replace('\r', "\n");
            normalized.as_str()
        } else {
            new_text
        };

        self.content =
            (self.content[0..range.start].to_owned() + insert + &self.content[range.end..])
                .into();
        self.selected_range = range.start + insert.len()..range.start + insert.len();
        self.marked_range.take();
        self.scroll_to_caret = true;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let normalized;
        let insert = if self.multiline && new_text.contains('\r') {
            normalized = new_text.replace("\r\n", "\n").replace('\r', "\n");
            normalized.as_str()
        } else {
            new_text
        };

        self.content =
            (self.content[0..range.start].to_owned() + insert + &self.content[range.end..])
                .into();
        if !insert.is_empty() {
            self.marked_range = Some(range.start..range.start + insert.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .map(|new_range| new_range.start + range.start..new_range.end + range.end)
            .unwrap_or_else(|| range.start + insert.len()..range.start + insert.len());
        self.scroll_to_caret = true;

        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.last_layout.is_empty() {
            return None;
        }
        let scroll_x = if self.multiline { px(0.) } else { self.scroll_x };
        let range = self.range_from_utf16(&range_utf16);
        let start = self.position_for_offset(range.start)?;
        let end = self.position_for_offset(range.end)?;
        Some(Bounds::from_corners(
            point(bounds.left() - scroll_x + start.x, bounds.top() + start.y),
            point(
                bounds.left() - scroll_x + end.x,
                bounds.top() + end.y + self.last_line_height,
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let mut line_point = self.last_bounds?.localize(&point)?;
        if self.last_layout.is_empty() {
            return None;
        }
        if self.content.is_empty() {
            return Some(0);
        }
        if !self.multiline {
            line_point.x += self.scroll_x;
        }
        let utf8_index = self.offset_for_local_point(line_point);
        Some(self.offset_to_utf16(utf8_index))
    }
}

fn layout_position(
    lines: &[WrappedLine],
    line_height: Pixels,
    display_offset: usize,
) -> Option<Point<Pixels>> {
    let mut byte_start = 0usize;
    let mut y = px(0.);
    for (idx, line) in lines.iter().enumerate() {
        let line_len = line.text.len();
        let is_last = idx + 1 == lines.len();
        if display_offset <= byte_start + line_len || is_last {
            let local_offset = display_offset.saturating_sub(byte_start).min(line_len);
            if let Some(pos) = line.position_for_index(local_offset, line_height) {
                return Some(point(pos.x, y + pos.y));
            }
        }
        byte_start += line_len + 1;
        y += line_height * (line.wrap_boundaries.len() + 1) as f32;
    }
    None
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    lines: Vec<WrappedLine>,
    line_height: Pixels,
    visual_lines: usize,
    scroll_x: Pixels,
    cursor_y: Option<Pixels>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let line_count = if input.multiline {
            input
                .last_visual_lines
                .max(input.content.split('\n').count())
                .max(3)
        } else {
            1
        };
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (window.line_height() * line_count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor = input.display_offset(input.cursor_offset());
        let sel_start = input.display_offset(selected_range.start);
        let sel_end = input.display_offset(selected_range.end);
        let style = window.text_style();
        let line_height = window.line_height();

        let (display_text, text_color) = if content.is_empty() {
            (
                input.placeholder.clone(),
                rgb(cx.global::<Palette>().subdued).into(),
            )
        } else if input.secret {
            ("*".repeat(content.chars().count()).into(), style.color)
        } else if !input.multiline && content.contains(['\n', '\r']) {
            (content.replace(['\n', '\r'], " ").into(), style.color)
        } else {
            (content.clone(), style.color)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if !content.is_empty()
            && let Some(marked_range) = input.marked_range.as_ref()
        {
            let m_start = input.display_offset(marked_range.start);
            let m_end = input.display_offset(marked_range.end);
            vec![
                TextRun {
                    len: m_start,
                    ..run.clone()
                },
                TextRun {
                    len: m_end.saturating_sub(m_start),
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len().saturating_sub(m_end),
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let wrap_width = input.multiline.then(|| bounds.size.width.max(px(40.)));
        let lines: Vec<WrappedLine> = window
            .text_system()
            .shape_text(display_text, font_size, &runs, wrap_width, None)
            .map(|s| s.into_vec())
            .unwrap_or_default();
        let visual_lines = lines
            .iter()
            .map(|l| l.wrap_boundaries.len() + 1)
            .sum::<usize>()
            .max(1);

        let palette = *cx.global::<Palette>();
        let selection_color = input.selection_color.unwrap_or_else(|| palette.selection_bg());
        let cursor_pos = if content.is_empty() {
            point(px(0.), px(0.))
        } else {
            layout_position(&lines, line_height, cursor).unwrap_or_default()
        };

        let scroll_x = if input.multiline {
            px(0.)
        } else {
            let mut sx = input.scroll_x;
            let visible_w = bounds.size.width.max(px(1.));
            let line_w = lines
                .first()
                .map(|l| l.unwrapped_layout.width)
                .unwrap_or(px(0.));
            if input.scroll_to_caret {
                if cursor_pos.x - sx > visible_w - px(4.) {
                    sx = (cursor_pos.x - visible_w + px(4.)).max(px(0.));
                } else if cursor_pos.x - sx < px(0.) {
                    sx = cursor_pos.x.max(px(0.));
                }
            }
            let max_scroll = (line_w - visible_w + px(4.)).max(px(0.));
            sx.clamp(px(0.), max_scroll)
        };

        let (selections, cursor) = if selected_range.is_empty() {
            (
                Vec::new(),
                Some(fill(
                    Bounds::new(
                        point(
                            bounds.left() - scroll_x + cursor_pos.x,
                            bounds.top() + cursor_pos.y,
                        ),
                        size(px(2.), line_height),
                    ),
                    rgb(palette.accent),
                )),
            )
        } else {
            let mut selections = Vec::new();
            let mut byte_start = 0usize;
            let mut y = bounds.top();
            for line in &lines {
                let line_len = line.text.len();
                let mut sub_start = 0usize;
                for wrap_ix in 0..=line.wrap_boundaries.len() {
                    let sub_end = if let Some(b) = line.wrap_boundaries.get(wrap_ix) {
                        line.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index
                    } else {
                        line_len
                    };
                    let global_start = byte_start + sub_start;
                    let global_end = byte_start + sub_end;
                    if sel_start < global_end && sel_end > global_start {
                        let local_s = sel_start.clamp(global_start, global_end) - byte_start;
                        let local_e = sel_end.clamp(global_start, global_end) - byte_start;
                        let sub_origin_x = line.unwrapped_layout.x_for_index(sub_start);
                        let x1 = line.unwrapped_layout.x_for_index(local_s) - sub_origin_x;
                        let x2 = line.unwrapped_layout.x_for_index(local_e) - sub_origin_x;
                        selections.push(fill(
                            Bounds::from_corners(
                                point(bounds.left() - scroll_x + x1, y),
                                point(bounds.left() - scroll_x + x2, y + line_height),
                            ),
                            selection_color,
                        ));
                    }
                    sub_start = sub_end;
                    y += line_height;
                }
                byte_start += line_len + 1;
            }
            (selections, None)
        };
        PrepaintState {
            lines,
            line_height,
            visual_lines,
            scroll_x,
            cursor_y: Some(cursor_pos.y),
            cursor,
            selections,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        let scroll_x = prepaint.scroll_x;
        let line_height = prepaint.line_height;
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for selection in prepaint.selections.drain(..) {
                window.paint_quad(selection);
            }
            let mut y = bounds.origin.y;
            for line in &prepaint.lines {
                let _ = line.paint(
                    point(bounds.origin.x - scroll_x, y),
                    line_height,
                    TextAlign::Left,
                    Some(bounds),
                    window,
                    cx,
                );
                y += line_height * (line.wrap_boundaries.len() + 1) as f32;
            }

            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });

        let lines = std::mem::take(&mut prepaint.lines);
        let visual_lines = prepaint.visual_lines;
        let cursor_y = prepaint.cursor_y;
        self.input.update(cx, |input, _cx| {
            input.last_layout = lines;
            input.last_line_height = line_height;
            input.last_visual_lines = visual_lines;
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
            if input.multiline && input.scroll_to_caret {
                if let Some(cy) = cursor_y {
                    let viewport_h = input.scroll_handle.bounds().size.height;
                    if viewport_h > px(0.) {
                        let mut offset = input.scroll_handle.offset();
                        let top = -offset.y;
                        let bottom = top + viewport_h;
                        if cy < top {
                            offset.y = -cy;
                            input.scroll_handle.set_offset(offset);
                        } else if cy + line_height > bottom && viewport_h > line_height {
                            offset.y = -(cy + line_height - viewport_h);
                            input.scroll_handle.set_offset(offset);
                        }
                    }
                }
            }
            input.scroll_to_caret = false;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = *cx.global::<Palette>();
        let focused = self.focus_handle.is_focused(window);
        let surface = colors.surface_glass();
        let body = if self.multiline {
            div()
                .id(("text-input-scroll", cx.entity_id().as_u64() as usize))
                .track_scroll(&self.scroll_handle)
                .min_h(px(77.))
                .max_h(px(180.))
                .w_full()
                .overflow_y_scroll()
                .px(px(8.))
                .py(px(5.))
                .bg(surface)
                .child(TextElement { input: cx.entity() })
                .into_any_element()
        } else {
            div()
                .h(px(31.))
                .w_full()
                .px(px(8.))
                .py(px(4.))
                .bg(surface)
                .child(TextElement { input: cx.entity() })
                .into_any_element()
        };
        div()
            .overflow_hidden()
            .border_1()
            .border_color(if focused {
                rgb(colors.accent).into()
            } else {
                colors.hairline()
            })
            .rounded(px(if self.multiline { 10. } else { 8. }))
            .text_color(rgb(colors.text))
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::delete_to_beginning_of_line))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_to_beginning_of_line))
            .on_action(cx.listener(Self::select_to_end_of_line))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::move_to_beginning))
            .on_action(cx.listener(Self::move_to_end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .bg(surface)
            .line_height(px(23.))
            .text_size(px(13.))
            .child(body)
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("alt-backspace", DeleteWordLeft, Some("TextInput")),
        KeyBinding::new("alt-delete", DeleteWordRight, Some("TextInput")),
        KeyBinding::new("cmd-backspace", DeleteToBeginningOfLine, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("up", Up, Some("TextInput")),
        KeyBinding::new("down", Down, Some("TextInput")),
        KeyBinding::new("alt-left", WordLeft, Some("TextInput")),
        KeyBinding::new("alt-right", WordRight, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("shift-up", SelectUp, Some("TextInput")),
        KeyBinding::new("shift-down", SelectDown, Some("TextInput")),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some("TextInput")),
        KeyBinding::new("shift-home", SelectToBeginningOfLine, Some("TextInput")),
        KeyBinding::new("cmd-shift-left", SelectToBeginningOfLine, Some("TextInput")),
        KeyBinding::new("shift-end", SelectToEndOfLine, Some("TextInput")),
        KeyBinding::new("cmd-shift-right", SelectToEndOfLine, Some("TextInput")),
        KeyBinding::new("cmd-a", SelectAll, Some("TextInput")),
        KeyBinding::new("cmd-v", Paste, Some("TextInput")),
        KeyBinding::new("cmd-c", Copy, Some("TextInput")),
        KeyBinding::new("cmd-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("cmd-left", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("cmd-right", End, Some("TextInput")),
        KeyBinding::new("cmd-up", MoveToBeginning, Some("TextInput")),
        KeyBinding::new("cmd-down", MoveToEnd, Some("TextInput")),
        KeyBinding::new("enter", Enter, Some("TextInput")),
        KeyBinding::new("escape", Escape, Some("TextInput")),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("TextInput")),
    ]);
}
