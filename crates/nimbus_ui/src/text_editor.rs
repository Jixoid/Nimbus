// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

use nimbus_core::{DrawCtx, EventCtx, ImeInputType, ImeState, utf16_to_utf8_offset, utf8_to_utf16_offset};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, FontManager, RectShape, TextShape};
use nimbus_theme::MonetRole;


pub(crate) const CARET_WIDTH: f32 = 1.5;
const UNDO_LIMIT: usize = 200;
const TAB_SPACES: f32 = 4.0;
const CARET_BLINK: Duration = Duration::from_millis(530);
/// An idle caret stops blinking, so that the window can sleep.
const CARET_BLINKS: u32 = 20;


/// How a [`TextEditor`] shows its text in one line.
#[derive(Copy, Clone, Debug)]
pub struct LineStyle {
	pub font: Option<FontId>,
	pub font_size: f32,
	/// Drawn in place of every character.
	pub mask: Option<char>,
}

impl LineStyle {
	pub fn font(&self) -> Font<'static> {
		let face = FontManager::default_font();
		match self.font {
			Some(id) => Font::with_id(id, face, self.font_size),
			None => Font::new(face, self.font_size),
		}
	}
}

/// What a key or a paste did to a [`TextEditor`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextEdit {
	Ignored,
	Moved,
	Changed,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum EditKind {
	Insert,
	Delete,
	Other,
}

#[derive(Clone, Debug)]
struct Snapshot {
	text: String,
	cursor: usize,
	anchor: Option<usize>,
}

/// The text, the caret, the selection and the history behind every widget with a text field.
#[derive(Clone, Debug)]
pub struct TextEditor {
	text: String,
	cursor: usize,
	anchor: Option<usize>,
	/// Enter and pasted line breaks insert a line.
	pub multiline: bool,
	/// Text can be selected and copied only.
	pub read_only: bool,
	undo: Vec<Snapshot>,
	redo: Vec<Snapshot>,
	last_edit: Option<(EditKind, usize)>,
	revision: u64,
	caret_since: Cell<Instant>,
}

impl Default for TextEditor {
	fn default() -> Self {
		Self {
			text: String::new(),
			cursor: 0,
			anchor: None,
			multiline: false,
			read_only: false,
			undo: Vec::new(),
			redo: Vec::new(),
			last_edit: None,
			revision: 0,
			caret_since: Cell::new(Instant::now()),
		}
	}
}

impl TextEditor {
	pub fn new(text: impl Into<String>) -> Self {
		let text = text.into();
		Self {
			cursor: text.len(),
			text,
			..Self::default()
		}
	}

	pub fn text(&self) -> &str {
		&self.text
	}

	/// Replaces the text from outside; there is nothing to undo afterwards.
	pub fn set_text(&mut self, text: impl Into<String>) {
		let text = text.into();
		if text == self.text {
			return;
		}
		self.text = text;
		self.cursor = floor_boundary(&self.text, self.cursor);
		self.anchor = None;
		self.undo.clear();
		self.redo.clear();
		self.last_edit = None;
		self.revision += 1;
	}

	/// Changes with every change of the text.
	pub fn revision(&self) -> u64 {
		self.revision
	}

	pub fn cursor(&self) -> usize {
		self.cursor
	}

	/// The selected bytes; empty at the caret if nothing is selected.
	pub fn selection(&self) -> Range<usize> {
		let anchor = self.anchor.unwrap_or(self.cursor);
		anchor.min(self.cursor)..anchor.max(self.cursor)
	}

	pub fn selected_text(&self) -> &str {
		&self.text[self.selection()]
	}

	pub fn has_selection(&self) -> bool {
		!self.selection().is_empty()
	}

	pub fn select_all(&mut self) {
		self.anchor = Some(0);
		self.cursor = self.text.len();
		self.touch();
	}

	pub fn clear_selection(&mut self) {
		self.anchor = None;
	}

	pub fn move_to(&mut self, position: usize, select: bool) {
		self.anchor = select.then(|| self.anchor.unwrap_or(self.cursor));
		self.cursor = floor_boundary(&self.text, position);
		self.last_edit = None;
		self.touch();
	}

	/// A press at `position`: a double click selects the word, a triple click the line.
	pub fn press(&mut self, position: usize, clicks: u32, select: bool) {
		match clicks {
			2 => {
				self.move_to(self.word_start(position), false);
				self.move_to(self.word_end(position), true);
			}
			3 => {
				self.move_to(self.line_start(position), false);
				self.move_to(self.line_end(position), true);
			}
			_ => self.move_to(position, select),
		}
	}

	/// Replaces the selection. Typed text joins the last undo step.
	pub fn insert(&mut self, text: &str) -> bool {
		let kind = if text.chars().nth(1).is_none() && !text.chars().any(char::is_whitespace) {
			EditKind::Insert
		} else {
			EditKind::Other
		};
		self.replace(self.selection(), text, kind)
	}

	fn replace(&mut self, range: Range<usize>, text: &str, kind: EditKind) -> bool {
		if self.read_only || (range.is_empty() && text.is_empty()) {
			return false;
		}
		let joins = kind != EditKind::Other && self.last_edit == Some((kind, self.cursor)) && !self.has_selection();
		if !joins {
			self.undo.push(self.snapshot());
			if self.undo.len() > UNDO_LIMIT {
				self.undo.remove(0);
			}
		}
		self.redo.clear();
		self.cursor = range.start + text.len();
		self.anchor = None;
		self.text.replace_range(range, text);
		self.last_edit = Some((kind, self.cursor));
		self.changed();
		true
	}

	pub fn undo(&mut self) -> bool {
		let Some(last) = self.undo.pop() else { return false };
		self.redo.push(self.snapshot());
		self.restore(last);
		true
	}

	pub fn redo(&mut self) -> bool {
		let Some(next) = self.redo.pop() else { return false };
		self.undo.push(self.snapshot());
		self.restore(next);
		true
	}

	fn snapshot(&self) -> Snapshot {
		Snapshot {
			text: self.text.clone(),
			cursor: self.cursor,
			anchor: self.anchor,
		}
	}

	fn restore(&mut self, snapshot: Snapshot) {
		self.text = snapshot.text;
		self.cursor = snapshot.cursor;
		self.anchor = snapshot.anchor;
		self.last_edit = None;
		self.changed();
	}

	/// Moves, edits, copies and pastes by the keys of the platform. `accept` picks the characters that may be typed or
	/// pasted, given the text before them.
	pub fn handle_key(&mut self, ctx: &EventCtx, key_name: &str, text: Option<&str>, accept: impl Fn(&str, char) -> bool) -> TextEdit {
		let modifiers = ctx.modifiers();
		let shift = modifiers.shift;
		let by_word = modifiers.command();
		if modifiers.command() && !modifiers.alt {
			match key_name.to_lowercase().as_str() {
				"a" => {
					self.select_all();
					return TextEdit::Moved;
				}
				"c" | "insert" => return self.copy(ctx),
				"x" => return self.cut(ctx),
				"v" => return self.paste(ctx, accept),
				"z" if !shift => return self.after(Self::undo),
				"z" | "y" => return self.after(Self::redo),
				_ => {}
			}
		}
		if modifiers.alt && key_name.starts_with("Arrow") {
			return TextEdit::Ignored;
		}
		let selection = self.selection();
		match key_name {
			"ArrowLeft" => {
				let to = match by_word {
					true => self.word_left(self.cursor),
					false if !shift && self.has_selection() => selection.start,
					false => self.previous(self.cursor),
				};
				self.move_to(to, shift);
				TextEdit::Moved
			}
			"ArrowRight" => {
				let to = match by_word {
					true => self.word_right(self.cursor),
					false if !shift && self.has_selection() => selection.end,
					false => self.next(self.cursor),
				};
				self.move_to(to, shift);
				TextEdit::Moved
			}
			"Home" => {
				self.move_to(if by_word { 0 } else { self.line_start(self.cursor) }, shift);
				TextEdit::Moved
			}
			"End" => {
				self.move_to(if by_word { self.text.len() } else { self.line_end(self.cursor) }, shift);
				TextEdit::Moved
			}
			"Insert" if shift => self.paste(ctx, accept),
			"Delete" if shift => self.cut(ctx),
			"Backspace" | "Delete" => {
				let range = match (self.has_selection(), key_name, by_word) {
					(true, ..) => selection,
					(false, "Backspace", true) => self.word_left(self.cursor)..self.cursor,
					(false, "Backspace", false) => self.previous(self.cursor)..self.cursor,
					(false, _, true) => self.cursor..self.word_right(self.cursor),
					(false, _, false) => self.cursor..self.next(self.cursor),
				};
				self.after(|editor| editor.replace(range, "", EditKind::Delete))
			}
			"Tab" => TextEdit::Ignored,
			"Enter" if self.multiline && !modifiers.blocks_text() => self.after(|editor| editor.insert("\n")),
			_ => match text {
				Some(text) if !modifiers.blocks_text() => {
					let typed = self.filter(text, accept);
					if typed.is_empty() {
						return TextEdit::Ignored;
					}
					self.after(|editor| editor.insert(&typed))
				}
				_ => TextEdit::Ignored,
			},
		}
	}

	pub fn copy(&self, ctx: &EventCtx) -> TextEdit {
		if self.has_selection() {
			ctx.set_clipboard_text(self.selected_text());
		}
		TextEdit::Moved
	}

	pub fn cut(&mut self, ctx: &EventCtx) -> TextEdit {
		self.copy(ctx);
		self.after(|editor| editor.has_selection() && editor.insert(""))
	}

	pub fn paste(&mut self, ctx: &EventCtx, accept: impl Fn(&str, char) -> bool) -> TextEdit {
		let pasted = self.filter(&ctx.clipboard_text().unwrap_or_default(), accept);
		self.after(|editor| !pasted.is_empty() && editor.replace(editor.selection(), &pasted, EditKind::Other))
	}

	fn after(&mut self, edit: impl FnOnce(&mut Self) -> bool) -> TextEdit {
		if edit(self) { TextEdit::Changed } else { TextEdit::Moved }
	}

	fn filter(&self, text: &str, accept: impl Fn(&str, char) -> bool) -> String {
		let mut before = self.text[..self.selection().start].to_string();
		let from = before.len();
		let text = text.replace("\r\n", "\n");
		let text = if self.multiline { &text } else { text.trim_end_matches('\n') };
		for c in text.chars() {
			let c = match c {
				'\n' | '\t' if self.multiline => c,
				'\n' | '\t' if text.len() > 1 => ' ',
				c if c.is_control() => continue,
				c => c,
			};
			if accept(&before, c) {
				before.push(c);
			}
		}
		before.split_off(from)
	}

	fn changed(&mut self) {
		self.revision += 1;
		self.touch();
	}

	fn touch(&self) {
		self.caret_since.set(Instant::now());
	}

	fn previous(&self, position: usize) -> usize {
		self.text[..position].char_indices().next_back().map_or(0, |(i, _)| i)
	}

	fn next(&self, position: usize) -> usize {
		self.text[position..].chars().next().map_or(position, |c| position + c.len_utf8())
	}

	fn word_left(&self, position: usize) -> usize {
		let before = self.text[..position].trim_end();
		let class = before.chars().next_back().map(CharClass::of);
		before.trim_end_matches(|c| Some(CharClass::of(c)) == class).len()
	}

	fn word_right(&self, position: usize) -> usize {
		let after = &self.text[position..];
		let class = after.chars().next().map(CharClass::of);
		let rest = after.trim_start_matches(|c| Some(CharClass::of(c)) == class);
		self.text.len() - rest.trim_start().len()
	}

	fn word_start(&self, position: usize) -> usize {
		let class = self.class_at(position);
		self.text[..position].trim_end_matches(|c| Some(CharClass::of(c)) == class).len()
	}

	fn word_end(&self, position: usize) -> usize {
		let class = self.class_at(position);
		let rest = self.text[position..].trim_start_matches(|c| Some(CharClass::of(c)) == class);
		self.text.len() - rest.len()
	}

	fn class_at(&self, position: usize) -> Option<CharClass> {
		let after = self.text[position..].chars().next().filter(|c| *c != '\n');
		after.or_else(|| self.text[..position].chars().next_back()).map(CharClass::of)
	}

	fn line_start(&self, position: usize) -> usize {
		self.text[..position].rfind('\n').map_or(0, |i| i + 1)
	}

	fn line_end(&self, position: usize) -> usize {
		self.text[position..].find('\n').map_or(self.text.len(), |i| position + i)
	}

	/// Whether the blinking caret shows now; asks for the redraw that toggles it.
	pub fn caret_visible(&self, ctx: &DrawCtx) -> bool {
		let since = self.caret_since.get().elapsed();
		let blinks = (since.as_millis() / CARET_BLINK.as_millis()) as u32;
		if blinks >= CARET_BLINKS {
			return true;
		}
		ctx.request_redraw_after(CARET_BLINK * (blinks + 1) - since);
		blinks.is_multiple_of(2)
	}

	fn shown(&self, style: &LineStyle) -> Cow<'_, str> {
		match style.mask {
			Some(mask) => self.text.chars().map(|_| mask).collect::<String>().into(),
			None => self.text.as_str().into(),
		}
	}

	/// Draws the text, the selection and the caret in `area`, scrolled by `scroll_x` until the caret is in view.
	pub fn draw_line(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, area: Rect<f32>, style: &LineStyle, scroll_x: &Cell<f32>) {
		let monet = &ctx.theme.monet;
		let shown = self.shown(style);
		let x_of = |position: usize| match style.mask {
			Some(mask) => self.text[..position].chars().count() as f32 * text_width(mask.encode_utf8(&mut [0; 4]), style.font_size),
			None => text_width(&self.text[..position], style.font_size),
		};
		let caret = x_of(self.cursor);
		let (_, height) = canvas.measure_text(&shown, style.font_size);
		let scroll = if x_of(self.text.len()) <= area.width() {
			0.0
		} else {
			scroll_x.get().clamp((caret - area.width() + CARET_WIDTH).max(0.0), caret)
		};
		scroll_x.set(scroll);

		canvas.push_clip(area);
		let x = area.x() - scroll;
		let bar_y = area.center().y - (height + 4.0) * 0.5;
		if self.has_selection() && ctx.focused {
			let selection = self.selection();
			let (from, to) = (x_of(selection.start), x_of(selection.end));
			let rect = Rect::new(x + from, bar_y, to - from, height + 4.0);
			canvas.draw(RectShape::new(rect, monet[MonetRole::PrimaryContainer]).radius(2.0));
		}
		let position = Vec2::new(x, area.center().y - height * 0.5);
		canvas.draw(TextShape::new(
			&shown,
			style.font(),
			style.font_size,
			position,
			monet[MonetRole::OnSurface],
		));
		if ctx.focused && self.caret_visible(ctx) {
			let rect = Rect::new(x + caret, bar_y, CARET_WIDTH, height + 4.0);
			canvas.draw(RectShape::new(rect, monet[MonetRole::Primary]));
		}
		canvas.pop_clip();
	}

	/// The position under `x`, for a text drawn by [`Self::draw_line`].
	pub fn position_at(&self, x: f32, area: Rect<f32>, style: &LineStyle, scroll_x: f32) -> usize {
		let shown = self.shown(style);
		let index = index_at_x(&shown, style.font_size, x - area.x() + scroll_x);
		let characters = shown[..index].chars().count();
		self.text.char_indices().nth(characters).map_or(self.text.len(), |(i, _)| i)
	}

	pub fn ime_state(&self, input_type: ImeInputType) -> ImeState {
		ImeState {
			input_type,
			text: self.text.clone(),
			sel_start: utf8_to_utf16_offset(&self.text, self.anchor.unwrap_or(self.cursor)),
			sel_end: utf8_to_utf16_offset(&self.text, self.cursor),
		}
	}

	pub fn set_ime_selection(&mut self, start_utf16: usize, end_utf16: usize) {
		self.move_to(utf16_to_utf8_offset(&self.text, start_utf16), false);
		self.move_to(utf16_to_utf8_offset(&self.text, end_utf16), true);
	}
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum CharClass {
	Space,
	Word,
	Sign,
}

impl CharClass {
	fn of(c: char) -> Self {
		if c.is_whitespace() {
			Self::Space
		} else if c.is_alphanumeric() || c == '_' {
			Self::Word
		} else {
			Self::Sign
		}
	}
}

fn floor_boundary(text: &str, position: usize) -> usize {
	let mut position = position.min(text.len());
	while !text.is_char_boundary(position) {
		position -= 1;
	}
	position
}

/// The width of one line of text, with tabs.
pub(crate) fn text_width(text: &str, font_size: f32) -> f32 {
	let font = FontManager::default_font();
	let tabs = text.matches('\t').count() as f32;
	let width = |text: &str| font.measure_text(text, font_size).0;
	if tabs == 0.0 {
		return width(text);
	}
	text.split('\t').map(width).sum::<f32>() + tabs * TAB_SPACES * width(" ")
}

/// The byte whose left edge is nearest to `x`.
pub(crate) fn index_at_x(text: &str, font_size: f32, x: f32) -> usize {
	let mut left = 0.0;
	let mut buffer = [0; 4];
	for (i, c) in text.char_indices() {
		let width = text_width(c.encode_utf8(&mut buffer), font_size);
		if x < left + width * 0.5 {
			return i;
		}
		left += width;
	}
	text.len()
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn undo_takes_back_words_not_letters() {
		let mut editor = TextEditor::default();
		for c in ["a", "b", " ", "c", "d"] {
			editor.insert(c);
		}
		editor.undo();
		assert_eq!(editor.text(), "ab ");
		editor.undo();
		editor.undo();
		assert_eq!(editor.text(), "");
		while editor.redo() {}
		assert_eq!(editor.text(), "ab cd");
		assert_eq!(editor.cursor(), 5);
	}

	#[test]
	fn undo_restores_a_replaced_selection() {
		let mut editor = TextEditor::new("şemsiye");
		editor.select_all();
		editor.insert("x");
		editor.insert("y");
		editor.undo();
		assert_eq!(editor.selected_text(), "şemsiye");
	}

	#[test]
	fn words() {
		let editor = TextEditor::new("let ğüz = foo.bar();");
		let mut stops = vec![0];
		while stops.last() != Some(&editor.text().len()) {
			stops.push(editor.word_right(*stops.last().unwrap()));
		}
		let words: Vec<&str> = stops.windows(2).map(|w| &editor.text()[w[0]..w[1]]).collect();
		assert_eq!(words, ["let ", "ğüz ", "= ", "foo", ".", "bar", "();"]);
		assert_eq!(editor.word_left(4), 0);
	}

	#[test]
	fn clicks_select() {
		let mut editor = TextEditor::new("one two\nthree");
		editor.press(5, 2, false);
		assert_eq!(editor.selected_text(), "two");
		editor.press(7, 2, false);
		assert_eq!(editor.selected_text(), "two");
		editor.press(5, 3, false);
		assert_eq!(editor.selected_text(), "one two");
	}

	#[test]
	fn read_only() {
		let mut editor = TextEditor::new("fixed");
		editor.read_only = true;
		assert!(!editor.insert("x"));
		assert_eq!(editor.text(), "fixed");
	}
}
