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
use std::time::Duration;
use nimbus_except::Instant;

use nimbus_core::{
	ButtonState, DrawCtx, EventCtx, ImeInputType, ImeState, InputEvent, MouseButton, PenGesture, PenGestureKind, TextHandle, TextSelection,
	 utf16_to_utf8_offset, utf8_to_utf16_offset,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape, next_boundary, previous_boundary};
use nimbus_theme::MonetRole;


pub const CARET_WIDTH: f32 = 1.5;
const UNDO_LIMIT: usize = 1000;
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
		Font::of(self.font, self.font_size)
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

/// Some text in the place of another.
#[derive(Clone, Debug)]
struct Change {
	at: usize,
	removed: String,
	inserted: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Touch {
	/// It may still scroll.
	Pressed,
	/// It rested on these characters.
	Held(Range<usize>),
}

type Selection = (usize, Option<usize>);

/// What one undo takes back.
#[derive(Clone, Debug)]
struct Step {
	changes: Vec<Change>,
	before: Selection,
	after: Selection,
}

/// The bytes that an edit replaced, and the length of what is there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSplice {
	pub range: Range<usize>,
	pub len: usize,
}

impl TextSplice {
	/// Where the text at `position` is after the edit.
	pub fn map(&self, position: usize) -> usize {
		if position < self.range.end || position == self.range.start {
			position.min(self.range.start)
		} else {
			position - self.range.len() + self.len
		}
	}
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
	undo: Vec<Step>,
	redo: Vec<Step>,
	/// The edits since the last [`Self::take_splices`], for a widget that marks parts of the text.
	splices: Option<Vec<TextSplice>>,
	last_edit: Option<(EditKind, usize)>,
	revision: u64,
	caret_since: Cell<Instant>,
	touch: Option<Touch>,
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
			splices: None,
			last_edit: None,
			revision: 0,
			caret_since: Cell::new(Instant::now()),
			touch: None,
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
		let before = (self.cursor, self.anchor);
		let change = self.splice(range, text);
		self.cursor = change.at + text.len();
		self.anchor = None;
		let after = (self.cursor, None);
		match self.undo.last_mut().filter(|_| joins) {
			Some(step) => {
				join(&mut step.changes, change);
				step.after = after;
			}
			None => self.push_step(Step { changes: vec![change], before, after }),
		}
		self.redo.clear();
		self.last_edit = Some((kind, self.cursor));
		self.changed();
		true
	}

	/// Replaces several parts of the text in one undo step. The ranges are in order and do not overlap; the caret and
	/// the selection stay on their text, unless `selection` gives them as anchor and caret in the new one.
	pub fn edit_all(&mut self, edits: Vec<(Range<usize>, String)>, selection: Option<(usize, usize)>) -> bool {
		if self.read_only || edits.is_empty() {
			return false;
		}
		let before = (self.cursor, self.anchor);
		let mut changes = Vec::with_capacity(edits.len());
		for (range, text) in edits.into_iter().rev() {
			let splice = TextSplice { range: range.clone(), len: text.len() };
			changes.push(self.splice(range, &text));
			self.cursor = splice.map(self.cursor);
			self.anchor = self.anchor.map(|a| splice.map(a));
		}
		if let Some((anchor, cursor)) = selection {
			self.cursor = floor_boundary(&self.text, cursor);
			self.anchor = (anchor != cursor).then(|| floor_boundary(&self.text, anchor));
		}
		let after = (self.cursor, self.anchor);
		self.push_step(Step { changes, before, after });
		self.redo.clear();
		self.last_edit = None;
		self.changed();
		true
	}

	fn push_step(&mut self, step: Step) {
		self.undo.push(step);
		if self.undo.len() > UNDO_LIMIT {
			self.undo.remove(0);
		}
	}

	fn splice(&mut self, range: Range<usize>, text: &str) -> Change {
		let change = Change { at: range.start, removed: self.text[range.clone()].to_string(), inserted: text.to_string() };
		if let Some(splices) = &mut self.splices {
			splices.push(TextSplice { range: range.clone(), len: text.len() });
		}
		self.text.replace_range(range, text);
		change
	}

	pub fn track_splices(&mut self) {
		self.splices.get_or_insert_default();
	}

	pub fn take_splices(&mut self) -> Vec<TextSplice> {
		self.splices.as_mut().map(std::mem::take).unwrap_or_default()
	}

	pub fn undo(&mut self) -> bool {
		let Some(step) = self.undo.pop() else { return false };
		for change in step.changes.iter().rev() {
			self.splice(change.at..change.at + change.inserted.len(), &change.removed);
		}
		self.restore(step.before);
		self.redo.push(step);
		true
	}

	pub fn redo(&mut self) -> bool {
		let Some(step) = self.redo.pop() else { return false };
		for change in &step.changes {
			self.splice(change.at..change.at + change.removed.len(), &change.inserted);
		}
		self.restore(step.after);
		self.undo.push(step);
		true
	}

	fn restore(&mut self, (cursor, anchor): Selection) {
		(self.cursor, self.anchor) = (cursor, anchor);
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

	/// Where a finger does something to the text. A pen acts as a mouse until it rests.
	pub fn touch_point(&self, ctx: &EventCtx, event: &InputEvent) -> Option<Vec2<f32>> {
		match event {
			InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Pressed, position } => {
				(ctx.is_touch() && ctx.pen().is_none()).then_some(*position)
			}
			InputEvent::PointerButton { button: MouseButton::Left, position, .. } | InputEvent::PointerMoved { position } => {
				self.touch.is_some().then_some(*position)
			}
			InputEvent::LongPress { position } | InputEvent::MoveTextHandle { position, .. } => Some(*position),
			_ => None,
		}
	}

	/// Handles an event of a finger; `at` is the position nearest to its [`Self::touch_point`]. A tap puts the caret there,
	/// a finger that rests selects a word, or everything without `by_word`.
	pub fn handle_touch(&mut self, ctx: &EventCtx, event: &InputEvent, at: Option<usize>, by_word: bool) -> bool {
		let Some(at) = at else {
			if matches!(event, InputEvent::PointerCancel | InputEvent::FocusLost) {
				self.touch = None;
			}
			return false;
		};
		match event {
			InputEvent::PointerButton { state: ButtonState::Pressed, .. } => self.touch = Some(Touch::Pressed),
			InputEvent::PointerButton { .. } => {
				if self.touch.take() == Some(Touch::Pressed) {
					let word = self.word_near(at).filter(|_| by_word && ctx.click_count() == 2);
					match (ctx.click_count(), word) {
						(_, Some(word)) => self.select(word.start, word.end),
						(2, None) if !by_word => self.press(at, 3, false),
						(2, None) => self.move_to(at, false),
						(clicks, _) => self.press(at, clicks, false),
					}
				}
			}
			InputEvent::LongPress { .. } => {
				let word = if by_word { self.word_near(at).unwrap_or(at..at) } else { 0..self.text.len() };
				self.select(word.start, word.end);
				self.touch = Some(Touch::Held(word));
			}
			InputEvent::MoveTextHandle { handle, .. } => {
				let selection = self.selection();
				match handle {
					TextHandle::Start if !selection.is_empty() => self.select(selection.end, at.min(self.previous(selection.end))),
					TextHandle::End if !selection.is_empty() => self.select(selection.start, at.max(self.next(selection.start))),
					_ => self.move_to(at, false),
				}
			}
			_ => {
				if let Some(Touch::Held(held)) = self.touch.clone() {
					let word = self.word_near(at).filter(|_| by_word).unwrap_or(at..at);
					if at < held.start {
						self.select(held.end, word.start);
					} else {
						self.select(held.start, word.end.max(held.end));
					}
				}
			}
		}
		true
	}

	fn select(&mut self, anchor: usize, cursor: usize) {
		self.move_to(anchor, false);
		self.move_to(cursor, anchor != cursor);
	}

	/// The word at `position`, or the one that ends there.
	fn word_near(&self, position: usize) -> Option<Range<usize>> {
		let is_blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
		let at = if !is_blank(self.text[position..].chars().next()) {
			position
		} else if !is_blank(self.text[..position].chars().next_back()) {
			self.previous(position)
		} else {
			return None;
		};
		Some(self.word_start(at)..self.word_end(at))
	}

	/// For [`nimbus_core::Widget::text_selection`]; `caret_at` is the place of a caret, and `area` where text shows.
	pub fn text_selection(&self, area: Rect<f32>, is_secret: bool, caret_at: impl Fn(usize) -> Rect<f32>) -> TextSelection {
		let selection = self.selection();
		TextSelection {
			start: caret_at(selection.start),
			end: caret_at(selection.end),
			area,
			is_caret: selection.is_empty(),
			is_all: selection == (0..self.text.len()),
			is_empty: self.text.is_empty(),
			can_copy: !is_secret,
			can_edit: !self.read_only,
		}
	}

	/// Does what a pen asks for, between the positions nearest to [`PenGesture::ends`].
	pub fn pen_gesture(&mut self, gesture: &PenGesture, [from, to]: [usize; 2]) -> TextEdit {
		let (start, end) = (from.min(to), from.max(to));
		let range = if gesture.by_word { self.words_in(start..end) } else { start..end };
		let blank = |c: char| c.is_whitespace() && c != '\n';
		let (mut range, mut text) = (range, String::new());
		match gesture.kind {
			PenGestureKind::Insert if gesture.text.is_empty() => {
				self.move_to(end, false);
				return TextEdit::Moved;
			}
			PenGestureKind::Insert => (range, text) = (end..end, gesture.text.clone()),
			PenGestureKind::JoinOrSplit => {
				let from = self.text[..end].trim_end_matches(blank).len();
				let to = self.text.len() - self.text[end..].trim_start_matches(blank).len();
				range = from..to;
				if range.is_empty() {
					text.push(' ');
				}
			}
			_ if range.is_empty() => {
				(range, text) = (self.selection(), gesture.text.clone());
			}
			PenGestureKind::Select => {
				self.move_to(range.start, false);
				self.move_to(range.end, true);
				return TextEdit::Moved;
			}
			PenGestureKind::Delete if range.start == self.word_start(range.start) && range.end == self.word_end(self.previous(range.end)) => {
				let (before, after) = (&self.text[..range.start], &self.text[range.end..]);
				if before.ends_with(blank) && (after.is_empty() || after.starts_with(|c: char| c.is_whitespace())) {
					range.start = self.previous(range.start);
				} else if (before.is_empty() || before.ends_with('\n')) && after.starts_with(blank) {
					range.end = self.next(range.end);
				}
			}
			PenGestureKind::Delete => {}
			PenGestureKind::RemoveSpace => text = self.text[range.clone()].chars().filter(|c| !blank(*c)).collect(),
		}
		self.after(|editor| editor.replace(range, &text, EditKind::Other))
	}

	/// The words that are in `range` by at least a half.
	fn words_in(&self, range: Range<usize>) -> Range<usize> {
		if range.is_empty() {
			return range;
		}
		let count = |range: Range<usize>| self.text[range].chars().count();
		let (from, to) = (self.word_start(range.start), self.word_end(range.start));
		let start = if count(from..range.start) * 2 > count(from..to) { to } else { from };
		let last = self.previous(range.end);
		let (from, to) = (self.word_start(last), self.word_end(last));
		let end = if count(from..range.end) * 2 >= count(from..to) { to } else { from };
		if start < end { start..end } else { from..to }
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
		previous_boundary(&self.text, position)
	}

	fn next(&self, position: usize) -> usize {
		next_boundary(&self.text, position)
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

	pub fn word_start(&self, position: usize) -> usize {
		let class = self.class_at(position);
		self.text[..position].trim_end_matches(|c| Some(CharClass::of(c)) == class).len()
	}

	pub fn word_end(&self, position: usize) -> usize {
		let class = self.class_at(position);
		let rest = self.text[position..].trim_start_matches(|c| Some(CharClass::of(c)) == class);
		self.text.len() - rest.len()
	}

	fn class_at(&self, position: usize) -> Option<CharClass> {
		let after = self.text[position..].chars().next().filter(|c| *c != '\n');
		after.or_else(|| self.text[..position].chars().next_back()).map(CharClass::of)
	}

	pub fn line_start(&self, position: usize) -> usize {
		self.text[..position].rfind('\n').map_or(0, |i| i + 1)
	}

	pub fn line_end(&self, position: usize) -> usize {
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

	fn x_of(&self, position: usize, style: &LineStyle) -> f32 {
		match style.mask {
			Some(mask) => self.text[..position].chars().count() as f32 * text_width(mask.encode_utf8(&mut [0; 4]), style.font()),
			None => text_width(&self.text[..position], style.font()),
		}
	}

	/// Where [`Self::draw_line`] draws a caret at `position`.
	pub fn caret_in_line(&self, position: usize, area: Rect<f32>, style: &LineStyle, scroll_x: f32) -> Rect<f32> {
		let height = style.font().measure_text(&self.text).1 + 4.0;
		let x = area.x() - scroll_x + self.x_of(position, style);
		Rect::new(x, area.center().y - height * 0.5, CARET_WIDTH, height)
	}

	/// Draws the text, the selection and the caret in `area`, scrolled by `scroll_x` until the caret is in view.
	pub fn draw_line(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, area: Rect<f32>, style: &LineStyle, scroll_x: &Cell<f32>) {
		let monet = &ctx.theme.monet;
		let shown = self.shown(style);
		let x_of = |position: usize| self.x_of(position, style);
		let caret = x_of(self.cursor);
		let (_, height) = style.font().measure_text(&shown);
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
		let index = index_at_x(&shown, style.font(), x - area.x() + scroll_x);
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

/// Adds typed or deleted text to the change that it continues.
fn join(changes: &mut Vec<Change>, next: Change) {
	let Some(last) = changes.last_mut() else { return changes.push(next) };
	if next.removed.is_empty() && next.at == last.at + last.inserted.len() {
		last.inserted.push_str(&next.inserted);
	} else if next.inserted.is_empty() && last.inserted.is_empty() && next.at == last.at {
		last.removed.push_str(&next.removed);
	} else if next.inserted.is_empty() && last.inserted.is_empty() && next.at + next.removed.len() == last.at {
		last.removed.insert_str(0, &next.removed);
		last.at = next.at;
	} else {
		changes.push(next);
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
pub(crate) fn text_width(text: &str, font: Font) -> f32 {
	let tabs = text.matches('\t').count() as f32;
	let width = |text: &str| font.measure_text(text).0;
	if tabs == 0.0 {
		return width(text);
	}
	text.split('\t').map(width).sum::<f32>() + tabs * TAB_SPACES * width(" ")
}

/// The byte whose left edge is nearest to `x`.
pub(crate) fn index_at_x(text: &str, font: Font, x: f32) -> usize {
	if !font.is_plain(text) {
		// Letters change with those beside them, so only the widths of whole parts count.
		let mut ends = vec![0];
		while ends[ends.len() - 1] < text.len() {
			ends.push(next_boundary(text, ends[ends.len() - 1]));
		}
		let width = |i: usize| text_width(&text[..ends[i]], font);
		let steps: Vec<_> = (1..ends.len()).collect();
		let before = steps.partition_point(|&i| (width(i - 1) + width(i)) * 0.5 <= x);
		return ends[before];
	}
	let mut left = 0.0;
	let mut buffer = [0; 4];
	for (i, c) in text.char_indices() {
		let width = text_width(c.encode_utf8(&mut buffer), font);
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
	fn undo_takes_back_deletions_in_both_directions() {
		let mut editor = TextEditor::new("abcdef");
		editor.move_to(3, false);
		for range in [2..3, 1..2] {
			editor.replace(range, "", EditKind::Delete);
		}
		editor.replace(1..2, "", EditKind::Delete);
		assert_eq!(editor.text(), "aef");
		editor.undo();
		assert_eq!((editor.text(), editor.cursor()), ("abcdef", 3));
		editor.redo();
		assert_eq!(editor.text(), "aef");
	}

	#[test]
	fn edits_in_several_places_are_one_step_and_keep_the_caret() {
		let mut editor = TextEditor::new("a\nb\nc");
		editor.track_splices();
		editor.move_to(3, false);
		assert!(editor.edit_all(vec![(0..0, "\t".into()), (2..2, "\t".into()), (4..5, String::new())], None));
		assert_eq!((editor.text(), editor.cursor()), ("\ta\n\tb\n", 5));
		assert_eq!(editor.take_splices().len(), 3);
		editor.undo();
		assert_eq!((editor.text(), editor.cursor()), ("a\nb\nc", 3));
		editor.redo();
		assert_eq!((editor.text(), editor.cursor()), ("\ta\n\tb\n", 5));
	}

	#[test]
	fn read_only() {
		let mut editor = TextEditor::new("fixed");
		editor.read_only = true;
		assert!(!editor.insert("x"));
		assert_eq!(editor.text(), "fixed");
	}

	/// Every character is 10 wide.
	fn pen(text: &str, kind: PenGestureKind, from: f32, to: f32, by_word: bool) -> (String, Range<usize>) {
		let mut editor = TextEditor::new(text);
		let from = Rect::new(from, 0.0, to - from, 10.0);
		let gesture = PenGesture { kind, from, to: from, by_word, text: "v".into() };
		let ends = gesture.ends().map(|at| ((at.x / 10.0).round() as usize).min(text.len()));
		editor.pen_gesture(&gesture, ends);
		(editor.text().to_string(), editor.selection())
	}

	#[test]
	fn a_pen_scribbles_words_away() {
		use PenGestureKind::*;
		assert_eq!(pen("one two three", Delete, 41.0, 66.0, true).0, "one three", "with one of the spaces");
		assert_eq!(pen("one two three", Delete, 2.0, 25.0, true).0, "two three");
		assert_eq!(pen("one two three", Delete, 85.0, 140.0, true).0, "one two");
		assert_eq!(pen("one two three", Delete, 28.0, 72.0, true).0, "one three", "not the neighbours");
		assert_eq!(pen("one", Delete, 11.0, 18.0, true).0, "", "a small scribble");
		assert_eq!(pen("one two", Delete, 0.0, 20.0, false).0, "e two");
		assert_eq!(pen("one two", Delete, 0.0, 30.0, false).0, "two");
		assert_eq!(pen("one", Delete, 90.0, 99.0, true).0, "onev", "nothing there: it was a letter");
	}

	#[test]
	fn a_pen_selects_inserts_and_changes_spaces() {
		use PenGestureKind::*;
		assert_eq!(pen("one two three", Select, 38.0, 72.0, true), ("one two three".into(), 4..7));
		assert_eq!(pen("one", Insert, 10.0, 10.0, false).0, "ovne");
		let mut editor = TextEditor::new("one");
		let gesture = PenGesture { kind: Insert, from: Rect::ZERO, to: Rect::ZERO, by_word: false, text: String::new() };
		editor.pen_gesture(&gesture, [2, 2]);
		assert_eq!((editor.text(), editor.cursor()), ("one", 2));
		assert_eq!(pen("one two", JoinOrSplit, 31.0, 31.0, false).0, "onetwo");
		assert_eq!(pen("onetwo", JoinOrSplit, 31.0, 31.0, false).0, "one two");
		assert_eq!(pen("a b c", RemoveSpace, 0.0, 50.0, false).0, "abc");
	}

	#[test]
	fn a_scribble_is_one_step_to_undo_and_leaves_read_only_text() {
		let gesture = PenGesture { kind: PenGestureKind::Delete, from: Rect::ZERO, to: Rect::ZERO, by_word: true, text: String::new() };
		let mut editor = TextEditor::new("one two");
		editor.pen_gesture(&gesture, [0, 3]);
		assert_eq!(editor.text(), "two");
		editor.undo();
		assert_eq!(editor.text(), "one two");
		editor.read_only = true;
		editor.pen_gesture(&gesture, [0, 3]);
		assert_eq!(editor.text(), "one two");
	}

	fn finger(editor: &mut TextEditor, event: InputEvent, at: usize) -> Range<usize> {
		let (mut redraw, mut layout) = (false, false);
		let ctx = EventCtx::new(nimbus_core::ObjectID::default(), &mut redraw, &mut layout);
		assert!(editor.touch_point(&ctx, &event).is_some());
		editor.handle_touch(&ctx, &event, Some(at), true);
		editor.selection()
	}

	#[test]
	fn a_finger_that_rests_selects_words() {
		let position = Vec2::ZERO;
		let (hold, moved) = (InputEvent::LongPress { position }, InputEvent::PointerMoved { position });
		let up = InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Released, position };
		let mut editor = TextEditor::new("one two three");
		assert_eq!(finger(&mut editor, hold.clone(), 7), 4..7, "not the space behind the word");
		assert_eq!(finger(&mut editor, moved.clone(), 9), 4..13);
		assert_eq!(finger(&mut editor, moved.clone(), 5), 4..7);
		assert_eq!(finger(&mut editor, moved.clone(), 1), 0..7);
		assert_eq!(finger(&mut editor, up, 1), 0..7);
		assert_eq!(finger(&mut TextEditor::new("a   b"), hold.clone(), 2), 2..2);
		assert_eq!(finger(&mut TextEditor::new(""), hold, 0), 0..0);
	}

	#[test]
	fn the_handles_of_a_selection_do_not_pass_each_other() {
		let to = |handle| InputEvent::MoveTextHandle { handle, position: Vec2::ZERO };
		let mut editor = TextEditor::new("şemsiye");
		editor.select_all();
		let len = editor.text().len();
		assert_eq!(finger(&mut editor, to(TextHandle::Start), 3), 3..len);
		assert_eq!(finger(&mut editor, to(TextHandle::End), 5), 3..5);
		assert_eq!(finger(&mut editor, to(TextHandle::End), 0), 3..4);
		assert_eq!(finger(&mut editor, to(TextHandle::Start), len), 3..4);
		editor.move_to(0, false);
		assert_eq!(finger(&mut editor, to(TextHandle::Caret), 2), 2..2);
	}
}
