// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	Animated, BoxConstraints, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx,
	PropertyError, PropertyValue, Role, Semantics, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::icon_button::IconDrawer;
use crate::switch::{SWITCH_SIZE, draw_switch};


const PADDING_X: f32 = 16.0;
const PADDING_Y: f32 = 12.0;
const ICON_SIZE: f32 = 24.0;
const GAP: f32 = 16.0;
const CHEVRON_SIZE: f32 = 7.0;
const DIVIDER: f32 = 1.0;


/// Rows that belong together, on one surface with lines between them and a title above.
pub struct SettingsGroup {
	pub title: String,
	pub color: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub font: Option<FontId>,
	pub font_size: f32,
	/// How high the title is with its room, and where the lines are.
	top: f32,
	dividers: Vec<f32>,
}

impl Default for SettingsGroup {
	fn default() -> Self {
		Self {
			title: String::new(),
			color: None,
			corner_radius: None,
			font: None,
			font_size: 14.0,
			top: 0.0,
			dividers: Vec::new(),
		}
	}
}

impl SettingsGroup {
	pub fn new(title: impl Into<String>) -> Self {
		Self { title: title.into(), ..Self::default() }
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.corner_radius = Some(radius);
		self
	}
}

impl Widget for SettingsGroup {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 400.0 };
		self.top = if self.title.is_empty() { 0.0 } else { (self.font_size * 1.3 + 10.0).ceil() };
		self.dividers.clear();
		let mut y = self.top;
		for (i, child) in ctx.children().into_iter().enumerate() {
			if i > 0 {
				self.dividers.push(y);
				y += DIVIDER;
			}
			let size = ctx.layout_child(child, BoxConstraints::new(width, width, 0.0, f32::INFINITY));
			ctx.set_child_position(child, Vec2::new(0.0, y));
			y += size.y;
		}
		constraints.constrain(Vec2::new(width, y))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		if !self.title.is_empty() {
			let font = Font::of(self.font, self.font_size);
			let text = font.fit(&self.title, bounds.width() - PADDING_X * 2.0);
			canvas.draw(TextShape::new(&text, font, self.font_size, bounds.min + Vec2::new(PADDING_X, 0.0), monet[MonetRole::Primary]));
		}
		let surface = Rect::new(bounds.x(), bounds.y() + self.top, bounds.width(), (bounds.height() - self.top).max(0.0));
		let color = self.color.map_or(monet[MonetRole::SurfaceContainer], |color| color.get(monet));
		canvas.draw(RectShape::new(surface, color).radius(self.corner_radius.unwrap_or(ctx.theme.radius.medium)));
		for y in &self.dividers {
			let line = Rect::new(bounds.x() + PADDING_X, bounds.y() + y, (bounds.width() - PADDING_X * 2.0).max(0.0), DIVIDER);
			canvas.draw(RectShape::new(line, monet[MonetRole::SurfaceOutlineVariant]));
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"color" => self.color = Some(value.expect_dcolor()?),
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


/// One setting: its name, what it is about, and what it is set to. That may be a text, a switch, or a child such as a
/// [`Choice`](crate::Choice), which goes below the name when it has no room beside it.
pub struct SettingsRow {
	pub title: String,
	/// Goes over as many lines as it needs.
	pub subtitle: String,
	/// What it is set to, at the right.
	pub value: String,
	pub icon: Option<IconDrawer>,
	/// A little arrow at the right, for a row that opens something.
	pub chevron: bool,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub on_click: Option<MethodCallback>,
	/// With a switch. A click anywhere on the row turns it.
	pub on_changed: Option<MethodCallback>,
	checked: Option<bool>,
	progress: Animated<f32>,
	lines: Vec<String>,
	text_size: Vec2<f32>,
	/// How high the part with the texts is, without a child below it.
	head: f32,
}

impl Default for SettingsRow {
	fn default() -> Self {
		Self {
			title: String::new(),
			subtitle: String::new(),
			value: String::new(),
			icon: None,
			chevron: false,
			font: None,
			font_size: 16.0,
			on_click: None,
			on_changed: None,
			checked: None,
			progress: Animated::new(0.0),
			lines: Vec::new(),
			text_size: Vec2::ZERO,
			head: 0.0,
		}
	}
}

impl SettingsRow {
	pub fn builder(title: impl Into<String>) -> SettingsRowBuilder {
		SettingsRowBuilder { inner: Self { title: title.into(), ..Self::default() } }
	}

	/// Whether its switch is on, if it has one.
	pub fn checked(&self) -> Option<bool> {
		self.checked
	}

	/// Gives it a switch if it has none.
	pub fn set_checked(&mut self, checked: bool, animate: bool) {
		self.checked = Some(checked);
		let target = if checked { 1.0 } else { 0.0 };
		if animate {
			self.progress.set_target_spring(target, Spring::INTERACTIVE);
		} else {
			self.progress.snap_to(target);
		}
	}

	fn is_control(&self) -> bool {
		self.on_click.is_some() || self.checked.is_some()
	}

	fn small_font(&self) -> Font<'static> {
		Font::of(self.font, (self.font_size * 0.82).round())
	}

	fn text_x(&self) -> f32 {
		PADDING_X + if self.icon.is_some() { ICON_SIZE + GAP } else { 0.0 }
	}

	/// What the switch, the value and the arrow take at the right, with the gap before them.
	fn end_width(&self, width: f32) -> f32 {
		let mut end = 0.0;
		if self.checked.is_some() {
			end += SWITCH_SIZE.x + GAP;
		}
		if self.chevron {
			end += CHEVRON_SIZE + GAP;
		}
		if !self.value.is_empty() {
			// It may have half of the row, and is shortened then.
			end += Font::of(self.font, self.font_size * 0.94).measure_text(&self.value).0.min(width * 0.5) + GAP;
		}
		end
	}
}

impl Widget for SettingsRow {
	fn semantics(&self) -> Option<Semantics> {
		let details = [&self.value, &self.subtitle].into_iter().filter(|text| !text.is_empty()).map(String::as_str);
		let details = details.collect::<Vec<_>>().join(", ");
		let role = match self.checked {
			Some(_) => Role::Switch,
			None if self.on_click.is_some() => Role::Button,
			None => Role::Text,
		};
		let mut semantics = Semantics::new(role, &self.title);
		if !details.is_empty() {
			semantics = semantics.value(details);
		}
		Some(match self.checked {
			Some(checked) => semantics.on(checked),
			None => semantics,
		})
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 400.0 };
		let (text_x, end) = (self.text_x(), self.end_width(width));
		let room = (width - text_x - PADDING_X - end).max(0.0);
		let (title_width, title_height) = Font::of(self.font, self.font_size).measure_text(&self.title);

		let child = ctx.children().first().copied();
		let most = (width - PADDING_X * 2.0).max(0.0);
		let child_size = child.map_or(Vec2::ZERO, |child| ctx.layout_child(child, BoxConstraints::new(0.0, most, 0.0, f32::INFINITY)));
		let is_beside = child.is_some() && title_width + GAP + child_size.x <= room;

		let room = if is_beside { room - child_size.x - GAP } else { room };
		let small = self.small_font();
		let lines = if self.subtitle.is_empty() { Vec::new() } else { small.wrap(&self.subtitle, room) };
		self.lines = lines.into_iter().map(|line| self.subtitle[line].trim_end().to_string()).collect();
		let line_height = small.measure_text("Ag").1 + 2.0;
		self.text_size = Vec2::new(room, title_height + self.lines.len() as f32 * line_height);
		let beside = if is_beside { child_size.y } else { 0.0 };
		self.head = (self.text_size.y.max(beside) + PADDING_Y * 2.0).max(56.0).ceil();

		let mut height = self.head;
		if let Some(child) = child {
			let at = if is_beside {
				Vec2::new(width - PADDING_X - end - child_size.x, (self.head - child_size.y) * 0.5)
			} else {
				let y = self.head - PADDING_Y * 0.5;
				height = y + child_size.y + PADDING_Y + 2.0;
				Vec2::new(PADDING_X, y)
			};
			ctx.set_child_position(child, at);
		}
		constraints.constrain(Vec2::new(width, height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		let (main, faint) = (monet[MonetRole::OnSurface], monet[MonetRole::OnSurfaceVariant]);
		if self.is_control() && (ctx.pressed || ctx.hovered) {
			let layer = Color { a: if ctx.pressed { 0.12 } else { 0.06 }, ..main };
			canvas.draw(RectShape::new(bounds, layer).radius(ctx.theme.radius.medium));
		}
		let middle = bounds.y() + self.head * 0.5;
		if let Some(draw_icon) = &self.icon {
			draw_icon(ctx, canvas, Rect::new(bounds.x() + PADDING_X, middle - ICON_SIZE * 0.5, ICON_SIZE, ICON_SIZE), faint);
		}

		let (font, small) = (Font::of(self.font, self.font_size), self.small_font());
		let mut at = Vec2::new(bounds.x() + self.text_x(), middle - self.text_size.y * 0.5);
		let title = font.fit(&self.title, self.text_size.x);
		canvas.draw(TextShape::new(&title, font, self.font_size, at, main));
		at.y += font.measure_text(&self.title).1 + 2.0;
		for line in &self.lines {
			canvas.draw(TextShape::new(line, small, small.size(), at, faint));
			at.y += small.measure_text("Ag").1 + 2.0;
		}

		let mut right = bounds.max.x - PADDING_X;
		if self.chevron {
			let (x, size) = (right - CHEVRON_SIZE, CHEVRON_SIZE);
			let tip = Vec2::new(x + size, middle);
			for y in [-size, size] {
				canvas.draw(CurveShape::line(Vec2::new(x, middle + y), tip, 2.0, faint));
			}
			right = x - GAP;
		}
		if self.checked.is_some() {
			let track = Rect::new(right - SWITCH_SIZE.x, middle - SWITCH_SIZE.y * 0.5, SWITCH_SIZE.x, SWITCH_SIZE.y);
			draw_switch(ctx, canvas, track, &self.progress);
			right = track.x() - GAP;
		}
		if !self.value.is_empty() {
			let font = Font::of(self.font, self.font_size * 0.94);
			let value = font.fit(&self.value, bounds.width() * 0.5);
			let (width, height) = font.measure_text(&value);
			canvas.draw(TextShape::new(&value, font, font.size(), Vec2::new(right - width, middle - height * 0.5), faint));
		}
	}

	fn cursor(&self) -> Cursor {
		if self.is_control() { Cursor::Pointer } else { Cursor::Default }
	}

	fn focusable(&self) -> bool {
		self.is_control()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if !self.is_control() || !event.is_activation() {
			return EventResponse::Ignored;
		}
		if let Some(checked) = self.checked {
			self.set_checked(!checked, true);
			if let Some(callback) = &self.on_changed {
				callback.call1(!checked);
			}
		}
		if let Some(callback) = &self.on_click {
			callback.call0();
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"subtitle" => self.subtitle = value.expect_str()?.to_string(),
			"value" => self.value = value.expect_str()?.to_string(),
			"chevron" => self.chevron = value.expect_bool()?,
			"checked" => self.set_checked(value.expect_bool()?, false),
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_click" | "on_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_click" => self.on_click = Some(callback),
			"on_changed" => self.on_changed = Some(callback),
			_ => return false,
		}
		true
	}
}


pub struct SettingsRowBuilder {
	inner: SettingsRow,
}

impl SettingsRowBuilder {
	pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
		self.inner.subtitle = subtitle.into();
		self
	}

	pub fn value(mut self, value: impl Into<String>) -> Self {
		self.inner.value = value.into();
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.icon = Some(Box::new(drawer));
		self
	}

	pub fn chevron(mut self, chevron: bool) -> Self {
		self.inner.chevron = chevron;
		self
	}

	/// Gives it a switch.
	pub fn checked(mut self, checked: bool) -> Self {
		self.inner.set_checked(checked, false);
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

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	/// Gets whether the switch is on.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> SettingsRow {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::{ButtonState, MouseButton, UiTree};
	use crate::{Choice, Spacer, Stack};

	#[test]
	fn a_child_goes_below_when_it_has_no_room_beside_the_name() {
		let place = |child_width: f32, width: f32| {
			let mut tree = UiTree::new();
			let root = tree.insert_root(Stack::default());
			let group = tree.insert_child(root, SettingsGroup::new("Look"));
			let row = tree.insert_child(group, SettingsRow::builder("Theme").build());
			let child = tree.insert_child(row, Spacer::new(child_width, 40.0));
			tree.layout_all(Vec2::new(width, 800.0));
			let (row, child) = (tree.bounds(row), tree.bounds(child));
			assert!(row.contains_point(child.min) && row.contains_point(child.max));
			(child.x() - row.x(), row.height())
		};
		assert_eq!(place(200.0, 400.0), (184.0, 64.0));
		let (x, height) = place(360.0, 400.0);
		assert!(x == PADDING_X && height > 90.0);

		let mut tree = UiTree::new();
		let row = tree.insert_root(SettingsRow::builder("Theme").build());
		let choice = tree.insert_child(row, Choice::builder().tabs(["Dark", "Light"]).expand(true).build());
		tree.layout_all(Vec2::new(400.0, 200.0));
		assert_eq!(tree.bounds(choice).width(), 368.0, "one that takes all it can get is below too");
	}

	#[test]
	fn a_long_text_makes_the_row_higher() {
		let height = |subtitle: &str| {
			let mut tree = UiTree::new();
			let root = tree.insert_root(Stack::default());
			let row = tree.insert_child(root, SettingsRow::builder("Silent").subtitle(subtitle).checked(true).build());
			tree.layout_all(Vec2::new(300.0, 800.0));
			tree.bounds(row).height()
		};
		assert_eq!(height(""), 56.0);
		assert!(height(&"many words ".repeat(20)) > height("few words"));
	}

	#[test]
	fn a_click_anywhere_turns_the_switch() {
		let mut tree = UiTree::new();
		let row = tree.insert_root(SettingsRow::builder("Silent").checked(false).build());
		tree.layout_all(Vec2::new(300.0, 56.0));
		for state in [ButtonState::Pressed, ButtonState::Released] {
			tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(20.0, 20.0));
		}
		assert_eq!(tree.get_widget::<SettingsRow>(row).unwrap().checked(), Some(true));
		assert_eq!(tree.semantics(row).unwrap().role, Role::Switch);
	}
}
