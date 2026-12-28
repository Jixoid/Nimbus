// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{Role, Semantics};
use nimbus_core::event::{ButtonState, MouseButton};
use nimbus_core::{
	BoxConstraints, Cursor, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyValue,
	Widget,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::MonetRole;


pub struct Interval {
	pub pos1: f32,
	pub pos2: f32,
	pub min: f32,
	pub max: f32,
	pub step: Option<f32>,
	pub active_handle: Option<u8>,
	pub on_changed: Option<MethodCallback>,
	drag_start_pos1: f32,
	drag_start_pos2: f32,
	/// The handle that the keys move.
	key_handle: u8,
	last_bounds: Cell<Rect<f32>>,
}

impl Interval {
	fn calculate_value_from_pos(&self, pos_x: f32) -> f32 {
		let bounds = self.last_bounds.get();
		if bounds.width() <= 0.0 {
			return self.min;
		}

		let ratio = ((pos_x - bounds.x()) / bounds.width()).clamp(0.0, 1.0);
		let mut raw = self.min + ratio * (self.max - self.min);

		if let Some(s) = self.step
			&& s > 0.0
		{
			raw = (raw / s).round() * s;
		}

		raw.min(self.max).max(self.min)
	}

	/// Puts the positions in order and between the limits; the minimum wins if those are the wrong way round.
	fn limit(&mut self) {
		self.pos1 = self.pos1.min(self.max).max(self.min);
		self.pos2 = self.pos2.min(self.max).max(self.pos1);
	}

	fn move_handle(&mut self, handle: u8, value: f32) {
		let value = value.min(self.max).max(self.min);
		if handle == 1 {
			self.pos1 = value.min(self.pos2);
		} else {
			self.pos2 = value.max(self.pos1);
		}
	}
}

impl Default for Interval {
	fn default() -> Self {
		Self {
			pos1: 30.0,
			pos2: 70.0,
			min: 0.0,
			max: 100.0,
			step: None,
			active_handle: None,
			on_changed: None,
			drag_start_pos1: 30.0,
			drag_start_pos2: 70.0,
			key_handle: 1,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl Widget for Interval {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Slider, "").value(format!("{} – {}", self.pos1, self.pos2)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			160.0
		};
		constraints.constrain(Vec2::new(width, 28.0))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);

		let monet = &ctx.theme.monet;
		let bounds = ctx.bounds;
		let w = bounds.width();
		let h = bounds.height();

		let is_hover = ctx.hovered || self.active_handle.is_some();
		let handle_half_w = if is_hover { 3.0 } else { 2.0 };
		let gap = if is_hover { 7.0 } else { 6.0 };
		let track_padding = 4.0f32;

		let range = (self.max - self.min).max(0.001);
		let usable_w = w - 4.0;
		let p1 = self.pos1.min(self.pos2);
		let p2 = self.pos1.max(self.pos2);
		let pos1 = (usable_w / range * (p1 - self.min)) + 2.0;
		let pos2 = (usable_w / range * (p2 - self.min)) + 2.0;

		let track_h = (h - track_padding * 2.0).max(0.0);
		let outer_r = ctx.theme.radius.large.min(track_h * 0.5);
		let inner_r = ctx.theme.radius.xsmall.min(track_h * 0.5);
		let handle_r = ctx.theme.radius.xsmall.min(handle_half_w);
		let empty_color = monet[MonetRole::SurfaceContainerHighest];

		// Sol Boş Kısım (Start -> Pos1)
		let left_w = (pos1 - gap - 1.0).max(0.0);
		if left_w > 0.0 {
			let left_rect = Rect::new(bounds.x() + 1.0, bounds.y() + track_padding, left_w, track_h);
			canvas.draw(RectShape::new(left_rect, empty_color).radius4([outer_r, inner_r, inner_r, outer_r]));
		}

		// Orta Dolu Kısım (Pos1 -> Pos2)
		let mid_start = pos1 + gap;
		let mid_w = (pos2 - gap - mid_start).max(0.0);
		if mid_w > 0.0 {
			let mid_rect = Rect::new(bounds.x() + mid_start, bounds.y() + track_padding, mid_w, track_h);
			canvas.draw(RectShape::new(mid_rect, monet[MonetRole::Secondary]).radius(inner_r).noise(0.15));
		}

		// Sağ Boş Kısım (Pos2 -> End)
		let right_start = pos2 + gap;
		let right_w = (w - 1.0 - right_start).max(0.0);
		if right_w > 0.0 {
			let right_rect = Rect::new(bounds.x() + right_start, bounds.y() + track_padding, right_w, track_h);
			canvas.draw(RectShape::new(right_rect, empty_color).radius4([inner_r, outer_r, outer_r, inner_r]));
		}

		// Handles (Pos1 ve Pos2)
		let handle_h = (h - 2.0).max(0.0);
		let lit = self.active_handle.or((ctx.focused && ctx.focus_visible).then_some(self.key_handle));
		let h1_color = if lit == Some(1) {
			monet[MonetRole::PrimaryFixedDim]
		} else {
			monet[MonetRole::Primary]
		};
		let h2_color = if lit == Some(2) {
			monet[MonetRole::PrimaryFixedDim]
		} else {
			monet[MonetRole::Primary]
		};

		let h1_rect = Rect::new(bounds.x() + pos1 - handle_half_w, bounds.y() + 1.0, handle_half_w * 2.0, handle_h);
		canvas.draw(RectShape::new(h1_rect, h1_color).radius(handle_r));

		let h2_rect = Rect::new(bounds.x() + pos2 - handle_half_w, bounds.y() + 1.0, handle_half_w * 2.0, handle_h);
		canvas.draw(RectShape::new(h2_rect, h2_color).radius(handle_r));
	}

	fn blocks_touch_scroll(&self, delta: Vec2<f32>) -> bool {
		delta.x.abs() >= delta.y.abs()
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		direction.is_horizontal()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			// Enter goes to the other handle.
			_ if event.is_activation() && matches!(event, InputEvent::Key { .. }) => {
				self.key_handle = 3 - self.key_handle;
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} => {
				let step = self.step.filter(|s| *s > 0.0).unwrap_or((self.max - self.min) * 0.01);
				let value = if self.key_handle == 1 { self.pos1 } else { self.pos2 };
				let next = match key_name.as_str() {
					"ArrowLeft" | "ArrowDown" => value - step,
					"ArrowRight" | "ArrowUp" => value + step,
					"PageDown" => value - step * 10.0,
					"PageUp" => value + step * 10.0,
					"Home" => self.min,
					"End" => self.max,
					_ => return EventResponse::Ignored,
				};
				self.move_handle(self.key_handle, next);
				if let Some(cb) = &mut self.on_changed {
					cb.call2(self.pos1, self.pos2);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position,
			} => match state {
				ButtonState::Pressed => {
					self.drag_start_pos1 = self.pos1;
					self.drag_start_pos2 = self.pos2;
					let val = self.calculate_value_from_pos(position.x);
					let dist1 = (val - self.pos1).abs();
					let dist2 = (val - self.pos2).abs();

					if dist1 <= dist2 {
						self.active_handle = Some(1);
						self.key_handle = 1;
						self.pos1 = val.min(self.pos2);
					} else {
						self.active_handle = Some(2);
						self.key_handle = 2;
						self.pos2 = val.max(self.pos1);
					}

					if let Some(cb) = &mut self.on_changed {
						cb.call2(self.pos1, self.pos2);
					}
					ctx.request_redraw();
					EventResponse::Handled
				}
				ButtonState::Released => {
					if self.active_handle.is_some() {
						self.active_handle = None;
						ctx.request_redraw();
						EventResponse::Handled
					} else {
						EventResponse::Ignored
					}
				}
			},
			InputEvent::PointerCancel => {
				if self.active_handle.is_some() {
					self.active_handle = None;
					if (self.pos1 - self.drag_start_pos1).abs() > f32::EPSILON || (self.pos2 - self.drag_start_pos2).abs() > f32::EPSILON {
						self.pos1 = self.drag_start_pos1;
						self.pos2 = self.drag_start_pos2;
						if let Some(cb) = &mut self.on_changed {
							cb.call2(self.pos1, self.pos2);
						}
					}
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}
			InputEvent::PointerMoved { position } => {
				if let Some(handle) = self.active_handle {
					let val = self.calculate_value_from_pos(position.x);
					if handle == 1 {
						self.pos1 = val.min(self.pos2);
					} else {
						self.pos2 = val.max(self.pos1);
					}
					if let Some(cb) = &mut self.on_changed {
						cb.call2(self.pos1, self.pos2);
					}
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}
			InputEvent::Click { position } => {
				let val = self.calculate_value_from_pos(position.x);
				let dist1 = (val - self.pos1).abs();
				let dist2 = (val - self.pos2).abs();

				if dist1 <= dist2 {
					self.pos1 = val.min(self.pos2);
				} else {
					self.pos2 = val.max(self.pos1);
				}

				if let Some(cb) = &mut self.on_changed {
					cb.call2(self.pos1, self.pos2);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.active_handle.is_some() {
			Cursor::EwResize
		} else {
			Cursor::Default
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"pos1" => self.pos1 = value.expect_f32()?,
			"pos2" => self.pos2 = value.expect_f32()?,
			"min" => self.min = value.expect_f32()?,
			"max" => self.max = value.expect_f32()?,
			"step" => self.step = Some(value.expect_f32()?),
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn finish_properties(&mut self) {
		self.limit();
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if self.is_method(method_name) {
			self.on_changed = Some(callback);
			true
		} else {
			false
		}
	}
}

impl Interval {
	pub fn builder() -> IntervalBuilder {
		IntervalBuilder::new()
	}
}


#[derive(Default)]
pub struct IntervalBuilder {
	inner: Interval,
}

impl IntervalBuilder {
	pub fn new() -> Self {
		Self {
			inner: Interval::default(),
		}
	}

	pub fn pos1(mut self, pos1: f32) -> Self {
		self.inner.pos1 = pos1;
		self
	}

	pub fn pos2(mut self, pos2: f32) -> Self {
		self.inner.pos2 = pos2;
		self
	}

	pub fn min(mut self, min: f32) -> Self {
		self.inner.min = min;
		self
	}

	pub fn max(mut self, max: f32) -> Self {
		self.inner.max = max;
		self
	}

	pub fn range(mut self, min: f32, max: f32) -> Self {
		self.inner.min = min;
		self.inner.max = max;
		self
	}

	pub fn step(mut self, step: f32) -> Self {
		self.inner.step = Some(step);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(mut self) -> Interval {
		self.inner.limit();
		self.inner
	}
}

impl From<IntervalBuilder> for Interval {
	fn from(builder: IntervalBuilder) -> Self {
		builder.build()
	}
}
