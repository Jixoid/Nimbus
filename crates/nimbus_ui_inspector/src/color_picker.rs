// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, ObjectID, PropertyCtx, PropertyError, PropertyValue, TextSelection, UiTree, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::MonetRole;
use nimbus_ui::{LineStyle, TextEdit, TextEditor};


const AREA: f32 = 120.0;
const BAR: f32 = 16.0;
const HEX: f32 = 28.0;
const SWATCH: f32 = 20.0;
const GAP: f32 = 6.0;
const STYLE: LineStyle = LineStyle { font: None, font_size: 13.0, mask: None };


pub(crate) fn draw_color(canvas: &mut Canvas2D, rect: Rect<f32>, color: Color, border: Color, width: f32) {
	if color.a < 1.0 {
		let half = rect.size() * 0.5;
		canvas.draw(RectShape::new(rect, Color::rgb(0.55, 0.55, 0.55)));
		canvas.draw(RectShape::new(Rect::new(rect.x(), rect.y(), half.x, half.y), Color::rgb(0.8, 0.8, 0.8)));
		canvas.draw(RectShape::new(Rect::new(rect.x() + half.x, rect.y() + half.y, half.x, half.y), Color::rgb(0.8, 0.8, 0.8)));
	}
	canvas.draw(RectShape::new(rect, color).border(border, width));
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum Part {
	Area,
	Hue,
	Alpha,
	Swatches,
	Hex,
}

/// Saturation from left to right and brightness from bottom to top, a bar of hues, and what is turned on of an alpha bar,
/// colours to pick from and a hex field.
///
/// `on_changed` gets each colour of a drag, `on_submit` the one it ends with.
pub struct ColorPicker {
	color: Color,
	/// Kept, for a gray has none.
	hue: f32,
	pub alpha: bool,
	pub hex: bool,
	pub swatches: Vec<Color>,
	pub on_changed: Option<MethodCallback>,
	pub on_submit: Option<MethodCallback>,
	drag: Option<Part>,
	/// The last submitted colour.
	submitted: Color,
	editor: TextEditor,
	is_typing: bool,
	scroll_x: Cell<f32>,
	/// Where it was drawn.
	bounds: Cell<Rect<f32>>,
}

impl Default for ColorPicker {
	fn default() -> Self {
		let mut picker = Self {
			color: Color::WHITE,
			hue: 0.0,
			alpha: false,
			hex: true,
			swatches: Vec::new(),
			on_changed: None,
			on_submit: None,
			drag: None,
			submitted: Color::WHITE,
			editor: TextEditor::new(""),
			is_typing: false,
			scroll_x: Cell::new(0.0),
			bounds: Cell::new(Rect::ZERO),
		};
		picker.set_value(Color::WHITE);
		picker
	}
}

impl ColorPicker {
	pub fn builder() -> ColorPickerBuilder {
		ColorPickerBuilder::default()
	}

	pub fn value(&self) -> Color {
		self.color
	}

	/// Shows `color` without a callback.
	pub fn set_value(&mut self, color: Color) {
		self.show(color);
		self.submitted = color;
	}

	fn show(&mut self, color: Color) {
		let (hue, saturation, _) = color.to_hsv();
		if saturation > 0.0 {
			self.hue = hue;
		}
		self.color = color;
		if !self.is_typing {
			self.editor.set_text(color.to_hex(self.alpha));
		}
	}

	fn change(&mut self, color: Color) {
		if color == self.color {
			return;
		}
		self.show(color);
		if let Some(call) = &self.on_changed {
			call.call1(color);
		}
	}

	fn submit(&mut self) {
		if self.color != self.submitted {
			self.submitted = self.color;
			if let Some(call) = &self.on_submit {
				call.call1(self.color);
			}
		}
	}

	fn columns(width: f32) -> usize {
		((width + GAP) / (SWATCH + GAP)).floor().max(1.0) as usize
	}

	fn parts(&self, width: f32) -> impl Iterator<Item = (Part, Rect<f32>)> {
		let rows = self.swatches.len().div_ceil(Self::columns(width)) as f32;
		let shown = [
			(Part::Area, AREA, true),
			(Part::Hue, BAR, true),
			(Part::Alpha, BAR, self.alpha),
			(Part::Swatches, rows * (SWATCH + GAP) - GAP, rows > 0.0),
			(Part::Hex, HEX, self.hex),
		];
		let mut y = 0.0;
		shown.into_iter().filter(|part| part.2).map(move |(part, height, _)| {
			let rect = Rect::new(0.0, y, width, height);
			y += height + GAP;
			(part, rect)
		})
	}

	fn rect(&self, bounds: Rect<f32>, part: Part) -> Option<Rect<f32>> {
		let (_, r) = self.parts(bounds.width()).find(|p| p.0 == part)?;
		Some(Rect::new(bounds.x(), bounds.y() + r.y(), r.width(), r.height()))
	}

	fn hex_text(field: Rect<f32>) -> Rect<f32> {
		Rect::new(field.x() + 8.0, field.y(), field.width() - field.height() - 8.0, field.height())
	}

	fn swatch(area: Rect<f32>, i: usize) -> Rect<f32> {
		let columns = Self::columns(area.width());
		let step = SWATCH + GAP;
		Rect::new(area.x() + (i % columns) as f32 * step, area.y() + (i / columns) as f32 * step, SWATCH, SWATCH)
	}

	fn pick(&mut self, bounds: Rect<f32>, part: Part, at: Vec2<f32>) {
		let Some(rect) = self.rect(bounds, part) else { return };
		let x = ((at.x - rect.x()) / rect.width().max(1.0)).clamp(0.0, 1.0);
		let y = ((at.y - rect.y()) / rect.height().max(1.0)).clamp(0.0, 1.0);
		let (_, s, v) = self.color.to_hsv();
		let mut color = match part {
			Part::Area => Color::from_hsv(self.hue, x, 1.0 - y),
			Part::Hue => {
				self.hue = x * 359.9;
				Color::from_hsv(self.hue, s, v)
			}
			_ => self.color,
		};
		color.a = if part == Part::Alpha { x } else { self.color.a };
		let hue = self.hue;
		self.change(color);
		self.hue = hue;
	}

	fn press(&mut self, ctx: &EventCtx, at: Vec2<f32>) {
		let bounds = ctx.bounds();
		let Some(part) = self.parts(bounds.width()).find(|(part, _)| self.rect(bounds, *part).is_some_and(|r| r.contains_point(at))) else { return };
		self.is_typing = part.0 == Part::Hex;
		match part.0 {
			Part::Swatches => {
				let Some(area) = self.rect(bounds, Part::Swatches) else { return };
				if let Some(i) = (0..self.swatches.len()).find(|&i| Self::swatch(area, i).contains_point(at)) {
					self.change(self.swatches[i]);
					self.submit();
				}
			}
			Part::Hex => {
				let Some(field) = self.rect(bounds, Part::Hex) else { return };
				let at = self.editor.position_at(at.x, Self::hex_text(field), &STYLE, self.scroll_x.get());
				self.editor.press(at, ctx.click_count(), ctx.modifiers().shift);
			}
			part => {
				self.drag = Some(part);
				self.pick(bounds, part, at);
			}
		}
	}

	fn end_typing(&mut self) {
		self.is_typing = false;
		self.editor.set_text(self.color.to_hex(self.alpha));
		self.submit();
	}

	fn typed(&mut self) {
		let text = self.editor.text().trim().trim_start_matches('#');
		if let Some(mut color) = Color::parse(&format!("#{text}")) {
			if !self.alpha {
				color.a = self.color.a;
			}
			self.change(color);
		}
	}
}

impl Widget for ColorPicker {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = constraints.max_size().x;
		let width = if width.is_finite() { width } else { 220.0 };
		let height = self.parts(width).last().map_or(0.0, |(_, rect)| rect.max.y);
		constraints.constrain(Vec2::new(width, height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		const COLUMNS: usize = 32;
		const ROWS: usize = 16;
		self.bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;
		let (_, s, v) = self.color.to_hsv();
		for (part, _) in self.parts(ctx.bounds.width()) {
			let Some(r) = self.rect(ctx.bounds, part) else { continue };
			let strip = |canvas: &mut Canvas2D, color: &dyn Fn(f32) -> Color| {
				let n = COLUMNS * 2;
				for x in 0..n {
					let [from, to] = [x, x + 1].map(|x| (r.x() + x as f32 * r.width() / n as f32).round());
					let piece = Rect::new(from, r.y(), to - from, r.height());
					canvas.draw(RectShape::new(piece, color((x as f32 + 0.5) / n as f32)));
				}
			};
			let handle = |canvas: &mut Canvas2D, at: f32| {
				let bar = Rect::new(r.x() + at * r.width() - 2.0, r.y() - 1.0, 4.0, r.height() + 2.0);
				canvas.draw(RectShape::new(bar, Color::WHITE).border(Color::BLACK, 1.0));
			};
			match part {
				Part::Area => {
					let (w, h) = (r.width() / COLUMNS as f32, r.height() / ROWS as f32);
					for y in 0..ROWS {
						for x in 0..COLUMNS {
							let color = Color::from_hsv(self.hue, x as f32 / (COLUMNS - 1) as f32, 1.0 - y as f32 / (ROWS - 1) as f32);
							canvas.draw(RectShape::new(Rect::new(r.x() + x as f32 * w, r.y() + y as f32 * h, w + 0.5, h + 0.5), color));
						}
					}
					let at = Vec2::new(r.x() + s * r.width(), r.y() + (1.0 - v) * r.height());
					for (grow, color) in [(6.0, Color::BLACK), (5.0, Color::WHITE)] {
						let dot = Rect::new(at.x - grow, at.y - grow, grow * 2.0, grow * 2.0);
						canvas.draw(RectShape::new(dot, Color::TRANSPARENT).radius(grow).border(color, 1.5));
					}
				}
				Part::Hue => {
					strip(canvas, &|x| Color::from_hsv(x * 360.0, 1.0, 1.0));
					handle(canvas, self.hue / 360.0);
				}
				Part::Alpha => {
					let size = r.height() * 0.5;
					for i in 0..(r.width() / size).ceil() as usize {
						let x = i as f32 * size;
						let (width, y) = (size.min(r.width() - x), (i % 2) as f32 * size);
						canvas.draw(RectShape::new(Rect::new(r.x() + x, r.y(), width, r.height()), Color::rgb(0.55, 0.55, 0.55)));
						canvas.draw(RectShape::new(Rect::new(r.x() + x, r.y() + y, width, size), Color::rgb(0.8, 0.8, 0.8)));
					}
					strip(canvas, &|x| Color::new(self.color.r, self.color.g, self.color.b, x));
					handle(canvas, self.color.a.clamp(0.0, 1.0));
				}
				Part::Swatches => {
					for (i, color) in self.swatches.iter().enumerate() {
						let is_on = *color == self.color;
						let (role, width) = if is_on { (MonetRole::Primary, 3.0) } else { (MonetRole::SurfaceOutline, 1.0) };
						draw_color(canvas, Self::swatch(r, i), *color, monet[role], width);
					}
				}
				Part::Hex => {
					let role = if self.is_typing && ctx.focused { MonetRole::Primary } else { MonetRole::SurfaceOutline };
					canvas.draw(RectShape::new(r, monet[MonetRole::SurfaceContainerLowest]).radius(ctx.theme.radius.small).border(monet[role], 1.0));
					let chip = Rect::new(r.max.x - r.height() + 5.0, r.y() + 5.0, r.height() - 10.0, r.height() - 10.0);
					draw_color(canvas, chip, self.color, monet[MonetRole::SurfaceOutline], 1.0);
					let text = Self::hex_text(r);
					let mut own = ctx.with_bounds(text);
					own.focused &= self.is_typing;
					self.editor.draw_line(&own, canvas, text, &STYLE, &self.scroll_x);
				}
			}
		}
	}

	fn cursor(&self) -> Cursor {
		Cursor::Crosshair
	}

	fn focusable(&self) -> bool {
		self.hex
	}

	fn takes_focus_on_press(&self) -> bool {
		self.hex
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let field = self.rect(self.bounds.get(), Part::Hex).filter(|_| self.is_typing)?;
		let area = Self::hex_text(field);
		let caret_at = |position| self.editor.caret_in_line(position, area, &STYLE, self.scroll_x.get());
		Some(self.editor.text_selection(area, false, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		self.is_typing.then(|| self.editor.ime_state(ImeInputType::Text))
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		self.drag.is_some()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let is_press = matches!(event, InputEvent::PointerButton { state: ButtonState::Pressed, .. });
		let field = self.rect(ctx.bounds(), Part::Hex).unwrap_or_default();
		let touched = self.editor.touch_point(ctx, event);
		let touched = touched.filter(|at| field.contains_point(*at) || !(is_press || matches!(event, InputEvent::LongPress { .. })));
		let touched = touched.map(|at| self.editor.position_at(at.x, Self::hex_text(field), &STYLE, self.scroll_x.get()));
		if self.editor.handle_touch(ctx, event, touched, true) {
			self.is_typing |= !is_press;
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		match event {
			InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Pressed, position } => self.press(ctx, *position),
			InputEvent::PointerMoved { position } => {
				let Some(part) = self.drag else { return EventResponse::Ignored };
				self.pick(ctx.bounds(), part, *position);
			}
			InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Released, .. } => {
				if self.drag.take().is_some() {
					self.submit();
				}
			}
			InputEvent::PointerCancel => {
				if self.drag.take().is_some() {
					self.change(self.submitted);
				}
			}
			InputEvent::FocusGained => self.is_typing |= ctx.focus_visible(),
			InputEvent::FocusLost => self.end_typing(),
			InputEvent::Key { key_name, pressed: true, .. } if key_name == "Enter" && self.is_typing => self.end_typing(),
			InputEvent::Key { key_name, text, pressed: true } if self.is_typing => {
				let accept = |_: &str, c: char| c == '#' || c.is_ascii_hexdigit();
				match self.editor.handle_key(ctx, key_name, text.as_deref(), accept) {
					TextEdit::Changed => self.typed(),
					TextEdit::Ignored => return EventResponse::Ignored,
					_ => {}
				}
			}
			InputEvent::ImeSetSelection { start_utf16, end_utf16 } => self.editor.set_ime_selection(*start_utf16, *end_utf16),
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.set_value(value.expect_color(&ctx.theme.monet)?),
			"alpha" => {
				self.alpha = value.expect_bool()?;
				self.show(self.color);
			}
			"hex" => self.hex = value.expect_bool()?,
			"swatches" => {
				self.swatches = value.expect_array()?.iter().map(|color| color.expect_color(&ctx.theme.monet)).collect::<Result<_, _>>()?;
			}
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_submit")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => self.on_changed = Some(callback),
			"on_submit" => self.on_submit = Some(callback),
			_ => return false,
		}
		true
	}
}


#[derive(Default)]
pub struct ColorPickerBuilder {
	inner: ColorPicker,
}

impl ColorPickerBuilder {
	pub fn value(mut self, color: Color) -> Self {
		self.inner.set_value(color);
		self
	}

	pub fn alpha(mut self, alpha: bool) -> Self {
		self.inner.alpha = alpha;
		self.inner.show(self.inner.color);
		self
	}

	pub fn hex(mut self, hex: bool) -> Self {
		self.inner.hex = hex;
		self
	}

	pub fn swatches(mut self, colors: Vec<Color>) -> Self {
		self.inner.swatches = colors;
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_submit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_submit = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> ColorPicker {
		self.inner
	}
}


const POPUP_WIDTH: f32 = 240.0;
const POPUP_PADDING: f32 = 12.0;

/// Shows a [`ColorPicker`] beside `anchor`, until a press outside of it or Escape.
pub fn open_color_popup(tree: &mut UiTree, anchor: Rect<f32>, picker: ColorPicker) -> ObjectID {
	let popup = ColorPopup { anchor, card: Rect::ZERO, return_focus: tree.focused_node };
	let id = tree.insert_root(popup);
	tree.insert_child(id, picker);
	tree.set_focus(Some(id));
	tree.needs_layout = true;
	tree.needs_redraw = true;
	id
}

struct ColorPopup {
	anchor: Rect<f32>,
	card: Rect<f32>,
	return_focus: Option<ObjectID>,
}

impl ColorPopup {
	fn close(&self, ctx: &EventCtx) {
		let (id, focus) = (ctx.node_id(), self.return_focus);
		ctx.task_queue().push_tree(move |tree: &mut UiTree| {
			// First, as the picker submits what was typed when it loses the focus.
			tree.set_focus(focus.filter(|id| tree.node(*id).is_some()));
			tree.remove(id);
			tree.needs_redraw = true;
		});
	}
}

impl Widget for ColorPopup {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(constraints.max_size());
		let width = POPUP_WIDTH.min(size.x - 8.0);
		let mut room = BoxConstraints::unbounded();
		room.max_width = width - POPUP_PADDING * 2.0;
		for child in ctx.children() {
			let height = ctx.layout_child(child, room).y + POPUP_PADDING * 2.0;
			let x = self.anchor.x().min(size.x - width - 4.0).max(4.0);
			let below = self.anchor.max.y + 4.0;
			let y = if below + height <= size.y - 4.0 { below } else { (self.anchor.y() - 4.0 - height).max(4.0) };
			self.card = Rect::new(x, y, width, height);
			ctx.set_child_position(child, Vec2::new(x + POPUP_PADDING, y + POPUP_PADDING));
		}
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		canvas.draw(
			RectShape::new(self.card, monet[MonetRole::SurfaceContainerHigh])
				.radius(ctx.theme.radius.medium)
				.shadow(Color::new(0.0, 0.0, 0.0, 0.4), Vec2::new(0.0, 4.0), 14.0)
				.border(monet[MonetRole::SurfaceOutlineVariant], ctx.theme.stroke.thin),
		);
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } if !self.card.contains_point(*position) => self.close(ctx),
			InputEvent::Key { key_name, pressed: true, .. } if key_name == "Escape" => self.close(ctx),
			InputEvent::Key { .. } | InputEvent::FocusGained | InputEvent::FocusLost => return EventResponse::Ignored,
			_ => {}
		}
		EventResponse::Handled
	}
}


/// A colour that opens a [`ColorPicker`] in a popup.
#[derive(Default)]
pub struct ColorEdit {
	pub color: Color,
	pub alpha: bool,
	pub swatches: Vec<Color>,
	pub on_changed: Option<MethodCallback>,
	pub on_submit: Option<MethodCallback>,
}

impl ColorEdit {
	fn open(ctx: &EventCtx) {
		let (id, bounds) = (ctx.node_id(), ctx.bounds());
		ctx.task_queue().push_tree(move |tree: &mut UiTree| {
			let tasks = tree.task_queue.clone();
			let Some(edit) = tree.get_widget::<Self>(id) else { return };
			let changed = edit.on_changed.clone();
			let mut picker = ColorPicker::builder().value(edit.color).alpha(edit.alpha).swatches(edit.swatches.clone()).on_changed(move |color: Color| {
				tasks.push_tree(move |tree: &mut UiTree| {
					if let Some(edit) = tree.get_widget_mut::<Self>(id) {
						edit.color = color;
					}
					tree.needs_redraw = true;
				});
				if let Some(call) = &changed {
					call.call1(color);
				}
			});
			picker.inner.on_submit = edit.on_submit.clone();
			open_color_popup(tree, bounds, picker.build());
		});
	}
}

impl Widget for ColorEdit {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Button, ""))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(48.0, 26.0))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		draw_color(canvas, ctx.bounds, self.color, ctx.theme.monet[MonetRole::SurfaceOutline], 1.0);
	}

	fn cursor(&self) -> Cursor {
		Cursor::Pointer
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::Click { .. } => Self::open(ctx),
			InputEvent::Key { key_name, pressed: true, .. } if matches!(key_name.as_str(), "Enter" | "Space" | " ") => Self::open(ctx),
			InputEvent::PointerButton { button: MouseButton::Left, .. } => {}
			_ => return EventResponse::Ignored,
		}
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.color = value.expect_color(&ctx.theme.monet)?,
			"alpha" => self.alpha = value.expect_bool()?,
			"swatches" => {
				self.swatches = value.expect_array()?.iter().map(|color| color.expect_color(&ctx.theme.monet)).collect::<Result<_, _>>()?;
			}
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_submit")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => self.on_changed = Some(callback),
			"on_submit" => self.on_submit = Some(callback),
			_ => return false,
		}
		true
	}
}


#[cfg(test)]
mod tests {
	use std::cell::RefCell;
	use std::rc::Rc;

	use super::*;

	type Log = Rc<RefCell<Vec<(&'static str, String)>>>;

	fn logging(log: &Log) -> ColorPicker {
		let (changed, submitted) = (Rc::clone(log), Rc::clone(log));
		ColorPicker::builder()
			.value(Color::rgb(1.0, 0.0, 0.0))
			.swatches(vec![Color::rgb(0.0, 0.0, 1.0)])
			.on_changed(move |c: Color| changed.borrow_mut().push(("changed", c.to_hex(false))))
			.on_submit(move |c: Color| submitted.borrow_mut().push(("submit", c.to_hex(false))))
			.build()
	}

	fn press(tree: &mut UiTree, at: Vec2<f32>, state: ButtonState) {
		tree.dispatch_pointer_move(at);
		tree.dispatch_pointer_button(MouseButton::Left, state, at);
		tree.process_tasks();
	}

	fn center(tree: &UiTree, id: ObjectID, part: Part) -> Vec2<f32> {
		tree.get_widget::<ColorPicker>(id).unwrap().rect(tree.bounds(id), part).unwrap().center()
	}

	#[test]
	fn a_drag_submits_once() {
		let (mut tree, log) = (UiTree::new(), Log::default());
		let id = tree.insert_root(logging(&log));
		tree.layout_all(Vec2::new(240.0, 300.0));
		let at = tree.bounds(id).min;
		press(&mut tree, at + Vec2::new(0.0, 0.0), ButtonState::Pressed);
		tree.dispatch_pointer_move(at + Vec2::new(0.0, AREA));
		press(&mut tree, at + Vec2::new(0.0, AREA), ButtonState::Released);
		assert_eq!(*log.borrow(), [("changed", "#FFFFFF".into()), ("changed", "#000000".into()), ("submit", "#000000".into())]);
	}

	#[test]
	fn a_gray_keeps_the_hue() {
		let mut picker = ColorPicker::builder().value(Color::rgb(0.0, 1.0, 0.0)).build();
		picker.change(Color::rgb(0.5, 0.5, 0.5));
		assert_eq!(picker.hue, 120.0);
	}

	#[test]
	fn swatches_and_the_hex_field_choose() {
		let (mut tree, log) = (UiTree::new(), Log::default());
		let id = tree.insert_root(logging(&log));
		tree.layout_all(Vec2::new(240.0, 300.0));
		let area = tree.get_widget::<ColorPicker>(id).unwrap().rect(tree.bounds(id), Part::Swatches).unwrap();
		press(&mut tree, area.min + Vec2::new(4.0, 4.0), ButtonState::Pressed);
		assert_eq!(*log.borrow(), [("changed", "#0000FF".into()), ("submit", "#0000FF".into())]);
		log.borrow_mut().clear();

		assert!(tree.get_widget::<ColorPicker>(id).unwrap().ime_state().is_none());
		let hex = center(&tree, id, Part::Hex);
		press(&mut tree, hex, ButtonState::Pressed);
		press(&mut tree, hex, ButtonState::Released);
		tree.get_widget_mut::<ColorPicker>(id).unwrap().editor.select_all();
		tree.dispatch_key(&InputEvent::Key { key_name: "Paste".into(), text: Some("#00ff00".into()), pressed: true });
		tree.dispatch_key(&InputEvent::Key { key_name: "Enter".into(), text: None, pressed: true });
		assert_eq!(*log.borrow().last().unwrap(), ("submit", "#00FF00".into()));
	}

	#[test]
	fn a_popup_fits_the_window_and_closes_beside_it() {
		let (mut tree, log) = (UiTree::new(), Log::default());
		let popup = open_color_popup(&mut tree, Rect::new(380.0, 280.0, 20.0, 20.0), logging(&log));
		tree.layout_all(Vec2::new(400.0, 300.0));
		let card = tree.get_widget::<ColorPopup>(popup).unwrap().card;
		assert!(card.x() >= 0.0 && card.y() >= 0.0 && card.max.x <= 400.0 && card.max.y <= 300.0, "{card:?}");
		press(&mut tree, card.center(), ButtonState::Pressed);
		press(&mut tree, card.center(), ButtonState::Released);
		assert!(tree.node(popup).is_some());
		press(&mut tree, Vec2::new(2.0, 2.0), ButtonState::Pressed);
		assert!(tree.node(popup).is_none());
	}

	#[test]
	fn a_finger_that_rests_selects_in_the_hex_field_only() {
		let mut tree = UiTree::new();
		let id = tree.insert_root(logging(&Log::default()));
		tree.layout_all(Vec2::new(240.0, 300.0));
		tree.set_focus(Some(id));
		let area = center(&tree, id, Part::Area);
		tree.dispatch_key(&InputEvent::LongPress { position: area });
		assert!(!tree.get_widget::<ColorPicker>(id).unwrap().is_typing);
		let mut field = center(&tree, id, Part::Hex);
		field.x = tree.bounds(id).x() + 30.0;
		tree.dispatch_key(&InputEvent::LongPress { position: field });
		let picker = tree.get_widget::<ColorPicker>(id).unwrap();
		assert_eq!((picker.is_typing, picker.editor.selected_text()), (true, "FF0000"));
	}
}
