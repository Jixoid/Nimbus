// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	BoxConstraints, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyError,
	PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


const GAP: f32 = 4.0;

/// The days of the week as circles, any number of which are chosen. They are bits: 1 is Monday and 64 is Sunday, whichever of
/// them comes first.
pub struct DayPicker {
	pub days: u8,
	/// 0 is Monday and 6 is Sunday.
	pub first_day: usize,
	/// From Monday on, one or two letters each.
	pub labels: [String; 7],
	/// From Monday on, for a screen reader. Without them it reads the labels.
	pub names: Option<[String; 7]>,
	/// How large a circle is at most.
	pub size: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub on_changed: Option<MethodCallback>,
	/// The place that keys are at.
	active: usize,
}

impl Default for DayPicker {
	fn default() -> Self {
		Self {
			days: 0,
			first_day: 0,
			labels: ["M", "T", "W", "T", "F", "S", "S"].map(String::from),
			names: None,
			size: 44.0,
			font: None,
			font_size: 14.0,
			on_changed: None,
			active: 0,
		}
	}
}

impl DayPicker {
	pub fn builder() -> DayPickerBuilder {
		DayPickerBuilder::default()
	}

	/// The day that is shown at a place.
	fn day_at(&self, place: usize) -> usize {
		(self.first_day + place) % 7
	}

	fn circle(&self, bounds: Rect<f32>, place: usize) -> Rect<f32> {
		let share = bounds.width() / 7.0;
		let size = self.size.min(share - GAP).min(bounds.height()).max(0.0);
		let center = Vec2::new(bounds.x() + share * (place as f32 + 0.5), bounds.center().y);
		Rect::new(center.x - size * 0.5, center.y - size * 0.5, size, size)
	}

	fn toggle(&mut self, place: usize) {
		self.active = place;
		self.days ^= 1 << self.day_at(place);
		if let Some(callback) = &self.on_changed {
			callback.call1(i32::from(self.days));
		}
	}
}

impl Widget for DayPicker {
	fn semantics(&self) -> Option<Semantics> {
		let names = self.names.as_ref().unwrap_or(&self.labels);
		let chosen = (0..7).map(|place| self.day_at(place)).filter(|day| self.days >> day & 1 == 1).map(|day| names[day].as_str());
		Some(Semantics::new(Role::List, "").value(chosen.collect::<Vec<_>>().join(", ")))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let natural = (self.size + GAP) * 7.0;
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { natural };
		constraints.constrain(Vec2::new(width, self.size.min(width / 7.0 - GAP).max(0.0)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let font = Font::of(self.font, self.font_size);
		for place in 0..7 {
			let (day, circle) = (self.day_at(place), self.circle(ctx.bounds, place));
			let radius = circle.width() * 0.5;
			let is_on = self.days >> day & 1 == 1;
			let (fill, text) = if is_on {
				(MonetRole::Primary, MonetRole::OnPrimary)
			} else {
				(MonetRole::SurfaceContainerHighest, MonetRole::OnSurfaceVariant)
			};
			canvas.draw(RectShape::new(circle, monet[fill]).radius(radius));
			if ctx.focused && ctx.focus_visible && place == self.active {
				canvas.draw(RectShape::new(circle, Color::TRANSPARENT).radius(radius).border(monet[MonetRole::OnSurface], 2.0));
			}
			let (width, height) = font.measure_text(&self.labels[day]);
			let at = circle.center() - Vec2::new(width, height) * 0.5;
			canvas.draw(TextShape::new(&self.labels[day], font, self.font_size, at, monet[text]));
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn draws_focus(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		match direction {
			Direction::Left => self.active > 0,
			Direction::Right => self.active < 6,
			_ => false,
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::Click { position } => {
				let bounds = ctx.bounds();
				self.toggle((((position.x - bounds.x()) / bounds.width() * 7.0).max(0.0) as usize).min(6));
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} => match key_name.as_str() {
				"ArrowLeft" if self.active > 0 => self.active -= 1,
				"ArrowRight" if self.active < 6 => self.active += 1,
				"Enter" | "Space" | " " => self.toggle(self.active),
				_ => return EventResponse::Ignored,
			},
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"days" => self.days = value.expect_f32()?.clamp(0.0, 127.0) as u8,
			"first_day" => self.first_day = value.expect_f32()?.max(0.0) as usize % 7,
			"labels" => {
				for (label, given) in self.labels.iter_mut().zip(value.expect_array()?.iter().filter_map(PropertyValue::as_str)) {
					*label = given.to_string();
				}
			}
			"size" => self.size = value.expect_f32()?,
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_changed"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let is_known = self.is_method(method_name);
		if is_known {
			self.on_changed = Some(callback);
		}
		is_known
	}
}


#[derive(Default)]
pub struct DayPickerBuilder {
	inner: DayPicker,
}

impl DayPickerBuilder {
	pub fn days(mut self, days: u8) -> Self {
		self.inner.days = days & 127;
		self
	}

	/// 0 is Monday and 6 is Sunday.
	pub fn first_day(mut self, day: usize) -> Self {
		self.inner.first_day = day % 7;
		self
	}

	/// From Monday on.
	pub fn labels(mut self, labels: [impl Into<String>; 7]) -> Self {
		self.inner.labels = labels.map(Into::into);
		self
	}

	/// From Monday on, for a screen reader.
	pub fn names(mut self, names: [impl Into<String>; 7]) -> Self {
		self.inner.names = Some(names.map(Into::into));
		self
	}

	pub fn size(mut self, size: f32) -> Self {
		self.inner.size = size;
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

	/// Gets the bits of all chosen days.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> DayPicker {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::{ButtonState, MouseButton, UiTree};

	#[test]
	fn a_day_keeps_its_bit_wherever_the_week_starts() {
		for (first_day, place) in [(0, 6), (6, 0), (5, 1)] {
			let mut tree = UiTree::new();
			let id = tree.insert_root(DayPicker::builder().first_day(first_day).build());
			tree.layout_all(Vec2::new(350.0, 44.0));
			let at = Vec2::new(50.0 * place as f32 + 25.0, 20.0);
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(MouseButton::Left, state, at);
			}
			assert_eq!(tree.get_widget::<DayPicker>(id).unwrap().days, 64, "Sunday");
			assert_eq!(tree.semantics(id).unwrap().value.unwrap(), "S");
		}
	}
}
