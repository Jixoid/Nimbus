// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::time::Duration;
use nimbus_core::{Role, Semantics};
use nimbus_core::Instant;

use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, TextSelection, Widget, utf8_to_utf16_offset, utf16_to_utf8_offset,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, FontManager, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};
use nimbus_ui::text_editor::CARET_WIDTH;
use nimbus_ui::{ScrollState, TextEdit, TextEditor, TextSplice};


const TAB: usize = 4;
const PADDING: f32 = 8.0;
const SCROLLBAR: f32 = 10.0;
const HOVER_DELAY: Duration = Duration::from_millis(450);
/// A finger that moves less than this does not drag.
const TOUCH_SLOP: f32 = 8.0;
const LIST_ROWS: usize = 9;
const LIST_WIDTH: f32 = 460.0;
const TIP_COLUMNS: usize = 96;
const TIP_LINES: usize = 16;
/// How far the bracket of the one at the caret is looked for.
const BRACKET_REACH: usize = 100_000;
const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')];


/// The colour of a part of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeSpan {
	pub range: Range<usize>,
	pub color: DColor,
	/// A string or a comment: its brackets have no partner.
	pub is_text: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
	Hint,
	Info,
	Warning,
	Error,
}

impl MarkKind {
	pub fn color(self) -> DColor {
		match self {
			Self::Hint => MonetRole::SurfaceOutline.into(),
			Self::Info => MonetRole::Tertiary.into(),
			Self::Warning => Color::from_oklch(0.80, 0.15, 85.0).into(),
			Self::Error => MonetRole::Error.into(),
		}
	}
}

/// A line under a part of the text; the pointer over it shows the message.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeMark {
	pub range: Range<usize>,
	pub kind: MarkKind,
	pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
	pub label: String,
	/// Shown behind the label.
	pub detail: String,
	/// Takes the place of the word at the caret.
	pub insert: String,
}

/// What the editor asks its program for. `at` is a byte of the text.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum CodeRequest {
	/// Answered by [`CodeEditor::set_completions`]; `typed` is the character that caused it.
	Complete { at: usize, typed: Option<char> },
	/// Answered by [`CodeEditor::set_signature`].
	Signature { at: usize },
	/// Answered by [`CodeEditor::set_hover`].
	Hover { at: usize },
	GoTo { at: usize },
	References { at: usize },
	Rename { at: usize },
	Format,
	Find { replace: bool },
	/// A right click at `point` of the window.
	Menu { point: Vec2<f32> },
}

#[derive(Default)]
struct Find {
	query: String,
	match_case: bool,
	matches: Vec<Range<usize>>,
	revision: u64,
}

struct CompletionList {
	/// Where the word starts that the completions replace.
	start: usize,
	all: Vec<Completion>,
	shown: Vec<usize>,
	selected: usize,
	first: usize,
	/// What a finger scrolled that is less than a row.
	dragged: f32,
}

#[derive(Copy, Clone)]
struct Hover {
	at: usize,
	since: Instant,
	asked: bool,
}

struct Tip {
	at: usize,
	text: String,
}

/// A text field for source code. It knows no language: the colours, the marks and the completions come from outside.
/// Every character takes one cell, so the font must be a monospaced one.
pub struct CodeEditor {
	editor: TextEditor,
	pub font: FontId,
	pub font_size: f32,
	color: DColor,
	/// What a comment line starts with; `Ctrl+/` needs it.
	pub line_comment: String,
	/// Called with the whole text.
	pub on_changed: Option<MethodCallback>,
	#[allow(clippy::type_complexity)]
	on_request: RefCell<Option<Box<dyn FnMut(CodeRequest)>>>,

	lines: Vec<usize>,
	revision: u64,
	columns: usize,
	spans: Vec<CodeSpan>,
	/// Drawn in place of `spans`.
	names: Vec<CodeSpan>,
	marks: Vec<CodeMark>,
	find: Find,
	list: Option<CompletionList>,
	list_rect: Cell<Option<Rect<f32>>>,
	hover: Cell<Option<Hover>>,
	hover_tip: Option<Tip>,
	signature: Option<Tip>,

	scroll_y: ScrollState,
	scroll_x: ScrollState,
	/// The column that Up and Down keep.
	column: Option<usize>,
	/// The next layout brings the caret into view; with `true` to the middle.
	reveal: Option<bool>,
	bounds: Cell<Rect<f32>>,
	/// Where a finger is, until it is known whether it scrolls.
	touched: Option<Vec2<f32>>,
	is_dragging: bool,
}

impl Default for CodeEditor {
	fn default() -> Self {
		let mut editor = TextEditor::default();
		editor.multiline = true;
		editor.track_splices();
		Self {
			revision: editor.revision(),
			editor,
			font: FontManager::mono(),
			font_size: 14.0,
			color: MonetRole::SurfaceContainerLowest.into(),
			line_comment: String::new(),
			on_changed: None,
			on_request: RefCell::new(None),
			lines: vec![0],
			columns: 0,
			spans: Vec::new(),
			names: Vec::new(),
			marks: Vec::new(),
			find: Find::default(),
			list: None,
			list_rect: Cell::new(None),
			hover: Cell::new(None),
			hover_tip: None,
			signature: None,
			scroll_y: ScrollState::new(),
			scroll_x: ScrollState::new(),
			column: None,
			reveal: None,
			bounds: Cell::new(Rect::ZERO),
			touched: None,
			is_dragging: false,
		}
	}
}

/// What the program does with the text.
impl CodeEditor {
	pub fn builder() -> CodeEditorBuilder {
		CodeEditorBuilder::default()
	}

	pub fn text(&self) -> &str {
		self.editor.text()
	}

	/// Another text, without a history.
	pub fn set_text(&mut self, text: impl Into<String>) {
		self.editor.set_text(text);
		self.spans.clear();
		self.names.clear();
		self.marks.clear();
		self.close_popups();
		self.sync();
	}

	/// Changes parts of the text in one undo step. The ranges are in order and do not overlap.
	pub fn edit(&mut self, edits: Vec<(Range<usize>, String)>) -> bool {
		let edited = self.editor.edit_all(edits, None);
		self.after_edit(edited)
	}

	pub fn cursor(&self) -> usize {
		self.editor.cursor()
	}

	pub fn selection(&self) -> Range<usize> {
		self.editor.selection()
	}

	pub fn selected_text(&self) -> &str {
		self.editor.selected_text()
	}

	/// The word at `position`.
	pub fn word_at(&self, position: usize) -> &str {
		let position = self.floor(position);
		&self.text()[self.editor.word_start(position)..self.editor.word_end(position)]
	}

	/// Where the caret is in the window, at the bottom of its line.
	pub fn caret_point(&self) -> Vec2<f32> {
		let point = self.point_of(self.cursor());
		Vec2::new(point.x, point.y + self.cell().y)
	}

	pub fn is_read_only(&self) -> bool {
		self.editor.read_only
	}

	/// The line and the column of `position`, both from 0.
	pub fn line_column(&self, position: usize) -> (usize, usize) {
		let line = self.line_of(position);
		(line, self.text()[self.lines[line]..self.floor(position)].chars().count())
	}

	/// Selects `range` and scrolls it to the middle.
	pub fn select(&mut self, range: Range<usize>) {
		self.editor.move_to(range.start, false);
		self.editor.move_to(range.end, range.start != range.end);
		self.close_popups();
		self.column = None;
		self.reveal = Some(true);
	}

	/// The colours, in the order of the text. They stay on their text while it changes.
	pub fn set_spans(&mut self, spans: Vec<CodeSpan>) {
		self.spans = spans;
	}

	/// Colours that come later than those of [`Self::set_spans`] and win over them, such as those of a language server.
	pub fn set_names(&mut self, names: Vec<CodeSpan>) {
		self.names = names;
	}

	pub fn set_marks(&mut self, marks: Vec<CodeMark>) {
		self.marks = marks;
	}

	pub fn marks(&self) -> &[CodeMark] {
		&self.marks
	}

	/// Opens the list, if the caret is still in the word at `at`.
	pub fn set_completions(&mut self, at: usize, completions: Vec<Completion>) {
		let start = self.prefix_start(self.cursor());
		if self.floor(at) != at || at > self.cursor() || self.prefix_start(at) != start {
			return;
		}
		self.list = Some(CompletionList { start, all: completions, shown: Vec::new(), selected: 0, first: 0, dragged: 0.0 });
		self.filter_completions();
	}

	/// Shows `text` at the pointer, if it is still over `at`.
	pub fn set_hover(&mut self, at: usize, text: String) {
		if self.hover.get().is_some_and(|h| h.at == at) && !text.is_empty() {
			self.hover_tip = Some(Tip { at, text });
		}
	}

	/// Shows `text` above the caret until the call ends; an empty text hides it.
	pub fn set_signature(&mut self, text: String) {
		self.signature = (!text.is_empty()).then(|| Tip { at: self.cursor(), text });
	}

	/// Marks every place with `query`, and returns how many there are.
	pub fn set_find(&mut self, query: &str, match_case: bool) -> usize {
		self.find = Find { query: query.to_string(), match_case, matches: Vec::new(), revision: u64::MAX };
		self.update_matches();
		self.find.matches.len()
	}

	/// The number of the selected match from 1, or 0, and how many there are.
	pub fn find_state(&self) -> (usize, usize) {
		let selection = self.selection();
		let current = self.find.matches.iter().position(|m| *m == selection).map_or(0, |i| i + 1);
		(current, self.find.matches.len())
	}

	/// Selects the next or the previous match, around the end of the text. `stay` keeps the match at the caret.
	pub fn find_step(&mut self, forward: bool, stay: bool) -> bool {
		let selection = self.selection();
		let matches = &self.find.matches;
		let next = if forward {
			let from = if stay { selection.start } else { selection.end.max(selection.start + 1) };
			matches.iter().find(|m| m.start >= from).or(matches.first())
		} else {
			matches.iter().rev().find(|m| m.start < selection.start).or(matches.last())
		};
		let Some(next) = next.cloned() else { return false };
		self.select(next);
		true
	}

	/// Replaces the selected match and goes to the next one.
	pub fn replace_match(&mut self, with: &str) -> bool {
		if self.find_state().0 == 0 {
			return self.find_step(true, true);
		}
		let edited = self.editor.insert(with);
		self.after_edit(edited) && self.find_step(true, true)
	}

	pub fn replace_all_matches(&mut self, with: &str) -> usize {
		let edits: Vec<_> = self.find.matches.iter().map(|m| (m.clone(), with.to_string())).collect();
		let count = edits.len();
		if self.edit(edits) { count } else { 0 }
	}

	/// Replaces the selection.
	pub fn insert(&mut self, text: &str) -> bool {
		let edited = self.editor.insert(text);
		self.after_edit(edited)
	}

	/// Another text as one undo step that keeps the caret where the text did not change.
	pub fn replace_text(&mut self, text: &str) -> bool {
		let old = self.text();
		let same = |pairs: &mut dyn Iterator<Item = (char, char)>| pairs.take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
		let start = same(&mut old.chars().zip(text.chars()));
		let end = same(&mut old[start..].chars().rev().zip(text[start..].chars().rev()));
		let edit = (start..old.len() - end, text[start..text.len() - end].to_string());
		(!edit.0.is_empty() || !edit.1.is_empty()) && self.edit(vec![edit])
	}

	pub fn undo(&mut self) -> bool {
		let done = self.editor.undo();
		self.after_edit(done)
	}

	pub fn redo(&mut self) -> bool {
		let done = self.editor.redo();
		self.after_edit(done)
	}

	pub fn select_all(&mut self) {
		self.close_popups();
		self.editor.select_all();
	}

	pub fn on_request(&mut self, callback: impl FnMut(CodeRequest) + 'static) {
		*self.on_request.get_mut() = Some(Box::new(callback));
	}
}

impl CodeEditor {
	fn font(&self) -> Font<'static> {
		Font::of(Some(self.font), self.font_size)
	}

	/// The size of a character.
	fn cell(&self) -> Vec2<f32> {
		let (width, height) = self.font().measure_text("0");
		Vec2::new(width, height.ceil())
	}

	fn gutter(&self) -> f32 {
		let digits = self.lines.len().to_string().len().max(3) as f32;
		(digits * self.cell().x + PADDING * 2.5).ceil()
	}

	fn text_rect(&self) -> Rect<f32> {
		let (bounds, gutter) = (self.bounds.get(), self.gutter());
		let width = (bounds.width() - gutter - SCROLLBAR).max(1.0);
		Rect::new(bounds.x() + gutter, bounds.y() + PADDING, width, (bounds.height() - PADDING * 2.0).max(1.0))
	}

	fn floor(&self, position: usize) -> usize {
		let mut position = position.min(self.text().len());
		while !self.text().is_char_boundary(position) {
			position -= 1;
		}
		position
	}

	fn line_of(&self, position: usize) -> usize {
		self.lines.partition_point(|start| *start <= position) - 1
	}

	/// The bytes of a line without its break.
	fn line_range(&self, line: usize) -> Range<usize> {
		let end = self.lines.get(line + 1).map_or(self.text().len(), |next| next - 1);
		self.lines[line]..end
	}

	fn column_of(&self, position: usize) -> usize {
		columns(&self.text()[self.lines[self.line_of(position)]..position])
	}

	/// The position in `line` that is nearest to a column with a fraction.
	fn position_in_line(&self, line: usize, column: f32) -> usize {
		let range = self.line_range(line);
		let mut left = 0;
		for (i, c) in self.text()[range.clone()].char_indices() {
			let next = advance(left, c);
			if column < (left + next) as f32 * 0.5 {
				return range.start + i;
			}
			left = next;
		}
		range.end
	}

	fn position_at(&self, point: Vec2<f32>) -> usize {
		let (area, cell) = (self.text_rect(), self.cell());
		let line = ((point.y - area.y() + self.scroll_y.offset) / cell.y).max(0.0) as usize;
		self.position_in_line(line.min(self.lines.len() - 1), (point.x - area.x() + self.scroll_x.offset) / cell.x)
	}

	/// The character under `point`, if there is one.
	fn character_at(&self, point: Vec2<f32>) -> Option<usize> {
		let (area, cell) = (self.text_rect(), self.cell());
		let line = ((point.y - area.y() + self.scroll_y.offset) / cell.y) as usize;
		if !area.contains_point(point) || line >= self.lines.len() {
			return None;
		}
		let column = ((point.x - area.x() + self.scroll_x.offset) / cell.x) as usize;
		let range = self.line_range(line);
		let mut left = 0;
		self.text()[range.clone()].char_indices().find_map(|(i, c)| {
			left = advance(left, c);
			(column < left).then_some(range.start + i)
		})
	}

	fn point_of(&self, position: usize) -> Vec2<f32> {
		let (area, cell) = (self.text_rect(), self.cell());
		Vec2::new(
			area.x() + self.column_of(position) as f32 * cell.x - self.scroll_x.offset,
			area.y() + self.line_of(position) as f32 * cell.y - self.scroll_y.offset,
		)
	}

	/// Where the word at the caret starts, looking back only.
	fn prefix_start(&self, position: usize) -> usize {
		self.text()[..position].trim_end_matches(is_word).len()
	}

	/// Follows the text after a change of the editor.
	fn sync(&mut self) {
		let splices = self.editor.take_splices();
		if self.revision == self.editor.revision() {
			return;
		}
		self.revision = self.editor.revision();
		let text = self.editor.text();
		self.lines.clear();
		self.lines.push(0);
		self.lines.extend(text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i + 1));
		self.columns = 0;
		for (i, start) in self.lines.iter().enumerate() {
			let end = self.lines.get(i + 1).copied().unwrap_or(text.len());
			// A line is never wider than its bytes and tabs allow, so only the long ones are measured.
			if (end - start) * TAB > self.columns {
				self.columns = self.columns.max(columns(&text[*start..end]));
			}
		}
		for splice in &splices {
			for span in self.spans.iter_mut().chain(&mut self.names) {
				span.range = moved(&span.range, splice);
			}
			for mark in &mut self.marks {
				mark.range = moved(&mark.range, splice);
			}
		}
		if !splices.is_empty() {
			self.spans.retain(|s| !s.range.is_empty());
			self.names.retain(|s| !s.range.is_empty());
			self.marks.retain(|m| !m.range.is_empty());
		}
		self.update_matches();
	}

	fn update_matches(&mut self) {
		let (text, find) = (self.editor.text(), &mut self.find);
		if find.revision == self.revision {
			return;
		}
		find.revision = self.revision;
		find.matches.clear();
		let (bytes, query) = (text.as_bytes(), find.query.as_bytes());
		if query.is_empty() {
			return;
		}
		let mut at = 0;
		while at + query.len() <= bytes.len() {
			let part = &bytes[at..at + query.len()];
			if part == query || (!find.match_case && part.eq_ignore_ascii_case(query)) {
				find.matches.push(at..at + query.len());
				at += query.len();
			} else {
				at += 1;
			}
		}
	}

	fn after_edit(&mut self, edited: bool) -> bool {
		if edited {
			self.sync();
			self.column = None;
			self.reveal.get_or_insert(false);
			self.hide_hover();
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.editor.text().to_string());
			}
		}
		edited
	}

	fn request(&self, request: CodeRequest) {
		if let Some(callback) = self.on_request.borrow_mut().as_mut() {
			callback(request);
		}
	}

	fn hide_hover(&mut self) {
		self.hover.set(None);
		self.hover_tip = None;
	}

	fn close_popups(&mut self) {
		self.hide_hover();
		self.list = None;
		self.signature = None;
	}

	fn filter_completions(&mut self) {
		let cursor = self.cursor();
		let Some(mut list) = self.list.take() else { return };
		if cursor < list.start || self.prefix_start(cursor) != list.start {
			return;
		}
		let word = self.text()[list.start..cursor].to_lowercase();
		let mut ranked: Vec<(u8, usize)> = list
			.all
			.iter()
			.enumerate()
			.filter_map(|(i, c)| Some((rank(&c.label.to_lowercase(), &word)?, i)))
			.collect();
		ranked.sort();
		list.shown = ranked.into_iter().map(|(_, i)| i).collect();
		(list.selected, list.first) = (0, 0);
		let only_itself = list.shown.len() == 1 && list.all[list.shown[0]].insert == self.text()[list.start..cursor];
		self.list = (!list.shown.is_empty() && !only_itself).then_some(list);
	}

	fn accept_completion(&mut self) {
		let Some(list) = self.list.take() else { return };
		let insert = list.all[list.shown[list.selected]].insert.clone();
		let end = list.start + insert.len();
		let edited = self.editor.edit_all(vec![(list.start..self.cursor(), insert)], Some((end, end)));
		self.after_edit(edited);
	}

	fn list_key(&mut self, key: &str) -> bool {
		let Some(list) = &mut self.list else { return false };
		let last = list.shown.len() - 1;
		list.selected = match key {
			"ArrowUp" => list.selected.checked_sub(1).unwrap_or(last),
			"ArrowDown" if list.selected == last => 0,
			"ArrowDown" => list.selected + 1,
			"PageUp" => list.selected.saturating_sub(LIST_ROWS),
			"PageDown" => (list.selected + LIST_ROWS).min(last),
			"Enter" | "Tab" => {
				self.accept_completion();
				return true;
			}
			"Escape" => {
				self.list = None;
				return true;
			}
			_ => return false,
		};
		list.first = list.first.clamp((list.selected + 1).saturating_sub(LIST_ROWS), list.selected);
		true
	}

	fn move_to(&mut self, position: usize, select: bool) {
		self.editor.move_to(position, select);
		self.reveal = Some(false);
	}

	fn move_by_lines(&mut self, by: isize, select: bool) {
		let cursor = self.cursor();
		let (line, last) = (self.line_of(cursor), self.lines.len() - 1);
		let column = self.column.unwrap_or_else(|| self.column_of(cursor));
		let to = match line.checked_add_signed(by) {
			None => 0,
			Some(to) if to > last && line == last => self.text().len(),
			Some(to) => self.position_in_line(to.min(last), column as f32),
		};
		self.move_to(to, select);
		self.column = Some(column);
	}

	/// The first and the last line that the selection touches.
	fn selected_lines(&self) -> (usize, usize) {
		let selection = self.selection();
		let (first, last) = (self.line_of(selection.start), self.line_of(selection.end));
		if last > first && self.lines[last] == selection.end { (first, last - 1) } else { (first, last) }
	}

	fn indent_lines(&mut self, outdent: bool) -> bool {
		let (first, last) = self.selected_lines();
		let edits = (first..=last).filter_map(|line| {
			let range = self.line_range(line);
			let text = &self.text()[range.clone()];
			if !outdent {
				return (!text.is_empty()).then(|| (range.start..range.start, "\t".to_string()));
			}
			let cut = if text.starts_with('\t') { 1 } else { text.bytes().take(TAB).take_while(|b| *b == b' ').count() };
			(cut > 0).then(|| (range.start..range.start + cut, String::new()))
		});
		let edits = edits.collect();
		self.editor.edit_all(edits, None)
	}

	fn toggle_comment(&mut self) -> bool {
		if self.line_comment.is_empty() {
			return false;
		}
		let (first, last) = self.selected_lines();
		let lines: Vec<(usize, &str)> = (first..=last)
			.map(|line| self.line_range(line))
			.map(|range| {
				let text = self.text()[range.clone()].trim_start();
				(range.end - text.len(), text)
			})
			.filter(|(_, text)| !text.is_empty())
			.collect();
		let token = self.line_comment.as_str();
		let edits = if lines.iter().all(|(_, text)| text.starts_with(token)) {
			let cut = |text: &str| token.len() + usize::from(text[token.len()..].starts_with(' '));
			lines.iter().map(|(at, text)| (*at..at + cut(text), String::new())).collect()
		} else {
			let column = lines.iter().map(|(at, _)| at - self.lines[self.line_of(*at)]).min().unwrap_or(0);
			let start = |at: usize| self.lines[self.line_of(at)] + column;
			lines.iter().map(|(at, _)| (start(*at)..start(*at), format!("{token} "))).collect()
		};
		self.editor.edit_all(edits, None)
	}

	/// Swaps the selected lines with the one above or below.
	fn move_lines(&mut self, down: bool) -> bool {
		let (first, last) = self.selected_lines();
		if (down && last + 1 == self.lines.len()) || (!down && first == 0) {
			return false;
		}
		let block = self.lines[first]..self.line_range(last).end;
		let other = self.line_range(if down { last + 1 } else { first - 1 });
		let (block_text, other_text) = (self.text()[block.clone()].to_string(), self.text()[other.clone()].to_string());
		let shift = |position: usize| if down { position + other.len() + 1 } else { position - other.len() - 1 };
		let selection = self.selection();
		let (range, text) = if down {
			(block.start..other.end, format!("{other_text}\n{block_text}"))
		} else {
			(other.start..block.end, format!("{block_text}\n{other_text}"))
		};
		self.editor.edit_all(vec![(range, text)], Some((shift(selection.start), shift(selection.end))))
	}

	fn duplicate_lines(&mut self) -> bool {
		let (first, last) = self.selected_lines();
		let range = self.lines[first]..self.line_range(last).end;
		let text = format!("{}\n", &self.text()[range.clone()]);
		let (selection, by) = (self.selection(), text.len());
		self
			.editor
			.edit_all(vec![(range.start..range.start, text)], Some((selection.start + by, selection.end + by)))
	}

	fn delete_lines(&mut self) -> bool {
		let (first, last) = self.selected_lines();
		let end = self.line_range(last).end;
		let range = match (self.lines[first], end == self.text().len()) {
			(start, true) => start.saturating_sub(1)..end,
			(start, false) => start..end + 1,
		};
		!range.is_empty() && self.editor.edit_all(vec![(range, String::new())], None)
	}

	/// A new line as deep as this one, deeper after an open bracket.
	fn break_line(&mut self) -> bool {
		let selection = self.selection();
		let text = self.text();
		let before = &text[self.lines[self.line_of(selection.start)]..selection.start];
		let indent = &before[..before.len() - before.trim_start().len()];
		let opened = before.trim_end().chars().next_back().filter(|c| "([{".contains(*c));
		let closes = opened.is_some_and(|o| text[selection.end..].chars().next() == closing(o));
		let mut insert = format!("\n{indent}");
		if opened.is_some() {
			insert.push('\t');
		}
		let caret = selection.start + insert.len();
		if closes {
			insert.push_str(&format!("\n{indent}"));
		}
		self.editor.edit_all(vec![(selection, insert)], Some((caret, caret)))
	}

	/// Types a character that opens or closes a pair; `false` leaves it to the editor.
	fn type_pair(&mut self, c: char) -> bool {
		let selection = self.selection();
		let text = self.text();
		let next = text[selection.end..].chars().next();
		let (start, end) = (selection.start, selection.end);
		if selection.is_empty() && next == Some(c) && PAIRS.iter().any(|(_, close)| *close == c) {
			self.editor.move_to(start + c.len_utf8(), false);
			return true;
		}
		let line = self.lines[self.line_of(start)];
		if c == '}' && selection.is_empty() && text[line..start].ends_with('\t') && text[line..start].trim().is_empty() {
			return self.editor.edit_all(vec![(start - 1..start, "}".into())], Some((start, start)));
		}
		let Some(close) = closing(c) else { return false };
		if !selection.is_empty() {
			let selected = (start + 1, end + 1);
			return self
				.editor
				.edit_all(vec![(start..start, c.to_string()), (end..end, close.to_string())], Some(selected));
		}
		let is_free = next.is_none_or(|n| n.is_whitespace() || ")]};,".contains(n));
		let quote_in_word = c == '"' && (self.is_text(start) || text[..start].chars().next_back().is_some_and(is_word));
		if !is_free || quote_in_word {
			return false;
		}
		self
			.editor
			.edit_all(vec![(start..start, format!("{c}{close}"))], Some((start + 1, start + 1)))
	}

	/// Deletes both signs of an empty pair.
	fn delete_pair(&mut self) -> bool {
		let at = self.cursor();
		let before = self.text()[..at].chars().next_back();
		let is_pair = self.selection().is_empty() && before.and_then(closing).is_some_and(|c| self.text()[at..].starts_with(c));
		is_pair && self.editor.edit_all(vec![(at - 1..at + 1, String::new())], Some((at - 1, at - 1)))
	}

	fn is_text(&self, position: usize) -> bool {
		let i = self.spans.partition_point(|s| s.range.end <= position);
		self.spans.get(i).is_some_and(|s| s.is_text && s.range.start < position)
	}

	/// The bracket at the caret and its partner.
	fn brackets(&self) -> Option<(usize, usize)> {
		let (text, cursor) = (self.text(), self.cursor());
		let bracket = |at: usize| text[at..].chars().next().filter(|c| "()[]{}".contains(*c));
		let at = [Some(cursor), cursor.checked_sub(1)].into_iter().flatten().find(|at| {
			text.is_char_boundary(*at) && bracket(*at).is_some() && !self.is_inside_text(*at)
		})?;
		let sign = bracket(at)?;
		let (open, close) = *PAIRS.iter().find(|(o, c)| *o == sign || *c == sign)?;
		let mut depth = 0;
		let mut count = |i: usize, c: char| {
			if (c == open || c == close) && !self.is_inside_text(i) {
				depth += if c == sign { 1 } else { -1 };
			}
			depth == 0
		};
		let partner = if sign == open {
			text[at..].char_indices().take(BRACKET_REACH).find(|(i, c)| count(at + i, *c)).map(|(i, _)| at + i)
		} else {
			text[..=at].char_indices().rev().take(BRACKET_REACH).find(|(i, c)| count(*i, *c)).map(|(i, _)| i)
		};
		partner.map(|partner| (at, partner))
	}

	fn is_inside_text(&self, at: usize) -> bool {
		let i = self.spans.partition_point(|s| s.range.end <= at);
		self.spans.get(i).is_some_and(|s| s.is_text && s.range.start <= at)
	}

	fn measure_content(&mut self) {
		let (cell, area) = (self.cell(), self.text_rect());
		// Room below the last line, so that it can be read away from the edge.
		let below = (area.height() - cell.y * 4.0).max(0.0) * 0.5;
		self.scroll_y.update(self.lines.len() as f32 * cell.y + below, area.height());
		self.scroll_x.update((self.columns + 4) as f32 * cell.x, area.width());
	}

	fn reveal_caret(&mut self, to_middle: bool) {
		let (cell, area) = (self.cell(), self.text_rect());
		let y = self.line_of(self.cursor()) as f32 * cell.y;
		let x = self.column_of(self.cursor()) as f32 * cell.x;
		let is_shown = y >= self.scroll_y.target_offset() && y + cell.y <= self.scroll_y.target_offset() + area.height();
		if to_middle && !is_shown {
			self.scroll_y.snap_to(y - (area.height() - cell.y) * 0.5);
		} else {
			self.scroll_y.show(y, y + cell.y);
		}
		self.scroll_x.show((x - cell.x * 4.0).max(0.0), x + cell.x * 2.0);
	}

	fn handle_key(&mut self, ctx: &EventCtx, key_name: &str, text: Option<&str>) -> bool {
		if self.list_key(key_name) {
			return true;
		}
		let modifiers = ctx.modifiers();
		let (shift, cursor) = (modifiers.shift, self.cursor());
		let command = modifiers.command() && !modifiers.alt;
		let plain = !modifiers.blocks_text() && !modifiers.alt;
		let edited = match key_name {
			"Escape" => {
				let open = self.signature.is_some() || self.hover_tip.is_some();
				self.close_popups();
				return open;
			}
			"F2" => return self.ask(CodeRequest::Rename { at: cursor }),
			"F3" => return self.find_step(!shift, false),
			"F12" if shift => return self.ask(CodeRequest::References { at: cursor }),
			"F12" => return self.ask(CodeRequest::GoTo { at: cursor }),
			" " | "Space" if command => return self.ask(CodeRequest::Complete { at: cursor, typed: None }),
			"ArrowUp" | "ArrowDown" if modifiers.alt => self.move_lines(key_name == "ArrowDown"),
			"/" if command => self.toggle_comment(),
			"Tab" if modifiers.blocks_text() => return false,
			"Tab" if shift => self.indent_lines(true),
			"Tab" if self.line_of(self.selection().start) != self.line_of(self.selection().end) => self.indent_lines(false),
			"Tab" => self.editor.insert("\t"),
			"Enter" if plain => self.break_line(),
			"Backspace" if plain && self.delete_pair() => true,
			_ if command => match key_name.to_lowercase().as_str() {
				"f" if shift => return self.ask(CodeRequest::Format),
				"f" => return self.ask(CodeRequest::Find { replace: false }),
				"h" => return self.ask(CodeRequest::Find { replace: true }),
				"d" if shift => self.duplicate_lines(),
				"k" if shift => self.delete_lines(),
				_ => return self.handle_text_key(ctx, key_name, text),
			},
			_ => return self.handle_text_key(ctx, key_name, text),
		};
		self.list = None;
		self.after_edit(edited);
		true
	}

	fn ask(&mut self, request: CodeRequest) -> bool {
		self.request(request);
		true
	}

	fn handle_text_key(&mut self, ctx: &EventCtx, key_name: &str, text: Option<&str>) -> bool {
		let modifiers = ctx.modifiers();
		let (shift, cursor) = (modifiers.shift, self.cursor());
		if !modifiers.blocks_text() && !modifiers.alt {
			let page = (self.text_rect().height() / self.cell().y - 1.0).max(1.0) as isize;
			let line = self.line_range(self.line_of(cursor));
			match key_name {
				"ArrowUp" => self.move_by_lines(-1, shift),
				"ArrowDown" => self.move_by_lines(1, shift),
				"PageUp" => self.move_by_lines(-page, shift),
				"PageDown" => self.move_by_lines(page, shift),
				"Home" => {
					let code = line.end - self.text()[line.clone()].trim_start().len();
					self.move_to(if cursor == code { line.start } else { code }, shift);
				}
				_ => {}
			}
			if matches!(key_name, "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown" | "Home") {
				self.close_popups();
				return true;
			}
		}
		let mut chars = text.filter(|_| !modifiers.blocks_text()).unwrap_or_default().chars();
		let typed = chars.next().filter(|c| chars.next().is_none() && !c.is_control());
		let before = self.revision;
		if !typed.is_some_and(|c| !self.editor.read_only && self.type_pair(c)) {
			match self.editor.handle_key(ctx, key_name, text, |_, _| true) {
				TextEdit::Ignored => return false,
				TextEdit::Moved | TextEdit::Changed => {}
			}
		}
		self.column = None;
		self.reveal = Some(false);
		self.after_edit(before != self.editor.revision());
		self.filter_completions();
		match typed {
			_ if before == self.revision && typed != Some(')') => {}
			Some(_) if self.is_text(self.cursor()) => {}
			Some('(' | ',') => self.request(CodeRequest::Signature { at: self.cursor() }),
			Some(')') => self.signature = None,
			Some(c) if (is_word(c) && self.list.is_none()) || ".:".contains(c) => {
				let at = self.cursor();
				// A number has no completions.
				if !self.text()[self.prefix_start(at)..at].starts_with(|c: char| c.is_ascii_digit()) {
					self.request(CodeRequest::Complete { at, typed });
				}
			}
			_ => {}
		}
		if self.signature.as_ref().is_some_and(|s| self.cursor() < s.at) {
			self.signature = None;
		}
		true
	}

	fn press(&mut self, ctx: &EventCtx, point: Vec2<f32>) {
		if let Some(row) = self.list_row(point) {
			if let Some(list) = &mut self.list {
				list.selected = row;
			}
			self.accept_completion();
			return;
		}
		self.close_popups();
		self.column = None;
		let position = self.position_at(point);
		let line = self.line_of(position);
		if ctx.modifiers().command() {
			self.editor.move_to(position, false);
			self.request(CodeRequest::GoTo { at: position });
		} else if point.x < self.text_rect().x() - PADDING * 0.5 {
			let end = self.lines.get(line + 1).copied().unwrap_or(self.text().len());
			self.editor.move_to(self.lines[line], false);
			self.editor.move_to(end, true);
		} else {
			self.is_dragging = ctx.click_count() == 1;
			self.editor.press(position, ctx.click_count(), ctx.modifiers().shift);
		}
	}

	/// The row of the completion list under `point`.
	fn list_row(&self, point: Vec2<f32>) -> Option<usize> {
		let rect = self.list_rect.get().filter(|r| r.contains_point(point))?;
		let list = self.list.as_ref()?;
		let row = list.first + ((point.y - rect.y() - 4.0).max(0.0) / self.cell().y) as usize;
		(row < list.shown.len()).then_some(row)
	}
}

/// How it looks.
impl CodeEditor {
	fn draw_ranges(&self, canvas: &mut Canvas2D, range: &Range<usize>, shown: &Range<usize>, color: Color<f32>) {
		let (cell, text) = (self.cell(), self.text());
		let (first, last) = (self.line_of(range.start).max(shown.start), self.line_of(range.end).min(shown.end));
		for line in first..=last {
			let bytes = self.line_range(line);
			let (from, to) = (range.start.max(bytes.start), range.end.min(bytes.end));
			let left = columns(&text[bytes.start..from]) as f32 * cell.x;
			let mut right = columns(&text[bytes.start..to]) as f32 * cell.x;
			if range.end > bytes.end {
				right += cell.x * 0.5;
			}
			let start = self.point_of(bytes.start);
			let rect = Rect::new(start.x + left, start.y, right - left, cell.y);
			canvas.draw(RectShape::new(rect, color).radius(2.0));
		}
	}

	fn draw_line(&self, canvas: &mut Canvas2D, line: usize, plain: Color<f32>, ctx: &DrawCtx) {
		let (cell, area, font) = (self.cell(), self.text_rect(), self.font());
		let range = self.line_range(line);
		let start = self.point_of(range.start);
		let first = (self.scroll_x.offset / cell.x) as usize;
		let last = first + (area.width() / cell.x) as usize + 2;
		let layers = [&self.names, &self.spans];
		let mut next_span = layers.map(|spans| spans.partition_point(|s| s.range.end <= range.start));
		let mut run: Option<(usize, usize, Option<DColor>)> = None;
		let text = self.text();
		let flush = |canvas: &mut Canvas2D, run: &mut Option<(usize, usize, Option<DColor>)>, end: usize| {
			if let Some((from, column, color)) = run.take() {
				let at = Vec2::new(start.x + column as f32 * cell.x, start.y);
				canvas.draw(TextShape::new(&text[from..end], font, self.font_size, at, color.map_or(plain, |c| c.get(&ctx.theme.monet))));
			}
		};
		let mut column = 0;
		for (i, c) in text[range.clone()].char_indices() {
			let at = range.start + i;
			let next = advance(column, c);
			let own = layers.iter().zip(&mut next_span).find_map(|(spans, i)| {
				while spans.get(*i).is_some_and(|s| s.range.end <= at) {
					*i += 1;
				}
				spans.get(*i).filter(|s| s.range.start <= at).map(|s| s.color)
			});
			if c == '\t' || next <= first || run.is_some_and(|(.., of)| of != own) {
				flush(canvas, &mut run, at);
			}
			if column > last {
				return flush(canvas, &mut run, at);
			}
			if !c.is_whitespace() && next > first && run.is_none() {
				run = Some((at, column, own));
			}
			column = next;
		}
		flush(canvas, &mut run, range.end);
	}

	fn draw_squiggle(&self, canvas: &mut Canvas2D, range: &Range<usize>, shown: &Range<usize>, color: Color<f32>) {
		let (cell, area) = (self.cell(), self.text_rect());
		let (first, last) = (self.line_of(range.start).max(shown.start), self.line_of(range.end).min(shown.end));
		for line in first..=last {
			let bytes = self.line_range(line);
			let (from, to) = (range.start.max(bytes.start), range.end.min(bytes.end));
			let start = self.point_of(from);
			let width = (self.point_of(to).x - start.x).max(cell.x);
			let y = start.y + cell.y - 3.0;
			let mut x = start.x.max(area.x() - 4.0);
			let mut up = false;
			while x < (start.x + width).min(area.max.x) {
				canvas.draw(RectShape::new(Rect::new(x, y + if up { 0.0 } else { 1.5 }, 2.0, 1.5), color));
				(x, up) = (x + 2.0, !up);
			}
		}
	}

	fn draw_gutter(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, shown: &Range<usize>) {
		let (cell, area, bounds) = (self.cell(), self.text_rect(), ctx.bounds);
		let monet = &ctx.theme.monet;
		let current = self.line_of(self.cursor());
		canvas.push_clip(Rect::new(bounds.x(), area.y(), area.x() - bounds.x(), area.height()));
		for line in shown.start..=shown.end {
			let y = self.point_of(self.lines[line]).y;
			let number = (line + 1).to_string();
			let x = area.x() - PADDING * 1.5 - number.len() as f32 * cell.x;
			let role = if line == current { MonetRole::OnSurface } else { MonetRole::SurfaceOutline };
			canvas.draw(TextShape::new(&number, self.font(), self.font_size, Vec2::new(x, y), monet[role]));
			let bytes = self.line_range(line);
			let on_line = |m: &&CodeMark| m.range.start <= bytes.end && m.range.start >= bytes.start;
			if let Some(kind) = self.marks.iter().filter(on_line).map(|m| m.kind).max() {
				let dot = Rect::new(area.x() - PADDING, y + cell.y * 0.5 - 2.5, 5.0, 5.0);
				canvas.draw(RectShape::new(dot, kind.color().get(monet)).radius(2.5));
			}
		}
		canvas.pop_clip();
	}

	/// A box with `size` at a position of the text: below its line, or above.
	fn popup_rect(&self, position: usize, size: Vec2<f32>, above: bool) -> Rect<f32> {
		let (bounds, cell, point) = (self.bounds.get(), self.cell(), self.point_of(position));
		let (over, under) = (point.y - size.y - 2.0, point.y + cell.y + 2.0);
		let fits_under = under + size.y <= bounds.max.y;
		let y = if (above && over >= bounds.y()) || (!fits_under && over >= bounds.y()) { over } else { under };
		let x = (point.x - PADDING).min(bounds.max.x - size.x - 4.0).max(bounds.x() + 4.0);
		Rect::new(x, y, size.x, size.y)
	}

	fn draw_box(ctx: &DrawCtx, canvas: &mut Canvas2D, rect: Rect<f32>) {
		let monet = &ctx.theme.monet;
		canvas.draw(
			RectShape::new(rect, monet[MonetRole::SurfaceContainerHigh])
				.border(monet[MonetRole::SurfaceOutlineVariant], ctx.theme.stroke.thick)
				.radius(ctx.theme.radius.small),
		);
	}

	fn draw_tip(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, tip: &Tip, above: bool) {
		let cell = self.cell();
		let fits = ((ctx.bounds.width() - PADDING * 3.0) / cell.x).max(8.0) as usize;
		let lines = wrap(&tip.text, fits.min(TIP_COLUMNS));
		let width = lines.iter().map(|l| columns(l)).max().unwrap_or(0) as f32 * cell.x + PADDING * 2.0;
		let rect = self.popup_rect(tip.at.min(self.text().len()), Vec2::new(width, lines.len() as f32 * cell.y + PADDING), above);
		Self::draw_box(ctx, canvas, rect);
		for (i, line) in lines.iter().enumerate() {
			let at = Vec2::new(rect.x() + PADDING, rect.y() + PADDING * 0.5 + i as f32 * cell.y);
			canvas.draw(TextShape::new(line, self.font(), self.font_size, at, ctx.theme.monet[MonetRole::OnSurface]));
		}
	}

	fn draw_list(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, list: &CompletionList) {
		let (cell, font, monet) = (self.cell(), self.font(), &ctx.theme.monet);
		let rows = list.shown.len().min(LIST_ROWS);
		let width = LIST_WIDTH.min(ctx.bounds.width() - 8.0);
		let rect = self.popup_rect(list.start, Vec2::new(width, rows as f32 * cell.y + 8.0), false);
		self.list_rect.set(Some(rect));
		Self::draw_box(ctx, canvas, rect);
		for (i, row) in (list.first..list.first + rows).enumerate() {
			let item = &list.all[list.shown[row]];
			let y = rect.y() + 4.0 + i as f32 * cell.y;
			if row == list.selected {
				let line = Rect::new(rect.x() + 4.0, y, width - 8.0, cell.y);
				canvas.draw(RectShape::new(line, monet[MonetRole::PrimaryContainer]).radius(3.0));
			}
			let label = font.fit(&item.label, width - PADDING * 2.0);
			let at = Vec2::new(rect.x() + PADDING, y);
			canvas.draw(TextShape::new(&label, font, self.font_size, at, monet[MonetRole::OnSurface]));
			let used = font.measure_text(&label).0 + cell.x * 2.0;
			let left = width - PADDING * 2.0 - used;
			if left > cell.x * 4.0 {
				let detail = item.detail.lines().next().unwrap_or_default();
				let detail = font.fit(detail, left);
				let x = rect.max.x - PADDING - font.measure_text(&detail).0;
				canvas.draw(TextShape::new(&detail, font, self.font_size, Vec2::new(x, y), monet[MonetRole::SurfaceOutline]));
			}
		}
	}
}

impl Widget for CodeEditor {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::TextArea, "").value(self.text()))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let or = |max: f32, size: f32| if max.is_finite() { max } else { size };
		let size = constraints.constrain(Vec2::new(or(constraints.max_width, 480.0), or(constraints.max_height, 320.0)));
		let bounds = self.bounds.get();
		self.bounds.set(Rect::new(bounds.x(), bounds.y(), size.x, size.y));
		self.measure_content();
		if size.y > self.cell().y * 2.0
			&& let Some(to_middle) = self.reveal.take()
		{
			self.reveal_caret(to_middle);
		}
		self.scroll_y.sync();
		self.scroll_x.sync();
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.bounds.set(ctx.bounds);
		self.list_rect.set(None);
		let monet = &ctx.theme.monet;
		let (area, cell, cursor) = (self.text_rect(), self.cell(), self.cursor());
		canvas.draw(RectShape::new(ctx.bounds, self.color.get(monet)));

		let first = ((self.scroll_y.offset / cell.y) as usize).min(self.lines.len() - 1);
		let last = (first + (area.height() / cell.y) as usize + 1).min(self.lines.len() - 1);
		let shown = first..last;
		let visible = self.lines[first]..self.line_range(last).end;
		let is_visible = |range: &Range<usize>| range.start <= visible.end && range.end >= visible.start;
		let faded = |role: MonetRole, alpha: f32| {
			let mut color = monet[role];
			color.a *= alpha;
			color
		};

		canvas.push_clip(Rect::new(ctx.bounds.x(), area.y(), ctx.bounds.width(), area.height()));
		if self.selection().is_empty() {
			let y = self.point_of(cursor).y;
			let row = Rect::new(ctx.bounds.x(), y, ctx.bounds.width(), cell.y);
			canvas.draw(RectShape::new(row, faded(MonetRole::OnSurface, 0.05)));
		}
		canvas.pop_clip();

		canvas.push_clip(Rect::new(area.x() - 1.0, area.y(), area.width() + 1.0, area.height()));
		let from = self.find.matches.partition_point(|m| m.end < visible.start);
		for found in self.find.matches[from..].iter().take_while(|m| m.start <= visible.end) {
			self.draw_ranges(canvas, found, &shown, faded(MonetRole::Tertiary, 0.3));
		}
		if !self.selection().is_empty() && is_visible(&self.selection()) {
			let alpha = if ctx.focused { 1.0 } else { 0.5 };
			self.draw_ranges(canvas, &self.selection(), &shown, faded(MonetRole::PrimaryContainer, alpha));
		}
		if ctx.focused
			&& let Some((at, partner)) = self.brackets()
		{
			for at in [at, partner].into_iter().filter(|at| is_visible(&(*at..at + 1))) {
				let point = self.point_of(at);
				let rect = Rect::new(point.x, point.y, cell.x, cell.y);
				canvas.draw(RectShape::new(rect, Color::TRANSPARENT).border(monet[MonetRole::SurfaceOutline], 1.0).radius(2.0));
			}
		}
		for line in first..=last {
			self.draw_line(canvas, line, monet[MonetRole::OnSurface], ctx);
		}
		for mark in self.marks.iter().filter(|m| is_visible(&m.range)) {
			self.draw_squiggle(canvas, &mark.range, &shown, mark.kind.color().get(monet));
		}
		if ctx.focused && self.editor.caret_visible(ctx) {
			let point = self.point_of(cursor);
			canvas.draw(RectShape::new(Rect::new(point.x - 0.5, point.y, CARET_WIDTH, cell.y), monet[MonetRole::Primary]));
		}
		canvas.pop_clip();
		self.draw_gutter(ctx, canvas, &shown);
		self.scroll_y.draw(canvas, ctx.bounds, true, ctx.theme);
		self.scroll_x.draw(canvas, self.bar_x(), false, ctx.theme);

		canvas.push_clip(ctx.bounds);
		if let Some(tip) = &self.signature {
			self.draw_tip(ctx, canvas, tip, true);
		}
		if let Some(list) = &self.list {
			self.draw_list(ctx, canvas, list);
		} else if let Some(hover) = self.hover.get() {
			let marks = self.marks.iter().filter(|m| m.range.contains(&hover.at)).map(|m| m.message.as_str());
			let mut texts: Vec<&str> = marks.collect();
			texts.extend(self.hover_tip.iter().map(|t| t.text.as_str()));
			let waited = hover.since.elapsed();
			if waited < HOVER_DELAY {
				ctx.request_redraw_after(HOVER_DELAY - waited);
			} else {
				if !hover.asked {
					self.hover.set(Some(Hover { asked: true, ..hover }));
					self.request(CodeRequest::Hover { at: hover.at });
				}
				if !texts.is_empty() {
					let at = self.hover_tip.as_ref().map_or(hover.at, |t| t.at);
					self.draw_tip(ctx, canvas, &Tip { at, text: texts.join("\n\n") }, true);
				}
			}
		}
		canvas.pop_clip();
		if self.scroll_y.is_animating() || self.scroll_x.is_animating() {
			ctx.request_layout();
			ctx.request_redraw();
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		self.bounds.set(ctx.bounds());
		let is_tap = matches!(event, InputEvent::PointerButton { state: ButtonState::Pressed, .. });
		let is_on_list = matches!(event, InputEvent::LongPress { position } if self.list_row(*position).is_some());
		let touched = self.editor.touch_point(ctx, event).filter(|_| !is_tap && !is_on_list);
		let touched = touched.map(|at| self.position_at(at));
		if self.editor.handle_touch(ctx, event, touched, true) {
			(self.touched, self.is_dragging, self.column) = (None, false, None);
			self.close_popups();
			self.reveal = Some(false);
			ctx.request_layout();
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		if self.handle_scroll(ctx, event) {
			return EventResponse::Handled;
		}
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if ctx.is_touch() {
					self.touched = Some(*position);
				} else {
					self.press(ctx, *position);
				}
			}

			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Pressed,
				position,
			} => {
				self.close_popups();
				let at = self.position_at(*position);
				if !self.selection().contains(&at) {
					self.editor.move_to(at, false);
				}
				self.request(CodeRequest::Menu { point: *position });
			}

			InputEvent::PointerMoved { position } if self.touched.is_some() => {
				if ctx.pen().is_some()
					&& let Some(from) = self.touched.take_if(|from| (*from - *position).length() >= TOUCH_SLOP) {
					self.press(ctx, from);
					self.move_to(self.position_at(*position), true);
				}
			}
			InputEvent::PointerMoved { position } if self.is_dragging => {
				self.move_to(self.position_at(*position), true);
			}
			InputEvent::PointerMoved { position } => {
				let at = self.character_at(*position);
				if self.hover.get().map(|h| h.at) == at {
					return EventResponse::Ignored;
				}
				// The tip stays while the pointer is on the same word.
				let word = |p: usize| self.editor.word_start(p);
				if let (Some(tip), Some(at)) = (&self.hover_tip, at)
					&& word(tip.at) == word(at)
				{
					return EventResponse::Ignored;
				}
				self.hover_tip = None;
				self.hover.set(at.map(|at| Hover { at, since: Instant::now(), asked: false }));
			}
			InputEvent::PointerLeft => self.hide_hover(),

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} => {
				if let Some(at) = self.touched.take() {
					self.press(ctx, at);
				}
				self.is_dragging = false;
			}
			InputEvent::PointerCancel => {
				self.touched = None;
				self.is_dragging = false;
			}
			InputEvent::FocusLost => {
				self.is_dragging = false;
				self.close_popups();
			}

			InputEvent::Click { .. } | InputEvent::FocusGained => {}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				if !self.handle_key(ctx, key_name, text.as_deref()) {
					return EventResponse::Ignored;
				}
				ctx.request_layout();
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } => {
				let line = self.line_range(self.line_of(self.cursor()));
				let position = |utf16| line.start + utf16_to_utf8_offset(&self.text()[line.clone()], utf16);
				let (start, end) = (position(*start_utf16), position(*end_utf16));
				self.editor.move_to(start, false);
				self.editor.move_to(end, start != end);
			}

			_ => return EventResponse::Ignored,
		}
		if self.reveal.is_some() {
			ctx.request_layout();
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn cursor(&self) -> Cursor {
		Cursor::Text
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let caret_at = |position| {
			let at = self.point_of(position);
			Rect::new(at.x - 0.5, at.y, CARET_WIDTH, self.cell().y)
		};
		Some(self.editor.text_selection(self.text_rect(), false, caret_at))
	}

	/// The line with the caret: the whole text would be copied after every key.
	fn ime_state(&self) -> Option<ImeState> {
		let line = self.line_range(self.line_of(self.editor.cursor()));
		let text = &self.text()[line.clone()];
		let offset = |position: usize| utf8_to_utf16_offset(text, position.clamp(line.start, line.end) - line.start);
		Some(ImeState {
			input_type: ImeInputType::Text,
			text: text.to_string(),
			sel_start: offset(self.selection().start),
			sel_end: offset(self.selection().end),
		})
	}

	fn set_property(&mut self, name: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match name {
			"text" => self.set_text(value.expect_str()?),
			"read_only" => self.editor.read_only = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?,
			"line_comment" => self.line_comment = value.expect_str()?.to_string(),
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

impl CodeEditor {
	fn bar_x(&self) -> Rect<f32> {
		let (area, bounds) = (self.text_rect(), self.bounds.get());
		Rect::new(area.x(), bounds.y(), area.width(), bounds.height())
	}

	fn handle_scroll(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> bool {
		let bar_x = self.bar_x();
		let row = self.cell().y;
		if let InputEvent::TouchScroll { delta } = event
			&& let Some(list) = self.list.as_mut().filter(|_| self.list_rect.get().is_some())
		{
			list.dragged -= delta.y;
			let rows = (list.dragged / row).trunc();
			list.dragged -= rows * row;
			list.first = list.first.saturating_add_signed(rows as isize).min(list.shown.len().saturating_sub(LIST_ROWS));
			list.selected = list.selected.clamp(list.first, (list.first + LIST_ROWS).min(list.shown.len()) - 1);
			ctx.request_redraw();
			return true;
		}
		let handled = match event {
			InputEvent::PointerScroll { delta } => {
				self.hide_hover();
				if let Some(list) = self.list.as_mut().filter(|_| self.list_rect.get().is_some()) {
					let most = list.shown.len().saturating_sub(LIST_ROWS);
					list.first = if delta.y > 0.0 { list.first.saturating_sub(1) } else { (list.first + 1).min(most) };
					list.selected = list.selected.clamp(list.first, (list.first + LIST_ROWS).min(list.shown.len()) - 1);
					ctx.request_redraw();
					return true;
				}
				let sideways = ctx.modifiers().shift || delta.x.abs() > delta.y.abs();
				if sideways {
					self.scroll_x.handle_event(ctx, event, bar_x, false)
				} else {
					self.scroll_y.handle_event(ctx, event, self.bounds.get(), true)
				}
			}
			_ if self.is_dragging && !matches!(event, InputEvent::TouchScroll { .. }) => EventResponse::Ignored,
			_ => match self.scroll_y.handle_event(ctx, event, self.bounds.get(), true) {
				EventResponse::Ignored => self.scroll_x.handle_event(ctx, event, bar_x, false),
				handled => handled,
			},
		};
		handled == EventResponse::Handled
	}
}


fn is_word(c: char) -> bool {
	c.is_alphanumeric() || c == '_'
}

fn closing(open: char) -> Option<char> {
	PAIRS.iter().find(|(o, _)| *o == open).map(|(_, c)| *c)
}

/// The column after `c`.
fn advance(column: usize, c: char) -> usize {
	if c == '\t' { (column / TAB + 1) * TAB } else { column + 1 }
}

fn columns(text: &str) -> usize {
	text.chars().filter(|c| *c != '\n').fold(0, advance)
}

/// Where a marked range is after an edit; it grows with what is typed inside it.
fn moved(range: &Range<usize>, splice: &TextSplice) -> Range<usize> {
	if splice.range.end <= range.start {
		splice.map(range.start).max(splice.range.start + splice.len)..splice.map(range.end).max(splice.range.start + splice.len)
	} else if splice.range.start >= range.end {
		range.clone()
	} else {
		let start = range.start.min(splice.range.start);
		start..(range.end.max(splice.range.end) + splice.len - splice.range.len()).max(start)
	}
}

/// How well `label` fits what was typed: at its start, inside, or only its letters in order.
fn rank(label: &str, word: &str) -> Option<u8> {
	if label.starts_with(word) {
		return Some(0);
	}
	if label.contains(word) {
		return Some(1);
	}
	let mut letters = label.chars();
	word.chars().all(|c| letters.any(|l| l == c)).then_some(2)
}

fn wrap(text: &str, width: usize) -> Vec<String> {
	let mut lines = Vec::new();
	for line in text.trim_end().lines() {
		let mut rest = line.replace('\t', "    ");
		while let Some((most, _)) = rest.char_indices().nth(width) {
			let at = rest[..most].rfind(' ').filter(|at| *at > 0).unwrap_or(most);
			let next = rest.split_off(at);
			lines.push(std::mem::replace(&mut rest, next.trim_start().to_string()));
		}
		lines.push(rest);
	}
	if lines.len() > TIP_LINES {
		lines.truncate(TIP_LINES - 1);
		lines.push("...".to_string());
	}
	lines
}


#[derive(Default)]
pub struct CodeEditorBuilder {
	inner: CodeEditor,
}

impl CodeEditorBuilder {
	pub fn text(mut self, text: impl Into<String>) -> Self {
		self.inner.set_text(text);
		self.inner.editor.move_to(0, false);
		self
	}

	pub fn read_only(mut self, read_only: bool) -> Self {
		self.inner.editor.read_only = read_only;
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size;
		self
	}

	/// The background.
	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = color.into();
		self
	}

	pub fn line_comment(mut self, token: impl Into<String>) -> Self {
		self.inner.line_comment = token.into();
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_request(mut self, callback: impl FnMut(CodeRequest) + 'static) -> Self {
		self.inner.on_request(callback);
		self
	}

	pub fn build(self) -> CodeEditor {
		self.inner
	}
}

impl From<CodeEditorBuilder> for CodeEditor {
	fn from(builder: CodeEditorBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use std::rc::Rc;

	use nimbus_core::{ObjectID, UiTree};
	use nimbus_ui::{ContextMenu, PopupItem};

	use super::*;

	struct Page {
		tree: UiTree,
		id: ObjectID,
		requests: Rc<RefCell<Vec<CodeRequest>>>,
	}

	impl Page {
		fn new(text: &str) -> Self {
			let mut tree = UiTree::new();
			let requests = Rc::new(RefCell::new(Vec::new()));
			let log = requests.clone();
			let editor = CodeEditor::builder().text(text).line_comment("//").on_request(move |r| log.borrow_mut().push(r));
			let id = tree.insert_root(editor.build());
			tree.layout_all(Vec2::new(600.0, 400.0));
			tree.set_focus(Some(id));
			Self { tree, id, requests }
		}

		fn editor(&mut self) -> &mut CodeEditor {
			self.tree.get_widget_mut(self.id).unwrap()
		}

		fn key(&mut self, keys: &str) -> &mut Self {
			let (held, key) = keys.rsplit_once('+').filter(|(_, k)| !k.is_empty()).unwrap_or(("", keys));
			let mut press = |name: &str, pressed| {
				let text = (held.is_empty() && name.chars().count() == 1).then(|| name.to_string());
				let event = InputEvent::Key { key_name: name.to_string(), text, pressed };
				self.tree.dispatch_key(&event);
			};
			held.split('+').filter(|h| !h.is_empty()).for_each(|h| press(h, true));
			press(key, true);
			held.split('+').filter(|h| !h.is_empty()).for_each(|h| press(h, false));
			self
		}

		fn write(&mut self, text: &str) -> &mut Self {
			for c in text.chars() {
				self.key(&c.to_string());
			}
			self
		}

		fn at(&mut self, position: usize) -> &mut Self {
			self.editor().select(position..position);
			self
		}

		/// The text with `|` at the caret.
		fn shown(&mut self) -> String {
			let editor = self.editor();
			let mut text = editor.text().to_string();
			text.insert(editor.cursor(), '|');
			text
		}
	}

	#[test]
	fn brackets_come_in_pairs_and_lines_are_indented() {
		let mut page = Page::new("");
		page.write("fn a(x) {").key("Enter").write("b[1]").key("Enter");
		assert_eq!(page.shown(), "fn a(x) {\n\tb[1]\n\t|\n}");
		page.write("(").key("Backspace").write("}");
		assert_eq!(page.shown(), "fn a(x) {\n\tb[1]\n}|\n}");
		let mut page = Page::new("x");
		page.write("(");
		assert_eq!(page.shown(), "(|x", "no pair in front of a word");
		page.key("shift+End").write("[");
		assert_eq!(page.editor().text(), "([x]");
		assert_eq!(page.editor().selected_text(), "x");
	}

	#[test]
	fn lines_are_indented_commented_moved_and_deleted() {
		let mut page = Page::new("a\n\tb\n\nc");
		page.editor().select(0..4);
		page.key("Tab");
		assert_eq!(page.editor().text(), "\ta\n\t\tb\n\nc");
		page.key("shift+Tab").key("ctrl+/");
		assert_eq!(page.editor().text(), "// a\n// \tb\n\nc");
		page.key("ctrl+/");
		assert_eq!(page.editor().text(), "a\n\tb\n\nc");
		page.at(0).key("alt+ArrowDown");
		assert_eq!(page.shown(), "\tb\n|a\n\nc");
		page.key("alt+ArrowUp").key("ctrl+shift+d");
		assert_eq!(page.shown(), "a\n|a\n\tb\n\nc");
		page.key("ctrl+shift+k").key("ctrl+z").key("ctrl+z").key("ctrl+z").key("ctrl+z");
		assert_eq!(page.editor().text(), "a\n\tb\n\nc");
	}

	#[test]
	fn colours_and_marks_stay_on_their_text() {
		let mut page = Page::new("let abc = 1;");
		let color = DColor::from(MonetRole::Primary);
		let span = |range| CodeSpan { range, color, is_text: false };
		page.editor().set_spans(vec![span(0..3), span(4..7), span(10..11)]);
		page.at(5).write("x").at(0).key("Enter");
		let ranges: Vec<_> = page.editor().spans.iter().map(|s| s.range.clone()).collect();
		assert_eq!(ranges, [1..4, 5..9, 12..13]);
		page.editor().edit(vec![(5..9, String::new())]);
		assert_eq!(page.editor().spans.len(), 2);
	}

	#[test]
	fn completions_follow_the_word() {
		let mut page = Page::new("");
		page.write("ve");
		assert_eq!(page.requests.borrow()[0], CodeRequest::Complete { at: 1, typed: Some('v') });
		let items = ["Value", "vec3", "vec2", "move"].map(|l| Completion { label: l.into(), insert: l.into(), ..Default::default() });
		page.editor().set_completions(1, items.to_vec());
		let labels = |page: &mut Page| {
			let list = page.editor().list.as_ref().map(|l| l.shown.iter().map(|i| l.all[*i].label.clone()).collect::<Vec<_>>());
			list.unwrap_or_default()
		};
		assert_eq!(labels(&mut page), ["vec3", "vec2", "move", "Value"]);
		page.write("c");
		assert_eq!(labels(&mut page), ["vec3", "vec2"]);
		page.key("ArrowDown").key("Enter");
		assert_eq!(page.shown(), "vec2|");
		assert!(page.editor().list.is_none());
		page.write(" ").editor().set_completions(1, items.to_vec());
		assert!(page.editor().list.is_none(), "the answer came too late");
	}

	#[test]
	fn finds_and_replaces() {
		let mut page = Page::new("Foo foo\nfoo");
		assert_eq!(page.editor().set_find("foo", true), 2);
		assert_eq!(page.editor().set_find("foo", false), 3);
		assert!(page.editor().find_step(true, true));
		assert_eq!(page.editor().find_state(), (1, 3));
		page.key("shift+F3");
		assert_eq!(page.editor().find_state(), (3, 3));
		page.key("F3").editor().replace_match("bar");
		assert_eq!(page.editor().text(), "bar foo\nfoo");
		assert_eq!(page.editor().replace_all_matches("ş"), 2);
		assert_eq!(page.editor().text(), "bar ş\nş");
		page.key("ctrl+z");
		assert_eq!(page.editor().text(), "bar foo\nfoo");
	}

	#[test]
	fn brackets_find_their_partner_outside_strings() {
		let mut page = Page::new("f(\")\", (1))");
		let color = DColor::from(MonetRole::Primary);
		page.editor().set_spans(vec![CodeSpan { range: 2..5, color, is_text: true }]);
		page.at(1);
		assert_eq!(page.editor().brackets(), Some((1, 10)));
		page.at(11);
		assert_eq!(page.editor().brackets(), Some((10, 1)));
	}

	#[test]
	fn up_and_down_keep_the_column_over_tabs() {
		let mut page = Page::new("\tabc\nx\nabcdefgh");
		page.at(3).key("ArrowDown").key("ArrowDown");
		assert_eq!(page.shown(), "\tabc\nx\nabcdef|gh");
		page.key("Home").key("ArrowUp").key("ArrowUp").key("Home");
		assert_eq!(page.shown(), "\t|abc\nx\nabcdefgh");
		page.key("Home");
		assert_eq!(page.editor().cursor(), 0);
	}

	#[test]
	fn a_right_click_moves_the_caret_and_asks_for_a_menu() {
		let mut page = Page::new("one two");
		page.at(5);
		let point = page.editor().caret_point() - Vec2::new(0.0, 4.0);
		page.at(0);
		page.tree.dispatch_pointer_button(MouseButton::Right, ButtonState::Pressed, point);
		assert_eq!(page.shown(), "one t|wo");
		assert_eq!(*page.requests.borrow(), [CodeRequest::Menu { point }]);
	}

	#[test]
	fn ten_thousand_lines_stay_fast() {
		let line = "\tlet value: f32 = compute(1.0, \"text\") + 2.0; // words\n";
		let mut page = Page::new(&line.repeat(10_000));
		let color = DColor::from(MonetRole::Primary);
		let spans = (0..60_000).map(|i| CodeSpan { range: i * 9..i * 9 + 5, color, is_text: false }).collect();
		page.editor().set_spans(spans);
		page.at(line.len() * 5_000);
		let start = Instant::now();
		for _ in 0..50 {
			page.write("a");
			page.tree.layout_all(Vec2::new(600.0, 400.0));
		}
		let each = start.elapsed() / 50;
		println!("a key in 10,000 lines: {each:?}");
		assert!(each < Duration::from_millis(if cfg!(debug_assertions) { 120 } else { 5 }), "{each:?}");
	}

	#[test]
	fn a_menu_that_a_press_opens_keeps_the_focus() {
		let mut tree = UiTree::new();
		let tasks = tree.task_queue.clone();
		let editor = CodeEditor::builder().text("a").on_request(move |_| {
			tasks.push_tree(|tree| {
				ContextMenu::open(tree, Vec2::new(10.0, 10.0), vec![PopupItem::builder().text("Copy").action("copy").build()], |_: String| {});
			});
		});
		tree.insert_root(editor.build());
		tree.layout_all(Vec2::new(400.0, 300.0));
		tree.dispatch_pointer_button(MouseButton::Right, ButtonState::Pressed, Vec2::new(100.0, 10.0));
		tree.process_tasks();
		assert_eq!(tree.roots.len(), 2);
		tree.dispatch_key(&InputEvent::Key { key_name: "Escape".into(), text: None, pressed: true });
		tree.process_tasks();
		assert_eq!(tree.roots.len(), 1);
	}
	#[test]
	fn a_finger_selects_words_and_drags_the_ends() {
		let mut page = Page::new("let abc = 1;\nlet b = 2;");
		let point = |page: &mut Page, at| page.editor().point_of(at) + Vec2::new(1.0, 5.0);
		let word = point(&mut page, 5);
		page.tree.dispatch_key(&InputEvent::LongPress { position: word });
		assert_eq!(page.editor().selected_text(), "abc");
		let end = point(&mut page, 18);
		page.tree.dispatch_key(&InputEvent::MoveTextHandle { handle: nimbus_core::TextHandle::End, position: end });
		assert_eq!(page.editor().selected_text(), "abc = 1;\nlet b");
		let selection = page.editor().text_selection().unwrap();
		assert!(selection.start.y() < selection.end.y() && !selection.is_caret);
	}
}
