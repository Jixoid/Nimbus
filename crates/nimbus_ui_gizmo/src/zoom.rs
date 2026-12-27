// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, RectShape};
use nimbus_theme::MonetRole;


const WIDTH: f32 = 40.0;
const BUTTON_SIZE: f32 = 36.0;
const LINE_WIDTH: f32 = 1.3;
const TRACK_WIDTH: f32 = 2.0;
/// Between the buttons and what the middle of the handle can reach.
const TRACK_INSET: f32 = 6.0;
/// Around the handle, where a press holds it instead of moving it at once.
const HANDLE_REACH: f32 = 12.0;


#[derive(Copy, Clone, Debug, PartialEq)]
enum Part {
	In,
	Out,
	/// How far the pointer is from the middle of the handle.
	Handle(f32),
}


/// Plus and minus with a track between them, upright beside a view. The top is close, the bottom is far away.
pub struct ZoomSlider {
	/// Length of the track. Without one, only the two buttons are left.
	pub length: f32,
	/// Between 0 for far away and 1 for close.
	pub on_changed: Option<MethodCallback>,
	/// 1 for plus and -1 for minus.
	pub on_step: Option<MethodCallback>,
	value: f32,
	pressed: Option<Part>,
	hovered: Option<Part>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for ZoomSlider {
	fn default() -> Self {
		Self {
			length: 120.0,
			on_changed: None,
			on_step: None,
			value: 0.0,
			pressed: None,
			hovered: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl ZoomSlider {
	/// The height besides the track.
	pub const BUTTONS_HEIGHT: f32 = BUTTON_SIZE * 2.0;

	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> ZoomSliderBuilder {
		ZoomSliderBuilder::default()
	}

	pub fn value(&self) -> f32 {
		self.value
	}

	/// Shows how close the view is. Does not call `on_changed`.
	pub fn set_value(&mut self, value: f32) {
		if value.is_finite() {
			self.value = value.clamp(0.0, 1.0);
		}
	}

	pub fn is_dragging(&self) -> bool {
		matches!(self.pressed, Some(Part::Handle(_)))
	}

	/// Where the handle is at 1, and how far below that it is at 0.
	fn travel(bounds: Rect<f32>) -> (f32, f32) {
		let top = bounds.y() + BUTTON_SIZE + TRACK_INSET;
		(top, (bounds.height() - Self::BUTTONS_HEIGHT - TRACK_INSET * 2.0).max(0.0))
	}

	fn handle_y(&self, bounds: Rect<f32>) -> f32 {
		let (top, travel) = Self::travel(bounds);
		top + travel * (1.0 - self.value)
	}

	fn part_at(&self, bounds: Rect<f32>, position: Vec2<f32>) -> Option<Part> {
		if !bounds.contains_point(position) {
			return None;
		}
		if self.length <= 0.0 {
			return Some(if position.y < bounds.center().y { Part::In } else { Part::Out });
		}
		if position.y < bounds.y() + BUTTON_SIZE {
			Some(Part::In)
		} else if position.y > bounds.y() + bounds.height() - BUTTON_SIZE {
			Some(Part::Out)
		} else {
			let offset = position.y - self.handle_y(bounds);
			Some(Part::Handle(if offset.abs() <= HANDLE_REACH { offset } else { 0.0 }))
		}
	}

	fn drag_to(&mut self, bounds: Rect<f32>, y: f32) {
		let (top, travel) = Self::travel(bounds);
		if travel <= 0.0 {
			return;
		}
		let value = (1.0 - (y - top) / travel).clamp(0.0, 1.0);
		if value != self.value {
			self.value = value;
			if let Some(cb) = &self.on_changed {
				cb.call1(value);
			}
		}
	}

	fn step(&self, part: Part) {
		let direction = if part == Part::In { 1.0f32 } else { -1.0 };
		if let Some(cb) = &self.on_step {
			cb.call1(direction);
		}
	}

	fn is_same_part(a: Option<Part>, b: Option<Part>) -> bool {
		match (a, b) {
			(Some(Part::Handle(_)), Some(Part::Handle(_))) => true,
			_ => a == b,
		}
	}
}

impl Widget for ZoomSlider {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(WIDTH, Self::BUTTONS_HEIGHT + self.length.max(0.0)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;
		let bounds = ctx.bounds;
		let center_x = bounds.center().x;

		for (part, y) in [
			(Part::In, bounds.y() + BUTTON_SIZE * 0.5),
			(Part::Out, bounds.y() + bounds.height() - BUTTON_SIZE * 0.5),
		] {
			let alpha = match (self.pressed == Some(part), self.hovered == Some(part)) {
				(true, _) => 0.18,
				(false, true) => 0.10,
				_ => 0.0,
			};
			let color = monet[MonetRole::OnSurface];
			if alpha > 0.0 {
				let r = BUTTON_SIZE * 0.5 - 2.0;
				let circle = Rect::new(center_x - r, y - r, r * 2.0, r * 2.0);
				canvas.draw(RectShape::new(circle, Color::new(color.r, color.g, color.b, alpha)).radius(r));
			}
			let arm = 5.0;
			canvas.draw(CurveShape::line(Vec2::new(center_x - arm, y), Vec2::new(center_x + arm, y), LINE_WIDTH, color));
			if part == Part::In {
				canvas.draw(CurveShape::line(Vec2::new(center_x, y - arm), Vec2::new(center_x, y + arm), LINE_WIDTH, color));
			}
		}

		if self.length <= 0.0 {
			return;
		}

		let is_active = self.is_dragging() || matches!(self.hovered, Some(Part::Handle(_)));
		let y = self.handle_y(bounds);
		let (top, travel) = Self::travel(bounds);
		let mut draw_track = |from: f32, to: f32, color: Color| {
			if to > from {
				let rect = Rect::new(center_x - TRACK_WIDTH * 0.5, from, TRACK_WIDTH, to - from);
				canvas.draw(RectShape::new(rect, color).radius(TRACK_WIDTH * 0.5));
			}
		};
		let line = monet[MonetRole::OnSurface];
		draw_track(top, y, Color::new(line.r, line.g, line.b, 0.22));
		draw_track(y, top + travel, monet[MonetRole::Primary]);

		let r = if is_active { 6.0 } else { 4.5 };
		canvas.draw(RectShape::new(Rect::new(center_x - r, y - r, r * 2.0, r * 2.0), monet[MonetRole::Primary]).radius(r));
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		match event {
			InputEvent::PointerMoved { position } => {
				if let Some(Part::Handle(offset)) = self.pressed {
					self.drag_to(bounds, position.y - offset);
					ctx.request_redraw();
				}
				let hovered = self.part_at(bounds, *position);
				if !Self::is_same_part(hovered, self.hovered) {
					ctx.request_redraw();
				}
				self.hovered = hovered;
				EventResponse::Handled
			}
			InputEvent::PointerLeft => {
				self.hovered = None;
				ctx.request_redraw();
				EventResponse::Ignored
			}
			InputEvent::PointerCancel => {
				self.pressed = None;
				self.hovered = None;
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				self.pressed = self.part_at(bounds, *position);
				if let Some(Part::Handle(offset)) = self.pressed {
					self.drag_to(bounds, position.y - offset);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				let Some(pressed) = self.pressed.take() else {
					return EventResponse::Ignored;
				};
				if matches!(pressed, Part::In | Part::Out) && self.part_at(bounds, *position) == Some(pressed) {
					self.step(pressed);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.is_dragging() { Cursor::Grabbing } else { Cursor::Default }
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.set_value(value.expect_f32()?),
			"length" => self.length = value.expect_f32()?.max(0.0),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_step")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => self.on_changed = Some(callback),
			"on_step" => self.on_step = Some(callback),
			_ => return false,
		}
		true
	}
}


#[derive(Default)]
pub struct ZoomSliderBuilder {
	inner: ZoomSlider,
}

impl ZoomSliderBuilder {
	pub fn length(mut self, length: f32) -> Self {
		self.inner.length = length.max(0.0);
		self
	}

	pub fn value(mut self, value: f32) -> Self {
		self.inner.set_value(value);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_step<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_step = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> ZoomSlider {
		self.inner
	}
}

impl From<ZoomSliderBuilder> for ZoomSlider {
	fn from(builder: ZoomSliderBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::ObjectID;

	#[test]
	fn the_handle_follows_the_pointer_and_the_buttons_step() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let (changes, steps) = (log.clone(), log.clone());
		let mut slider = ZoomSlider::builder()
			.length(112.0)
			.value(0.5)
			.on_changed(move |v: f32| changes.lock().expect("lock").push(("value", v)))
			.on_step(move |v: f32| steps.lock().expect("lock").push(("step", v)))
			.build();
		slider.last_bounds.set(Rect::new(0.0, 0.0, 40.0, 184.0));

		let (mut redraw, mut layout) = (false, false);
		let mut ctx = EventCtx::new(ObjectID::default(), &mut redraw, &mut layout);
		let button = |state, y| InputEvent::PointerButton {
			button: MouseButton::Left,
			state,
			position: Vec2::new(20.0, y),
		};

		// Holding the handle beside its middle does not move it, dragging does by as much as the pointer moves.
		slider.handle_event(&mut ctx, &button(ButtonState::Pressed, 94.0));
		assert!((slider.value() - 0.5).abs() < 1e-5);
		slider.handle_event(&mut ctx, &InputEvent::PointerMoved { position: Vec2::new(90.0, 69.0) });
		assert!((slider.value() - 0.75).abs() < 1e-5);
		slider.handle_event(&mut ctx, &InputEvent::PointerMoved { position: Vec2::new(20.0, -500.0) });
		assert_eq!(slider.value(), 1.0);
		slider.handle_event(&mut ctx, &button(ButtonState::Released, 10.0));
		assert!(log.lock().expect("lock").iter().all(|(kind, _)| *kind == "value"));

		log.lock().expect("lock").clear();
		for y in [10.0, 178.0] {
			slider.handle_event(&mut ctx, &button(ButtonState::Pressed, y));
			slider.handle_event(&mut ctx, &button(ButtonState::Released, y));
		}
		assert_eq!(*log.lock().expect("lock"), vec![("step", 1.0), ("step", -1.0)]);
	}
}
