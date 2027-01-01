// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	Animated, BoxConstraints, ButtonState, DrawCtx, EventCtx, EventResponse, Haptic, InputEvent, IntoMethod, LayoutCtx, MethodCallback,
	MouseButton, PropertyCtx, PropertyError, PropertyValue, Role, Semantics, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::icon_button::IconDrawer;


const MARGIN: f32 = 6.0;
/// How much of the way is enough.
const ENOUGH: f32 = 0.85;

/// A handle that has to be pulled to the other end, for what must not happen by a touch in a pocket or half asleep, such as
/// turning an alarm off.
pub struct SlideToAct {
	pub label: String,
	pub height: f32,
	/// Of the handle.
	pub color: Option<DColor>,
	pub icon: Option<IconDrawer>,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub on_act: Option<MethodCallback>,
	/// From 0 to 1.
	at: Animated<f32>,
	/// Where on the handle the finger is.
	grab: Option<f32>,
}

impl Default for SlideToAct {
	fn default() -> Self {
		Self {
			label: String::new(),
			height: 64.0,
			color: None,
			icon: None,
			font: None,
			font_size: 16.0,
			on_act: None,
			at: Animated::new(0.0),
			grab: None,
		}
	}
}

impl SlideToAct {
	pub fn new<M, F: IntoMethod<M>>(label: impl Into<String>, on_act: F) -> Self {
		Self { label: label.into(), on_act: Some(MethodCallback::new(on_act)), ..Self::default() }
	}

	pub fn height(mut self, height: f32) -> Self {
		self.height = height;
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.icon = Some(Box::new(drawer));
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.font_size = size;
		self
	}

	/// Puts the handle back to the start.
	pub fn reset(&mut self) {
		self.grab = None;
		self.at.snap_to(0.0);
	}

	fn handle(&self, bounds: Rect<f32>) -> Rect<f32> {
		let size = (bounds.height() - MARGIN * 2.0).max(0.0);
		let x = bounds.x() + MARGIN + self.at.value().clamp(0.0, 1.0) * Self::way(bounds);
		Rect::new(x, bounds.y() + MARGIN, size, size)
	}

	/// How far the handle goes.
	fn way(bounds: Rect<f32>) -> f32 {
		(bounds.width() - bounds.height()).max(1.0)
	}

	fn act(&mut self, ctx: &EventCtx) {
		self.at.set_target_spring(1.0, Spring::SMOOTH);
		if ctx.is_touch() {
			ctx.vibrate(Haptic::Click);
		}
		if let Some(callback) = &self.on_act {
			callback.call0();
		}
	}
}

impl Widget for SlideToAct {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Button, &self.label))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 320.0 };
		constraints.constrain(Vec2::new(width, self.height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds, handle) = (&ctx.theme.monet, ctx.bounds, self.handle(ctx.bounds));
		if self.at.is_animating() {
			ctx.request_redraw();
		}
		let color = self.color.map_or(monet[MonetRole::Primary], |color| color.get(monet));
		canvas.draw(RectShape::new(bounds, monet[MonetRole::SurfaceContainerHighest]).radius(bounds.height() * 0.5));
		// What the handle has passed.
		let passed = Rect::new(bounds.x(), bounds.y(), handle.max.x + MARGIN - bounds.x(), bounds.height());
		canvas.draw(RectShape::new(passed, Color { a: color.a * 0.3, ..color }).radius(bounds.height() * 0.5));

		let font = Font::of(self.font, self.font_size);
		let start = bounds.x() + bounds.height();
		let label = font.fit(&self.label, (bounds.max.x - start - MARGIN * 2.0).max(0.0));
		let (width, height) = font.measure_text(&label);
		let mut text = monet[MonetRole::OnSurface];
		text.a *= 1.0 - self.at.value().clamp(0.0, 1.0);
		let at = Vec2::new((start + bounds.max.x - MARGIN - width) * 0.5, bounds.center().y - height * 0.5);
		canvas.draw(TextShape::new(&label, font, self.font_size, at, text));

		canvas.draw(RectShape::new(handle, color).radius(handle.width() * 0.5));
		if let Some(draw_icon) = &self.icon {
			let (center, half) = (handle.center(), handle.width() * 0.24);
			draw_icon(ctx, canvas, Rect::new(center.x - half, center.y - half, half * 2.0, half * 2.0), monet[MonetRole::OnPrimary]);
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		self.grab.is_some()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let handle = self.handle(bounds);
				if position.x > handle.max.x + MARGIN {
					return EventResponse::Ignored;
				}
				self.grab = Some(position.x - handle.x());
			}
			InputEvent::PointerMoved { position } => {
				let Some(grab) = self.grab else { return EventResponse::Ignored };
				self.at.snap_to(((position.x - grab - bounds.x() - MARGIN) / Self::way(bounds)).clamp(0.0, 1.0));
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} if self.grab.take().is_some() => {
				if self.at.value() >= ENOUGH {
					self.act(ctx);
				} else {
					self.at.set_target_spring(0.0, Spring::SMOOTH);
				}
			}
			InputEvent::PointerCancel if self.grab.take().is_some() => self.at.set_target_spring(0.0, Spring::SMOOTH),
			// A click is no pull, but a key is meant.
			InputEvent::Key { .. } if event.is_activation() => self.act(ctx),
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"text" => self.label = value.expect_str()?.to_string(),
			"height" => self.height = value.expect_f32()?,
			"color" => self.color = Some(value.expect_dcolor()?),
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_act"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let is_known = self.is_method(method_name);
		if is_known {
			self.on_act = Some(callback);
		}
		is_known
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::Arc;
	use std::sync::atomic::{AtomicU32, Ordering};

	use nimbus_core::UiTree;

	#[test]
	fn only_a_pull_to_the_end_acts() {
		let count = Arc::new(AtomicU32::new(0));
		let acted = count.clone();
		let mut tree = UiTree::new();
		tree.insert_root(SlideToAct::new("Turn off", move || {
			acted.fetch_add(1, Ordering::Relaxed);
		}));
		tree.layout_all(Vec2::new(364.0, 64.0));
		let mut pull = |from: f32, to: f32| {
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(from, 32.0));
			tree.dispatch_pointer_move(Vec2::new(to, 32.0));
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, Vec2::new(to, 32.0));
			std::thread::sleep(std::time::Duration::from_millis(900));
			count.load(Ordering::Relaxed)
		};
		assert_eq!([pull(32.0, 32.0), pull(300.0, 360.0), pull(32.0, 200.0), pull(32.0, 330.0)], [0, 0, 0, 1]);
	}
}
