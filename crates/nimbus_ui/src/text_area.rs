// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::{Cell, Ref, RefCell};
use std::ops::Range;

use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, TextSelection, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::scroll::ScrollState;
use crate::text_editor::{CARET_WIDTH, LineStyle, TextEdit, TextEditor, index_at_x, text_width};


const PADDING: f32 = 10.0;
const SCROLLBAR: f32 = 10.0;


/// A text field of many lines, wrapped to its width.
pub struct TextArea {
	pub editor: TextEditor,
	/// Shown while the field is empty.
	pub placeholder: String,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub border_radius: Option<f32>,
	pub on_changed: Option<MethodCallback>,

	scroll: ScrollState,
	lines: RefCell<Lines>,
	/// The x that Up and Down keep.
	column: Option<f32>,
	last_bounds: Cell<Rect<f32>>,
	is_dragging: bool,
}

#[derive(Default)]
struct Lines {
	of: Option<(u64, f32, Option<FontId>, f32)>,
	ranges: Vec<Range<usize>>,
}

impl Default for TextArea {
	fn default() -> Self {
		let mut editor = TextEditor::default();
		editor.multiline = true;
		Self {
			editor,
			placeholder: String::new(),
			font: None,
			font_size: 15.0,
			border_radius: None,
			on_changed: None,
			scroll: ScrollState::new(),
			lines: RefCell::default(),
			column: None,
			last_bounds: Cell::new(Rect::ZERO),
			is_dragging: false,
		}
	}
}

impl TextArea {
	pub fn builder() -> TextAreaBuilder {
		TextAreaBuilder::new()
	}

	pub fn text(&self) -> &str {
		self.editor.text()
	}

	pub fn set_text(&mut self, text: impl Into<String>) {
		self.editor.set_text(text);
		self.column = None;
	}

	/// Whether the last line is in view.
	pub fn is_at_end(&self) -> bool {
		self.scroll.target_offset() >= self.scroll.max_offset() - self.line_height()
	}

	pub fn scroll_to_end(&mut self) {
		self.measure_content();
		self.scroll.snap_to(self.scroll.max_offset());
	}

	fn style(&self) -> LineStyle {
		LineStyle {
			font: self.font,
			font_size: self.font_size,
			mask: None,
		}
	}

	fn line_height(&self) -> f32 {
		self.style().font().measure_text("").1
	}

	fn text_rect(bounds: Rect<f32>) -> Rect<f32> {
		Rect::new(
			bounds.x() + PADDING,
			bounds.y() + PADDING,
			(bounds.width() - PADDING * 2.0 - SCROLLBAR).max(1.0),
			(bounds.height() - PADDING * 2.0).max(1.0),
		)
	}

	/// The visual lines; the last one is empty after a line break.
	fn lines(&self) -> Ref<'_, [Range<usize>]> {
		let width = Self::text_rect(self.last_bounds.get()).width();
		let of = Some((self.editor.revision(), width, self.font, self.font_size));
		if self.lines.borrow().of != of {
			let ranges = wrap(self.text(), self.style().font(), width);
			*self.lines.borrow_mut() = Lines { of, ranges };
		}
		Ref::map(self.lines.borrow(), |lines| lines.ranges.as_slice())
	}

	fn line_of(&self, position: usize) -> usize {
		self.lines().partition_point(|line| line.start <= position).saturating_sub(1)
	}

	fn x_of(&self, position: usize) -> f32 {
		let start = self.lines()[self.line_of(position)].start;
		text_width(&self.text()[start..position], self.style().font())
	}

	fn caret_rect(&self, position: usize) -> Rect<f32> {
		let (area, height) = (Self::text_rect(self.last_bounds.get()), self.line_height());
		let x = area.x() + self.x_of(position).min(area.width() - CARET_WIDTH);
		Rect::new(x, area.y() + self.line_of(position) as f32 * height - self.scroll.offset, CARET_WIDTH, height)
	}

	fn position_in_line(&self, line: usize, x: f32) -> usize {
		let range = self.lines()[line].clone();
		let text = self.text()[range.clone()].trim_end_matches('\n');
		// The end of a wrapped line is the start of the next one.
		let wrapped = range.end < self.text().len() && text.len() == range.len();
		let mut index = index_at_x(text, self.style().font(), x);
		if wrapped && index == text.len() {
			index = text.char_indices().next_back().map_or(0, |(i, _)| i);
		}
		range.start + index
	}

	fn position_at(&self, point: Vec2<f32>) -> usize {
		let area = Self::text_rect(self.last_bounds.get());
		let line = ((point.y - area.y() + self.scroll.offset) / self.line_height()).max(0.0) as usize;
		self.position_in_line(line.min(self.lines().len() - 1), point.x - area.x())
	}

	fn move_by_lines(&mut self, lines: isize, select: bool) {
		let line = self.line_of(self.editor.cursor());
		let last = self.lines().len() - 1;
		let x = self.column.unwrap_or_else(|| self.x_of(self.editor.cursor()));
		let to = match line.checked_add_signed(lines) {
			None => 0,
			Some(to) if to > last && line == last => self.text().len(),
			Some(to) => self.position_in_line(to.min(last), x),
		};
		self.editor.move_to(to, select);
		self.column = Some(x);
	}

	fn handle_line_key(&mut self, ctx: &EventCtx, key_name: &str) -> bool {
		let modifiers = ctx.modifiers();
		if modifiers.blocks_text() {
			return false;
		}
		let page = (Self::text_rect(self.last_bounds.get()).height() / self.line_height()).max(1.0) as isize;
		let line = self.line_of(self.editor.cursor());
		match key_name {
			"ArrowUp" => self.move_by_lines(-1, modifiers.shift),
			"ArrowDown" => self.move_by_lines(1, modifiers.shift),
			"PageUp" => self.move_by_lines(-page, modifiers.shift),
			"PageDown" => self.move_by_lines(page, modifiers.shift),
			"Home" => {
				let start = self.lines()[line].start;
				self.editor.move_to(start, modifiers.shift);
			}
			"End" => {
				let end = self.position_in_line(line, f32::INFINITY);
				self.editor.move_to(end, modifiers.shift);
			}
			_ => return false,
		}
		true
	}

	fn measure_content(&mut self) {
		let height = self.lines().len() as f32 * self.line_height();
		self.scroll.update(height, Self::text_rect(self.last_bounds.get()).height());
	}

	fn show_caret(&mut self) {
		self.measure_content();
		let top = self.line_of(self.editor.cursor()) as f32 * self.line_height();
		self.scroll.show(top, top + self.line_height());
	}
}

/// Breaks after the last space that fits, or inside a word that is longer than the line.
fn wrap(text: &str, font: Font, width: f32) -> Vec<Range<usize>> {
	let mut lines = Vec::new();
	let (mut start, mut x, mut word) = (0, 0.0, None);
	let mut buffer = [0; 4];
	for (i, c) in text.char_indices() {
		let end = i + c.len_utf8();
		if c == '\n' {
			lines.push(start..end);
			(start, x, word) = (end, 0.0, None);
			continue;
		}
		let advance = text_width(c.encode_utf8(&mut buffer), font);
		if x + advance > width && i > start && !c.is_whitespace() {
			let at = word.unwrap_or(i);
			lines.push(start..at);
			x = text_width(&text[at..i], font);
			(start, word) = (at, None);
		}
		x += advance;
		if c.is_whitespace() {
			word = Some(end);
		}
	}
	lines.push(start..text.len());
	lines
}

impl Widget for TextArea {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let or = |max: f32, size: f32| if max.is_finite() { max } else { size };
		let size = constraints.constrain(Vec2::new(or(constraints.max_width, 320.0), or(constraints.max_height, 140.0)));
		let bounds = self.last_bounds.get();
		self.last_bounds.set(Rect::new(bounds.x(), bounds.y(), size.x, size.y));
		self.measure_content();
		self.scroll.sync();
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;
		let border = if ctx.focused || ctx.hovered {
			monet[MonetRole::Primary]
		} else {
			monet[MonetRole::PrimaryOutline]
		};
		let radius = self.border_radius.unwrap_or(ctx.theme.radius.small);
		canvas.draw(
			RectShape::new(ctx.bounds, Color::TRANSPARENT)
				.border(border, ctx.theme.stroke.thick)
				.radius(radius),
		);

		let area = Self::text_rect(ctx.bounds);
		let style = self.style();
		canvas.push_clip(area);
		if self.text().is_empty() && !self.placeholder.is_empty() {
			let mut color = monet[MonetRole::OnSurfaceVariant];
			color.a *= 0.7;
			canvas.draw(TextShape::new(&self.placeholder, style.font(), self.font_size, area.min, color));
		}

		let height = self.line_height();
		let selection = self.editor.selection();
		let first = (self.scroll.offset / height) as usize;
		let count = (area.height() / height) as usize + 2;
		for (i, line) in self.lines().iter().enumerate().skip(first).take(count) {
			let y = area.y() + i as f32 * height - self.scroll.offset;
			let text = self.text()[line.clone()].trim_end_matches('\n');
			let (from, to) = (selection.start.max(line.start), selection.end.min(line.end));
			if ctx.focused && from < to {
				let x_at = |position: usize| text_width(&text[..(position - line.start).min(text.len())], style.font());
				let break_width = if to - line.start > text.len() { height * 0.25 } else { 0.0 };
				let rect = Rect::new(area.x() + x_at(from), y, x_at(to) - x_at(from) + break_width, height);
				canvas.draw(RectShape::new(rect, monet[MonetRole::PrimaryContainer]));
			}
			let mut x = area.x();
			for part in text.split_inclusive('\t') {
				let shown = part.trim_end_matches('\t');
				canvas.draw(TextShape::new(
					shown,
					style.font(),
					self.font_size,
					Vec2::new(x, y),
					monet[MonetRole::OnSurface],
				));
				x += text_width(part, style.font());
			}
		}
		if ctx.focused && self.editor.caret_visible(ctx) {
			let caret = self.editor.cursor();
			canvas.draw(RectShape::new(self.caret_rect(caret), monet[MonetRole::Primary]));
		}
		canvas.pop_clip();

		self.scroll.draw(canvas, ctx.bounds, true, ctx.theme);
		if self.scroll.is_animating() {
			ctx.request_layout();
			ctx.request_redraw();
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		self.last_bounds.set(ctx.bounds());
		if !self.is_dragging && self.scroll.handle_event(ctx, event, self.last_bounds.get(), true) == EventResponse::Handled {
			return EventResponse::Handled;
		}
		let touched = self.editor.touch_point(ctx, event).map(|at| self.position_at(at));
		if self.editor.handle_touch(ctx, event, touched, true) {
			self.is_dragging = false;
			self.column = None;
			if !matches!(event, InputEvent::PointerButton { state: ButtonState::Pressed, .. }) {
				self.show_caret();
				ctx.request_layout();
			}
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				self.is_dragging = ctx.click_count() == 1;
				self.column = None;
				self
					.editor
					.press(self.position_at(*position), ctx.click_count(), ctx.modifiers().shift);
			}

			InputEvent::PointerMoved { position } if self.is_dragging => {
				self.editor.move_to(self.position_at(*position), true);
				self.show_caret();
				ctx.request_layout();
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			}
			| InputEvent::PointerCancel
			| InputEvent::FocusLost => self.is_dragging = false,

			InputEvent::Click { .. } | InputEvent::FocusGained => {}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				if !self.handle_line_key(ctx, key_name) {
					match self.editor.handle_key(ctx, key_name, text.as_deref(), |_, _| true) {
						TextEdit::Ignored => return EventResponse::Ignored,
						TextEdit::Moved => {}
						TextEdit::Changed => {
							if let Some(cb) = &mut self.on_changed {
								cb.call1(self.editor.text().to_string());
							}
						}
					}
					self.column = None;
				}
				self.show_caret();
				ctx.request_layout();
			}

			InputEvent::PenGesture(gesture) => {
				let ends = gesture.ends().map(|at| self.position_at(at));
				if self.editor.pen_gesture(gesture, ends) == TextEdit::Changed
					&& let Some(cb) = &mut self.on_changed
				{
					cb.call1(self.editor.text().to_string());
				}
				self.column = None;
				self.show_caret();
				ctx.request_layout();
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } => self.editor.set_ime_selection(*start_utf16, *end_utf16),

			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn cursor(&self) -> Cursor {
		Cursor::Text
	}

	fn takes_handwriting(&self) -> bool {
		true
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let area = Self::text_rect(self.last_bounds.get());
		Some(self.editor.text_selection(area, false, |position| self.caret_rect(position)))
	}

	fn ime_state(&self) -> Option<ImeState> {
		Some(self.editor.ime_state(ImeInputType::Text))
	}

	fn set_property(&mut self, name: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match name {
			"text" => self.set_text(value.expect_str()?),
			"placeholder" => self.placeholder = value.expect_str()?.to_string(),
			"read_only" => self.editor.read_only = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?,
			"border_radius" => self.border_radius = Some(value.expect_f32()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_changed"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let known = self.is_method(method_name);
		if known {
			self.on_changed = Some(callback);
		}
		known
	}
}


#[derive(Default)]
pub struct TextAreaBuilder {
	inner: TextArea,
}

impl TextAreaBuilder {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn text(mut self, text: impl Into<String>) -> Self {
		self.inner.set_text(text);
		self
	}

	pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
		self.inner.placeholder = placeholder.into();
		self
	}

	pub fn read_only(mut self, read_only: bool) -> Self {
		self.inner.editor.read_only = read_only;
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size;
		self
	}

	pub fn border_radius(mut self, radius: f32) -> Self {
		self.inner.border_radius = Some(radius);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> TextArea {
		self.inner
	}
}

impl From<TextAreaBuilder> for TextArea {
	fn from(builder: TextAreaBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn wraps_after_spaces_and_inside_long_words() {
		let width = text_width("aaaa ", Font::of(None, 15.0));
		let lines = |text: &str| {
			wrap(text, Font::of(None, 15.0), width)
				.into_iter()
				.map(|r| text[r].to_string())
				.collect::<Vec<_>>()
		};
		assert_eq!(lines("aa aa aa"), ["aa aa ", "aa"]);
		assert_eq!(lines("aaaaaaa").concat(), "aaaaaaa");
		assert_eq!(lines("aaaaaaa").len(), 2);
		assert_eq!(lines("a\n"), ["a\n", ""]);
		assert_eq!(lines(""), [""]);
	}
}
