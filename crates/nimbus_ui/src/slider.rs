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
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


pub type ValueFormat = Box<dyn Fn(f32) -> String + Send>;

/// Picks a number between two limits. With a [`label`](Self::label) or [`show_value`](Self::show_value) it has a line of text
/// above the track, the label at the left and the value at the right.
pub struct Slider {
	pub value: f32,
	pub min: f32,
	pub max: f32,
	pub step: Option<f32>,
	/// What it is for; also for a screen reader.
	pub label: String,
	pub show_value: bool,
	/// How the value is written, for instance with a unit. Else it is a number with the decimals of `step`.
	pub format: Option<ValueFormat>,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub is_dragging: bool,
	pub on_changed: Option<MethodCallback>,
	drag_start_value: f32,
	last_bounds: Cell<Rect<f32>>,
}

impl Slider {
	const TRACK_HEIGHT: f32 = 28.0;
	const LABEL_GAP: f32 = 4.0;

	/// The height of the text above the track, with the gap.
	fn header_height(&self) -> f32 {
		if self.label.is_empty() && !self.show_value {
			return 0.0;
		}
		Font::of(self.font, self.font_size).measure_text("0").1.ceil() + Self::LABEL_GAP
	}

	/// The part of `bounds` that is dragged.
	fn track(&self, bounds: Rect<f32>) -> Rect<f32> {
		let header = self.header_height().min(bounds.height());
		Rect::new(bounds.x(), bounds.y() + header, bounds.width(), bounds.height() - header)
	}

	/// The value as it is shown.
	pub fn value_text(&self) -> String {
		if let Some(format) = &self.format {
			return format(self.value);
		}
		// A hundredth of the way is the smallest difference that is worth to be seen.
		let step = self.step.filter(|step| *step > 0.0).unwrap_or((self.max - self.min).abs() * 0.01);
		let is_whole = |decimals: &usize| {
			let scaled = step * 10f32.powi(*decimals as i32);
			scaled >= 0.999 && (self.step.is_none() || (scaled - scaled.round()).abs() < 0.001)
		};
		let decimals = if step > 0.0 { (0..3).find(is_whole).unwrap_or(3) } else { 0 };
		format!("{:.decimals$}", self.value)
	}

	fn calculate_value_from_pos(&self, pos_x: f32) -> f32 {
		let bounds = self.last_bounds.get();
		if bounds.width() <= 0.0 {
			return self.value;
		}

		let ratio = ((pos_x - bounds.x()) / bounds.width()).clamp(0.0, 1.0);
		let mut raw = self.min + ratio * (self.max - self.min);

		if let Some(s) = self.step
			&& s > 0.0
		{
			raw = (raw / s).round() * s;
		}

		self.limit(raw)
	}

	/// `value` between the limits; the minimum wins if they are the wrong way round.
	fn limit(&self, value: f32) -> f32 {
		value.min(self.max).max(self.min)
	}
}

impl Default for Slider {
	fn default() -> Self {
		Self {
			value: 30.0,
			min: 0.0,
			max: 100.0,
			step: None,
			label: String::new(),
			show_value: false,
			format: None,
			font: None,
			font_size: 14.0,
			is_dragging: false,
			on_changed: None,
			drag_start_value: 30.0,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}


impl Widget for Slider {
	fn semantics(&self) -> Option<Semantics> {
		let slider = Semantics::new(Role::Slider, self.label.as_str());
		let slider = slider.number(self.value.into(), self.min.into(), self.max.into(), self.step.map(f64::from));
		Some(if self.format.is_some() { slider.value(self.value_text()) } else { slider })
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			160.0
		};
		constraints.constrain(Vec2::new(width, self.header_height() + Self::TRACK_HEIGHT))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let bounds = self.track(ctx.bounds);
		self.last_bounds.set(bounds);

		let monet = &ctx.theme.monet;
		if bounds.y() > ctx.bounds.y() {
			let font = Font::of(self.font, self.font_size);
			let mut room = bounds.width();
			if self.show_value {
				let value = self.value_text();
				let width = font.measure_text(&value).0;
				let at = Vec2::new(bounds.max.x - width, ctx.bounds.y());
				canvas.draw(TextShape::new(&value, font, self.font_size, at, monet[MonetRole::OnSurfaceVariant]));
				room -= width + 8.0;
			}
			if !self.label.is_empty() {
				let label = font.fit(&self.label, room.max(0.0));
				canvas.draw(TextShape::new(&label, font, self.font_size, ctx.bounds.min, monet[MonetRole::OnSurface]));
			}
		}
		let w = bounds.width();
		let h = bounds.height();

		let range = (self.max - self.min).max(0.001);
		let ratio = ((self.value - self.min) / range).clamp(0.0, 1.0);
		let val_pos = ((w - 4.0) * ratio) + 2.0;

		let is_hover = ctx.hovered || self.is_dragging;
		let gap = if is_hover { 7.0 } else { 6.0 };
		let handle_half_w = if is_hover { 3.0 } else { 2.0 };

		let track_h = (h - 8.0).max(0.0);
		let outer_r = ctx.theme.radius.large.min(track_h * 0.5);
		let inner_r = ctx.theme.radius.xsmall.min(track_h * 0.5);
		let handle_r = ctx.theme.radius.xsmall.min(handle_half_w);

		// Filled (Left)
		let left_w = (val_pos - gap - 1.0).max(0.0);
		if left_w > 0.0 {
			let left_rect = Rect::new(bounds.x() + 1.0, bounds.y() + 4.0, left_w, track_h);
			canvas.draw(
				RectShape::new(left_rect, monet[MonetRole::Secondary])
					.radius4([outer_r, inner_r, inner_r, outer_r])
					.noise(0.15),
			);
		}

		// Handle (Middle)
		let handle_color = if self.is_dragging {
			monet[MonetRole::PrimaryFixedDim]
		} else {
			monet[MonetRole::Primary]
		};
		let handle_rect = Rect::new(
			bounds.x() + val_pos - handle_half_w,
			bounds.y() + 1.0,
			handle_half_w * 2.0,
			(h - 2.0).max(0.0),
		);
		canvas.draw(RectShape::new(handle_rect, handle_color).radius(handle_r));

		// Empty Part (Right)
		let right_start = val_pos + gap;
		let right_w = (w - 1.0 - right_start).max(0.0);
		if right_w > 0.0 {
			let right_rect = Rect::new(bounds.x() + right_start, bounds.y() + 4.0, right_w, track_h);
			canvas.draw(RectShape::new(right_rect, monet[MonetRole::PrimaryOutline] * 0.5).radius4([inner_r, outer_r, outer_r, inner_r]));
		}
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
		let track = self.track(ctx.bounds());
		self.last_bounds.set(track);
		match event {
			// The text above the track is no part of it.
			InputEvent::PointerButton {
				state: ButtonState::Pressed,
				position,
				..
			}
			| InputEvent::Click { position }
				if position.y < track.y() =>
			{
				EventResponse::Ignored
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position,
			} => match state {
				ButtonState::Pressed => {
					self.is_dragging = true;
					self.drag_start_value = self.value;
					self.value = self.calculate_value_from_pos(position.x);
					if let Some(cb) = &mut self.on_changed {
						cb.call1(self.value);
					}
					ctx.request_redraw();
					EventResponse::Handled
				}
				ButtonState::Released => {
					if self.is_dragging {
						self.is_dragging = false;
						ctx.request_redraw();
						EventResponse::Handled
					} else {
						EventResponse::Ignored
					}
				}
			},
			InputEvent::PointerCancel => {
				if self.is_dragging {
					self.is_dragging = false;
					if (self.value - self.drag_start_value).abs() > f32::EPSILON {
						self.value = self.drag_start_value;
						if let Some(cb) = &mut self.on_changed {
							cb.call1(self.value);
						}
					}
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}
			InputEvent::PointerMoved { position } => {
				if self.is_dragging {
					self.value = self.calculate_value_from_pos(position.x);
					if let Some(cb) = &mut self.on_changed {
						cb.call1(self.value);
					}
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} => {
				let step = self.step.filter(|s| *s > 0.0).unwrap_or((self.max - self.min) * 0.01);
				let next = match key_name.as_str() {
					"ArrowLeft" | "ArrowDown" => self.value - step,
					"ArrowRight" | "ArrowUp" => self.value + step,
					"PageDown" => self.value - step * 10.0,
					"PageUp" => self.value + step * 10.0,
					"Home" => self.min,
					"End" => self.max,
					_ => return EventResponse::Ignored,
				};
				self.value = self.limit(next);
				if let Some(cb) = &mut self.on_changed {
					cb.call1(self.value);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::Click { position } => {
				self.value = self.calculate_value_from_pos(position.x);
				if let Some(cb) = &mut self.on_changed {
					cb.call1(self.value);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.is_dragging { Cursor::EwResize } else { Cursor::Default }
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"value" => self.value = value.expect_f32()?,
			"min" => self.min = value.expect_f32()?,
			"max" => self.max = value.expect_f32()?,
			"step" => self.step = Some(value.expect_f32()?),
			"label" => self.label = value.expect_str()?.to_string(),
			"show_value" => self.show_value = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn finish_properties(&mut self) {
		self.value = self.limit(self.value);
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

impl Slider {
	pub fn builder() -> SliderBuilder {
		SliderBuilder::new()
	}
}


#[derive(Default)]
pub struct SliderBuilder {
	inner: Slider,
}

impl SliderBuilder {
	pub fn new() -> Self {
		Self { inner: Slider::default() }
	}

	pub fn value(mut self, value: f32) -> Self {
		self.inner.value = value;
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

	pub fn label(mut self, label: impl Into<String>) -> Self {
		self.inner.label = label.into();
		self
	}

	pub fn show_value(mut self, show: bool) -> Self {
		self.inner.show_value = show;
		self
	}

	/// Shows the value, written like this.
	pub fn format(mut self, format: impl Fn(f32) -> String + Send + 'static) -> Self {
		self.inner.format = Some(Box::new(format));
		self.inner.show_value = true;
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

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(mut self) -> Slider {
		self.inner.value = self.inner.value.clamp(self.inner.min, self.inner.max);
		self.inner
	}
}

impl From<SliderBuilder> for Slider {
	fn from(builder: SliderBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;

	#[test]
	fn only_the_track_below_the_label_is_dragged() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(crate::Stack::default());
		let plain = tree.insert_child(root, Slider::default());
		let id = tree.insert_child(root, Slider::builder().label("Volume").show_value(true).value(20.0).build());
		tree.layout_all(Vec2::new(200.0, 300.0));
		assert_eq!(tree.bounds(plain).height(), 28.0);
		let bounds = tree.bounds(id);
		assert!(bounds.height() > 28.0 + 10.0);

		let mut tap = |y: f32| {
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(150.0, y));
			}
			tree.get_widget::<Slider>(id).unwrap().value
		};
		assert_eq!(tap(bounds.y() + 4.0), 20.0);
		assert_eq!(tap(bounds.max.y - 27.0), 75.0);
	}

	#[test]
	fn the_value_has_the_decimals_that_matter() {
		let text = |slider: SliderBuilder, value: f32| slider.value(value).build().value_text();
		assert_eq!(text(Slider::builder(), 42.4), "42");
		assert_eq!(text(Slider::builder().range(0.0, 1.0), 0.426), "0.43");
		assert_eq!(text(Slider::builder().range(0.0, 2.0).step(0.25), 1.25), "1.25");
		assert_eq!(text(Slider::builder().range(0.0, 2.0).step(0.5), 1.5), "1.5");
		assert_eq!(text(Slider::builder().step(5.0), 25.0), "25");
		assert_eq!(text(Slider::builder().range(3.0, 3.0), 3.0), "3");
	}

	#[test]
	fn a_screen_reader_hears_the_label_and_the_written_value() {
		let slider = Slider::builder().label("Snooze").value(5.0).format(|minutes| format!("{minutes} min")).build();
		let semantics = slider.semantics().unwrap();
		assert_eq!((semantics.name.as_str(), semantics.value.as_deref()), ("Snooze", Some("5 min")));
		assert_eq!(semantics.number.unwrap().value, 5.0);
	}
}
