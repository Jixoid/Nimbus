// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Color, Insets, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{DColor, MonetRole, Theme};

use crate::padding::layout_padded;


/// A surface for other widgets. With `on_click` all of it can be pressed, except for the buttons in it.
pub struct Card {
	pub padding: f32,
	pub corner_radius: Option<f32>,
	pub background: Option<DColor>,
	pub border_width: f32,
	pub border_color: Option<DColor>,
	pub shadow_blur: f32,
	pub on_click: Option<MethodCallback>,
	/// A finger that rests on it, or the right mouse button.
	pub on_menu: Option<MethodCallback>,
}

impl Default for Card {
	fn default() -> Self {
		Self {
			padding: 16.0,
			corner_radius: None,
			background: None,
			border_width: 0.0,
			border_color: None,
			shadow_blur: 0.0,
			on_click: None,
			on_menu: None,
		}
	}
}


impl Widget for Card {
	fn semantics(&self) -> Option<Semantics> {
		self.is_control().then(|| Semantics::new(Role::Button, ""))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let pad = self.padding;
		layout_padded(ctx, constraints, Insets::new(pad, pad, pad, pad))
	}

	fn background_color(&self, theme: &Theme) -> Option<Color> {
		Some(self.background.map_or(theme.monet[MonetRole::SurfaceContainer], |c| c.get(&theme.monet)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let radius = self.corner_radius.unwrap_or(ctx.theme.radius.medium);
		let bg = self
			.background
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SurfaceContainer]);

		let mut shape = RectShape::new(ctx.bounds, bg).radius(radius);

		if self.border_width > 0.0 {
			let border_col = self
				.border_color
				.map(|c| c.get(monet))
				.unwrap_or_else(|| monet[MonetRole::SurfaceOutline]);
			shape = shape.border(border_col, self.border_width);
		}

		if self.shadow_blur > 0.0 {
			shape = shape.shadow(monet[MonetRole::Shadow], Vec2::new(0.0, 4.0), self.shadow_blur);
		}

		canvas.draw(shape);

		if self.is_control() && (ctx.pressed || ctx.hovered) {
			let mut layer = monet[MonetRole::OnSurface];
			layer.a *= if ctx.pressed { 0.12 } else { 0.06 };
			canvas.draw(RectShape::new(ctx.bounds, layer).radius(radius));
		}
	}

	fn cursor(&self) -> Cursor {
		if self.is_control() { Cursor::Pointer } else { Cursor::Default }
	}

	fn focusable(&self) -> bool {
		self.is_control()
	}

	// It leaves the press alone: then a button in it still gets its clicks, and the card those on everything else.
	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let callback = match event {
			InputEvent::LongPress { .. } => &self.on_menu,
			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Released,
				..
			} => &self.on_menu,
			_ if event.is_activation() => &self.on_click,
			_ => return EventResponse::Ignored,
		};
		let Some(callback) = callback else { return EventResponse::Ignored };
		callback.call0();
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"paddings" => {
				if let Some(p) = value.as_f32() {
					self.padding = p;
				} else if let Some(obj) = value.as_object() {
					let top = obj.get("top").or_else(|| obj.get("left")).and_then(|v| v.as_f32()).unwrap_or(8.0);
					self.padding = top;
				} else {
					return Err(nimbus_core::PropertyError::InvalidValue {
						expected: "number or object",
					});
				}
			}
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			"color" => self.background = Some(value.expect_dcolor()?),
			"border_color" => self.border_color = Some(value.expect_dcolor()?),
			"border_width" => self.border_width = value.expect_f32()?,
			"shadow_blur" => self.shadow_blur = value.expect_f32()?,
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_click" | "on_menu")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_click" => self.on_click = Some(callback),
			"on_menu" => self.on_menu = Some(callback),
			_ => return false,
		}
		true
	}
}

impl Card {
	/// Whether it can be pressed, and looks like it.
	fn is_control(&self) -> bool {
		self.on_click.is_some() || self.on_menu.is_some()
	}

	pub fn builder() -> CardBuilder {
		CardBuilder::new()
	}
}


#[derive(Default)]
pub struct CardBuilder {
	inner: Card,
}

impl CardBuilder {
	pub fn new() -> Self {
		Self { inner: Card::default() }
	}

	pub fn padding(mut self, padding: f32) -> Self {
		self.inner.padding = padding;
		self
	}

	pub fn paddings(mut self, padding: f32) -> Self {
		self.inner.padding = padding;
		self
	}

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.inner.corner_radius = Some(radius);
		self
	}

	pub fn background(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn border_width(mut self, width: f32) -> Self {
		self.inner.border_width = width;
		self
	}

	pub fn border_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.border_color = Some(color.into());
		self
	}

	pub fn shadow_blur(mut self, blur: f32) -> Self {
		self.inner.shadow_blur = blur;
		self
	}

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_menu<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_menu = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Card {
		self.inner
	}
}

impl From<CardBuilder> for Card {
	fn from(builder: CardBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::{Anchor, UiTree};
	use crate::{Switch, Text, VBox};

	#[test]
	fn a_click_on_the_text_is_for_the_card_and_one_on_the_switch_is_not() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let note = |what: &'static str| {
			let log = log.clone();
			move || log.lock().unwrap().push(what)
		};
		let mut tree = UiTree::new();
		let root = tree.insert_root(crate::Stack::default());
		let card = tree.insert_child(root, Card::builder().on_click(note("card")).on_menu(note("menu")).build());
		tree.set_anchor(card, Some(Anchor::TopFill));
		let column = tree.insert_child(card, VBox::default());
		let text = tree.insert_child(column, Text::builder().text("07:30").build());
		let switch = tree.insert_child(column, Switch::builder().label("").on_changed(note("switch")).build());
		tree.layout_all(Vec2::new(300.0, 400.0));

		let press = |tree: &mut UiTree, id, button| {
			let at = tree.bounds(id).center();
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(button, state, at);
			}
			std::mem::take(&mut *log.lock().unwrap())
		};
		assert_eq!(press(&mut tree, text, MouseButton::Left), ["card"]);
		assert_eq!(press(&mut tree, switch, MouseButton::Left), ["switch"]);
		assert_eq!(tree.semantics(card).unwrap().name, "07:30", "it is called what is on it");
	}

	#[test]
	fn a_card_without_a_method_is_no_control() {
		let card = Card::default();
		assert!(!card.focusable() && card.semantics().is_none());
	}
}
