// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{Role, Semantics};
use nimbus_core::{BoxConstraints, ButtonState, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, LayoutCtx, MouseButton, ObjectID, TextSelection, UiTree, Widget};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, RectShape, TextShape};
use nimbus_theme::MonetRole;
use nimbus_ui::{LineStyle, ScrollState, TextEdit, TextEditor};


const STYLE: LineStyle = LineStyle { font: None, font_size: 16.0, mask: None };
const HEAD: f32 = 46.0;
const FOOT: f32 = 62.0;
const SIDE: f32 = 160.0;
const ROW: f32 = 28.0;
const MARGIN: f32 = 5.0;
/// More results are not listed.
const MOST: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerItem {
	/// What `on_choose` gets.
	pub id: String,
	pub title: String,
	pub category: String,
	/// Shown below the list for the chosen item, and searched.
	pub about: String,
	/// At the right of the row, such as a shortcut.
	pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
	/// Of the category of this item.
	Heading(usize),
	Item(usize),
}

/// A window to find one of many items by a part of its name.
///
/// It is a plain list where a press chooses, or with an [`action`](Self::action) one with categories at the left and the
/// description of the current item below.
pub struct SearchPicker {
	items: Vec<PickerItem>,
	/// Shown in the empty field.
	pub hint: String,
	/// The text of the button that chooses the current item.
	pub action: Option<String>,
	pub size: Vec2<f32>,
	on_choose: Box<dyn Fn(&str)>,
	categories: Vec<String>,
	category: usize,
	rows: Vec<Row>,
	current: usize,
	scroll: ScrollState,
	/// What a finger pressed, until it is lifted there.
	touched: Option<Vec2<f32>>,
	hovered: Option<Vec2<f32>>,
	/// A phone shows its keyboard, which would cover the list from the start.
	is_typing: bool,
	editor: TextEditor,
	scroll_x: Cell<f32>,
	card: Rect<f32>,
}

impl SearchPicker {
	/// `items` are listed in their order; those of a category have to be together. `on_choose` gets the id of the chosen one.
	pub fn new(items: Vec<PickerItem>, on_choose: impl Fn(&str) + 'static) -> Self {
		let mut categories = vec![nimbus_i18n::own("nimbus-all", "All")];
		categories.extend(items.iter().map(|item| item.category.clone()));
		categories.dedup();
		let mut picker = Self {
			items,
			hint: nimbus_i18n::own("nimbus-search", "Search..."),
			action: None,
			size: Vec2::new(640.0, 400.0),
			on_choose: Box::new(on_choose),
			categories,
			category: 0,
			rows: Vec::new(),
			current: 0,
			scroll: ScrollState::new(),
			touched: None,
			hovered: None,
			is_typing: true,
			editor: TextEditor::new(""),
			scroll_x: Cell::new(0.0),
			card: Rect::ZERO,
		};
		picker.list();
		picker
	}

	pub fn hint(mut self, hint: impl Into<String>) -> Self {
		self.hint = hint.into();
		self
	}

	pub fn action(mut self, action: impl Into<String>) -> Self {
		self.action = Some(action.into());
		self.list();
		self
	}

	pub fn size(mut self, size: Vec2<f32>) -> Self {
		self.size = size;
		self
	}

	/// Shows it over everything else, until a choice, a press beside it or Escape.
	pub fn open(mut self, tree: &mut UiTree) -> ObjectID {
		self.is_typing = !tree.is_touch;
		let id = tree.insert_root(self);
		tree.set_focus(Some(id));
		tree.needs_layout = true;
		tree.needs_redraw = true;
		id
	}

	pub fn items(&self) -> &[PickerItem] {
		&self.items
	}

	pub fn search(&mut self, text: &str) {
		self.editor = TextEditor::new(text);
		self.list();
	}

	/// The item that Enter chooses.
	pub fn current(&self) -> Option<&PickerItem> {
		match self.rows.get(self.current)? {
			Row::Item(i) => self.items.get(*i),
			Row::Heading(_) => None,
		}
	}

	/// Lists what fits the search text, in all categories, or the chosen category.
	fn list(&mut self) {
		let search = self.editor.text().trim().to_lowercase();
		let category = &self.categories[self.category];
		self.rows.clear();
		if search.is_empty() {
			let mut last = "";
			for (i, item) in self.items.iter().enumerate().filter(|(_, item)| self.category == 0 || item.category == *category) {
				if self.action.is_some() && self.category == 0 && item.category != last {
					self.rows.push(Row::Heading(i));
					last = &item.category;
				}
				self.rows.push(Row::Item(i));
			}
		} else {
			let mut found: Vec<_> = self.items.iter().enumerate().filter_map(|(i, item)| Some((rank(item, &search)?, &item.title, i))).collect();
			found.sort_unstable();
			self.rows.extend(found.into_iter().take(MOST).map(|(.., i)| Row::Item(i)));
		}
		self.current = self.rows.iter().position(|r| matches!(r, Row::Item(_))).unwrap_or(0);
		self.scroll.snap_to(0.0);
	}

	fn is_searching(&self) -> bool {
		!self.editor.text().trim().is_empty()
	}

	fn field(&self) -> Rect<f32> {
		Rect::new(self.card.x() + 16.0, self.card.y() + 4.0, self.card.width() - 32.0, HEAD - 4.0)
	}

	fn side(&self) -> f32 {
		if self.action.is_some() { SIDE.min(self.card.width() * 0.35) } else { 0.0 }
	}

	fn category_rect(&self, i: usize) -> Rect<f32> {
		Rect::new(self.card.x() + 6.0, self.card.y() + HEAD + 6.0 + i as f32 * ROW, self.side() - 12.0, ROW)
	}

	fn category_at(&self, p: Vec2<f32>) -> Option<usize> {
		(0..self.categories.len()).find(|&i| self.action.is_some() && self.category_rect(i).contains_point(p))
	}

	/// The height of the description and the button. They give way to the list when a keyboard leaves no room.
	fn foot(&self) -> f32 {
		if self.action.is_some() && self.card.height() >= HEAD + FOOT + ROW * 3.0 { FOOT } else { 0.0 }
	}

	fn list_rect(&self) -> Rect<f32> {
		let (x, y) = (self.card.x() + self.side(), self.card.y() + HEAD + 1.0);
		Rect::new(x, y, self.card.max.x - x, (self.card.max.y - self.foot() - y).max(0.0))
	}

	fn row_rect(&self, i: usize) -> Rect<f32> {
		let list = self.list_rect();
		Rect::new(list.x() + 6.0, list.y() + MARGIN + i as f32 * ROW - self.scroll.offset, list.width() - 12.0, ROW)
	}

	fn button_rect(&self) -> Option<Rect<f32>> {
		(self.foot() > 0.0).then(|| Rect::new(self.card.max.x - 92.0, self.card.max.y - FOOT + 14.0, 78.0, 34.0))
	}

	fn row_at(&self, p: Vec2<f32>) -> Option<usize> {
		if !self.list_rect().contains_point(p) {
			return None;
		}
		(0..self.rows.len()).find(|&i| matches!(self.rows[i], Row::Item(_)) && self.row_rect(i).contains_point(p))
	}

	fn step(&mut self, by: isize) {
		let mut at = self.current as isize;
		for _ in 0..by.unsigned_abs() {
			let mut next = at + by.signum();
			while matches!(self.rows.get(next as usize), Some(Row::Heading(_))) {
				next += by.signum();
			}
			if next < 0 || next as usize >= self.rows.len() {
				break;
			}
			at = next;
		}
		self.current = at as usize;
		// The heading above the first item stays in view.
		let top = if self.current <= 1 { 0.0 } else { self.current as f32 * ROW };
		self.scroll.show(top, (self.current + 1) as f32 * ROW + MARGIN * 2.0);
	}

	fn show_category(&mut self, category: usize) {
		self.category = category;
		self.search("");
	}

	fn close(ctx: &EventCtx) {
		let id = ctx.node_id();
		ctx.task_queue().push_tree(move |tree: &mut UiTree| {
			tree.remove(id);
			tree.needs_redraw = true;
		});
	}

	fn choose(&self, ctx: &EventCtx) {
		if let Some(item) = self.current() {
			(self.on_choose)(&item.id);
			Self::close(ctx);
		}
	}

	fn press(&mut self, ctx: &EventCtx, p: Vec2<f32>) {
		if !self.card.contains_point(p) {
			Self::close(ctx);
		} else if let Some(i) = self.row_at(p) {
			self.current = i;
			if self.foot() == 0.0 || ctx.click_count() == 2 {
				self.choose(ctx);
			}
		} else if self.field().contains_point(p) {
			self.is_typing = true;
		} else if let Some(i) = self.category_at(p) {
			self.show_category(i);
		} else if self.button_rect().is_some_and(|r| r.contains_point(p)) {
			self.choose(ctx);
		}
	}
}

/// How well `item` fits `search`, the best first: at the start of its title, inside, all words, the letters in order, and
/// last the words with its description and category.
fn rank(item: &PickerItem, search: &str) -> Option<(u8, usize)> {
	let title = item.title.to_lowercase();
	if let Some(at) = title.find(search) {
		return Some(if at == 0 { (0, title.len()) } else { (1, at) });
	}
	let words = || search.split_whitespace();
	if words().all(|w| title.contains(w)) {
		return Some((2, usize::from(!words().next().is_some_and(|w| title.starts_with(w)))));
	}
	let mut letters = title.char_indices();
	let ends: Option<Vec<usize>> = search.chars().filter(|c| !c.is_whitespace()).map(|c| letters.find(|l| l.1 == c).map(|l| l.0)).collect();
	if let Some(ends) = ends {
		return Some((3, ends.last().zip(ends.first()).map_or(0, |(last, first)| last - first)));
	}
	let (about, category) = (item.about.to_lowercase(), item.category.to_lowercase());
	words().all(|w| title.contains(w) || about.contains(w) || category.contains(w)).then_some((4, 0))
}

fn wrap(text: &str, font: Font, width: f32, most: usize) -> Vec<String> {
	let mut lines: Vec<String> = Vec::new();
	for word in text.split_whitespace() {
		match lines.last_mut() {
			Some(line) if font.measure_text(&format!("{line} {word}")).0 <= width => {
				line.push(' ');
				line.push_str(word);
			}
			_ => lines.push(word.to_string()),
		}
	}
	if lines.len() > most {
		lines.truncate(most);
		lines[most - 1].push_str("...");
	}
	lines
}

impl Widget for SearchPicker {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::TextField, &self.hint).value(self.editor.text()))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(constraints.max_size());
		let mut card = Vec2::new(self.size.x.min(size.x - 24.0), self.size.y.min(size.y - 24.0));
		if self.action.is_none() {
			card.y = card.y.min(HEAD + 1.0 + self.rows.len().max(1) as f32 * ROW + MARGIN * 2.0);
		}
		// It stays where it is while a plain list gets shorter.
		let top = ((size.y - self.size.y.min(size.y - 24.0)) * 0.4).round();
		self.card = Rect::new(((size.x - card.x) * 0.5).round(), top, card.x, card.y);
		self.scroll.update(self.rows.len() as f32 * ROW + MARGIN * 2.0, self.list_rect().height());
		self.scroll.sync();
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, radius) = (&ctx.theme.monet, ctx.theme.radius);
		canvas.draw(
			RectShape::new(self.card, monet[MonetRole::SurfaceContainerHigh])
				.radius(radius.large)
				.shadow(Color::new(0.0, 0.0, 0.0, 0.5), Vec2::new(0.0, 8.0), 28.0)
				.border(monet[MonetRole::Primary], ctx.theme.stroke.thin),
		);
		let write = |canvas: &mut Canvas2D, text: &str, size: f32, x: f32, middle: f32, color: Color| {
			let font = Font::of(None, size);
			canvas.draw(TextShape::new(text, font, size, Vec2::new(x, middle - font.measure_text(text).1 * 0.5), color));
		};
		let (text, dim, line) = (monet[MonetRole::OnSurface], monet[MonetRole::OnSurfaceVariant], monet[MonetRole::SurfaceOutlineVariant]);
		let is_hovered = |r: Rect<f32>| self.hovered.is_some_and(|p| r.contains_point(p));

		let field = self.field();
		if self.editor.text().is_empty() {
			write(canvas, &self.hint, 16.0, field.x(), field.center().y, dim);
		}
		self.editor.draw_line(ctx, canvas, field, &STYLE, &self.scroll_x);
		let list = self.list_rect();
		canvas.draw(RectShape::new(Rect::new(self.card.x(), list.y() - 1.0, self.card.width(), 1.0), line));

		if self.action.is_some() {
			canvas.draw(RectShape::new(Rect::new(self.card.x(), list.max.y, self.card.width(), 1.0), line));
			canvas.draw(RectShape::new(Rect::new(list.x(), list.y(), 1.0, list.height()), line));
			canvas.push_clip(Rect::new(self.card.x(), list.y(), self.side(), list.height()));
			for (i, category) in self.categories.iter().enumerate() {
				let r = self.category_rect(i);
				let is_on = i == self.category && !self.is_searching();
				if is_on || is_hovered(r) {
					let role = if is_on { MonetRole::SurfaceContainerHighest } else { MonetRole::SurfaceContainer };
					canvas.draw(RectShape::new(r, monet[role]).radius(radius.small));
				}
				write(canvas, category, 13.0, r.x() + 10.0, r.center().y, if is_on { monet[MonetRole::Primary] } else { text });
			}
			canvas.pop_clip();
		}

		canvas.push_clip(list);
		for (i, row) in self.rows.iter().enumerate() {
			let r = self.row_rect(i);
			if r.max.y < list.y() || r.y() > list.max.y {
				continue;
			}
			match row {
				Row::Heading(item) => write(canvas, &self.items[*item].category, 11.5, r.x() + 10.0, r.center().y + 2.0, monet[MonetRole::Primary]),
				Row::Item(item) => {
					let (item, is_on) = (&self.items[*item], i == self.current);
					if is_on || is_hovered(r) {
						let role = if is_on { MonetRole::Primary } else { MonetRole::SurfaceContainerHighest };
						canvas.draw(RectShape::new(r, monet[role]).radius(radius.small));
					}
					let color = if is_on { monet[MonetRole::OnPrimary] } else { text };
					let note = if item.note.is_empty() && self.is_searching() { &item.category } else { &item.note };
					let (w, _) = Font::of(None, 11.5).measure_text(note);
					let title = Font::of(None, 13.5).fit(&item.title, r.width() - w - 40.0);
					write(canvas, &title, 13.5, r.x() + 10.0, r.center().y, color);
					let mut faint = color;
					faint.a *= 0.65;
					write(canvas, note, 11.5, r.max.x - w - 10.0, r.center().y, faint);
				}
			}
		}
		if self.rows.is_empty() {
			write(canvas, &nimbus_i18n::own("nimbus-nothing-found", "Nothing found"), 13.0, list.x() + 16.0, list.y() + MARGIN + ROW * 0.5, dim);
		}
		canvas.pop_clip();
		self.scroll.draw(canvas, list, true, ctx.theme);
		if self.scroll.is_animating() {
			ctx.request_layout();
			ctx.request_redraw();
		}

		if let (Some(item), Some(button), Some(action)) = (self.current(), self.button_rect(), &self.action) {
			let area = Rect::new(self.card.x() + 16.0, list.max.y + 8.0, button.x() - self.card.x() - 32.0, FOOT - 14.0);
			for (i, line) in wrap(&item.about, Font::of(None, 12.0), area.width(), 3).iter().enumerate() {
				write(canvas, line, 12.0, area.x(), area.y() + 16.0 * (i as f32 + 0.5), dim);
			}
			let mut fill = monet[MonetRole::Primary];
			fill.a *= if is_hovered(button) { 0.85 } else { 1.0 };
			canvas.draw(RectShape::new(button, fill).radius(radius.medium));
			let (w, _) = Font::of(None, 13.5).measure_text(action);
			write(canvas, action, 13.5, button.center().x - w * 0.5, button.center().y, monet[MonetRole::OnPrimary]);
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let area = self.field();
		let caret_at = |position| self.editor.caret_in_line(position, area, &STYLE, self.scroll_x.get());
		self.is_typing.then(|| self.editor.text_selection(area, false, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		self.is_typing.then(|| self.editor.ime_state(ImeInputType::Text))
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let list = self.list_rect();
		if self.scroll.handle_event(ctx, event, list, true) == EventResponse::Handled {
			return EventResponse::Handled;
		}
		let (field, is_press) = (self.field(), matches!(event, InputEvent::PointerButton { state: ButtonState::Pressed, .. }));
		let touched = self.editor.touch_point(ctx, event);
		let touched = touched.filter(|at| field.contains_point(*at) || !(is_press || matches!(event, InputEvent::LongPress { .. })));
		let touched = touched.map(|at| self.editor.position_at(at.x, field, &STYLE, self.scroll_x.get()));
		if self.editor.handle_touch(ctx, event, touched, true) {
			self.is_typing |= !is_press;
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		match event {
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } if ctx.is_touch() => self.touched = Some(*position),
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } => self.press(ctx, *position),
			InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Released, position } => {
				if let Some(from) = self.touched.take()
					&& (from - *position).length() < ROW
				{
					self.press(ctx, from);
				}
				self.hovered = self.hovered.filter(|_| !ctx.is_touch());
			}
			InputEvent::PointerCancel => (self.touched, self.hovered) = (None, None),
			InputEvent::PointerScroll { .. } | InputEvent::TouchScroll { .. } | InputEvent::TouchScrollEnd => {}
			InputEvent::PointerMoved { position } => self.hovered = Some(*position),
			InputEvent::PointerLeft => self.hovered = None,
			InputEvent::Key { key_name, text, pressed: true } => match key_name.as_str() {
				"Escape" => Self::close(ctx),
				"Enter" => self.choose(ctx),
				"ArrowDown" => self.step(1),
				"ArrowUp" => self.step(-1),
				"PageDown" => self.step(10),
				"PageUp" => self.step(-10),
				"Tab" if self.action.is_some() => {
					let (n, back) = (self.categories.len(), ctx.modifiers().shift);
					self.show_category((self.category + if back { n - 1 } else { 1 }) % n);
					ctx.request_layout();
				}
				_ => {
					if self.editor.handle_key(ctx, key_name, text.as_deref(), |_, _| true) == TextEdit::Changed {
						self.list();
						ctx.request_layout();
					}
				}
			},
			InputEvent::ImeSetSelection { start_utf16, end_utf16 } => self.editor.set_ime_selection(*start_utf16, *end_utf16),
			InputEvent::Click { .. } | InputEvent::FocusGained => {}
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}
}


#[cfg(test)]
mod tests {
	use std::cell::RefCell;
	use std::rc::Rc;

	use super::*;

	fn items() -> Vec<PickerItem> {
		let item = |title: &str, category: &str, about: &str| PickerItem {
			id: title.to_lowercase(),
			title: title.into(),
			category: category.into(),
			about: about.into(),
			..Default::default()
		};
		let mut items = vec![
			item("Mesh Renderer", "Rendering", "Draws a mesh."),
			item("Sun Light", "Lights", "Light from far away."),
			item("Box Collider", "Physics", "A box that others hit."),
			item("Save Scene", "Physics", ""),
		];
		items.extend((0..40).map(|i| item(&format!("Item {i:02}"), "Rest", "")));
		items
	}

	fn found(picker: &mut SearchPicker, text: &str) -> Vec<String> {
		picker.search(text);
		picker.rows.iter().filter_map(|r| if let Row::Item(i) = r { Some(picker.items[*i].title.clone()) } else { None }).collect()
	}

	#[test]
	fn a_search_covers_titles_then_descriptions() {
		let mut picker = SearchPicker::new(items(), |_| {});
		assert_eq!(found(&mut picker, "box coll"), ["Box Collider"]);
		assert_eq!(found(&mut picker, "ssc"), ["Save Scene"]);
		assert_eq!(found(&mut picker, "light"), ["Sun Light"]);
		assert_eq!(found(&mut picker, "draws rendering"), ["Mesh Renderer"]);
		assert!(found(&mut picker, "nothing like this").is_empty());
		assert!(picker.current().is_none());
	}

	#[test]
	fn keys_skip_the_headings() {
		let mut picker = SearchPicker::new(items(), |_| {}).action("Add");
		assert_eq!((picker.rows[0], picker.current), (Row::Heading(0), 1));
		picker.step(-1);
		assert_eq!(picker.current, 1);
		picker.step(1);
		assert_eq!(picker.current().unwrap().title, "Sun Light");
		picker.step(1000);
		assert_eq!(picker.current, picker.rows.len() - 1);
	}

	#[test]
	fn a_finger_scrolls_the_list_and_a_tap_chooses() {
		let (mut tree, chosen) = (UiTree::new(), Rc::new(RefCell::new(String::new())));
		let log = Rc::clone(&chosen);
		tree.is_touch = true;
		let id = SearchPicker::new(items(), move |id| *log.borrow_mut() = id.to_string()).open(&mut tree);
		let size = Vec2::new(400.0, 300.0);
		tree.layout_all(size);
		let picker = tree.get_widget::<SearchPicker>(id).unwrap();
		assert!(picker.ime_state().is_none(), "the keyboard waits for a tap on the field");
		let list = picker.list_rect();
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, list.center());
		assert_eq!(tree.dispatch_touch_scroll(list.center(), Vec2::new(0.0, -5000.0)), Some(id));
		tree.cancel_pressed();
		tree.layout_all(size);
		assert!(chosen.borrow().is_empty());
		let at = Vec2::new(list.center().x, list.max.y - 12.0);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, at);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, at);
		tree.process_tasks();
		assert_eq!(*chosen.borrow(), "item 39");
		assert!(tree.node(id).is_none());
	}

	#[test]
	fn a_finger_that_rests_selects_in_the_search_field_only() {
		let mut tree = UiTree::new();
		let id = SearchPicker::new(items(), |_| {}).open(&mut tree);
		tree.layout_all(Vec2::new(800.0, 600.0));
		let picker = tree.get_widget_mut::<SearchPicker>(id).unwrap();
		picker.search("box collider");
		picker.is_typing = false;
		let (row, field) = (picker.row_rect(0).center(), picker.field());
		tree.dispatch_key(&InputEvent::LongPress { position: row });
		assert_eq!(tree.get_widget::<SearchPicker>(id).unwrap().text_selection(), None);
		tree.dispatch_key(&InputEvent::LongPress { position: Vec2::new(field.x() + 10.0, field.center().y) });
		let picker = tree.get_widget::<SearchPicker>(id).unwrap();
		assert_eq!((picker.is_typing, picker.editor.selected_text()), (true, "box"));
	}
}
