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
use nimbus_math::Vec2;
use nimbus_render2d::{Canvas2D, FontId};

use crate::wheel::{Column, Wheel, Wheels};


/// How long something takes, on wheels for the hours, minutes and seconds.
pub struct DurationPicker {
	pub on_changed: Option<MethodCallback>,
	wheels: Wheels,
	/// 0 leaves the wheel out.
	max_hours: u32,
	has_seconds: bool,
	units: [String; 3],
}

impl Default for DurationPicker {
	fn default() -> Self {
		let mut picker = Self {
			on_changed: None,
			wheels: Wheels::new(28.0),
			max_hours: 23,
			has_seconds: true,
			units: ["h", "min", "s"].map(String::from),
		};
		picker.rebuild(0);
		picker
	}
}

impl DurationPicker {
	pub fn builder() -> DurationPickerBuilder {
		DurationPickerBuilder::default()
	}

	/// How many seconds one step is, and how many steps there are, of each wheel that shows.
	fn parts(&self) -> Vec<(u32, u32, usize)> {
		let hours = (self.max_hours > 0).then_some((3600, self.max_hours + 1, 0));
		let seconds = self.has_seconds.then_some((1, 60, 2));
		hours.into_iter().chain([(60, 60, 1)]).chain(seconds).collect()
	}

	fn rebuild(&mut self, seconds: u32) {
		let column = |(_, count, unit): (u32, u32, usize)| Column {
			unit: self.units[unit].clone(),
			..Column::new(Wheel::new((0..count).map(|number| number.to_string()), true))
		};
		self.wheels.columns = self.parts().into_iter().map(column).collect();
		self.set_seconds(seconds, false);
	}

	pub fn seconds(&self) -> u32 {
		self.parts().iter().enumerate().map(|(i, (size, ..))| self.wheels.index(i) as u32 * size).sum()
	}

	/// What is more than the wheels can show becomes the most that they can.
	pub fn set_seconds(&mut self, seconds: u32, animate: bool) {
		let parts = self.parts();
		let most = parts.iter().map(|(size, count, _)| size * (count - 1)).sum();
		let mut rest = seconds.min(most);
		for (column, (size, ..)) in self.wheels.columns.iter_mut().zip(parts) {
			column.wheel.set((rest / size) as usize, animate);
			rest %= size;
		}
	}
}

impl Widget for DurationPicker {
	fn semantics(&self) -> Option<Semantics> {
		let part = |column: &Column| format!("{} {}", column.wheel.index(), column.unit);
		let parts: Vec<String> = self.wheels.columns.iter().map(part).collect();
		Some(Semantics::new(Role::SpinBox, "").value(parts.join(" ")))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		self.wheels.layout(constraints)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.wheels.draw(ctx, canvas);
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		self.wheels.owns_arrow(direction)
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let (response, has_changed) = self.wheels.handle_event(ctx, event);
		if has_changed && let Some(callback) = &self.on_changed {
			callback.call1(self.seconds());
		}
		response
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		let seconds = self.seconds();
		match key {
			"seconds" => self.set_seconds(value.expect_f32()?.max(0.0) as u32, false),
			"max_hours" => {
				self.max_hours = value.expect_f32()?.max(0.0) as u32;
				self.rebuild(seconds);
			}
			"has_seconds" => {
				self.has_seconds = value.expect_bool()?;
				self.rebuild(seconds);
			}
			"rows" => self.wheels.rows = value.expect_f32()?.max(1.0) as usize,
			"font_size" => self.wheels.font_size = value.expect_f32()?,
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
pub struct DurationPickerBuilder {
	inner: DurationPicker,
}

impl DurationPickerBuilder {
	fn change(mut self, change: impl FnOnce(&mut DurationPicker)) -> Self {
		let seconds = self.inner.seconds();
		change(&mut self.inner);
		self.inner.rebuild(seconds);
		self
	}

	/// Comes after what decides which wheels there are.
	pub fn seconds(mut self, seconds: u32) -> Self {
		self.inner.set_seconds(seconds, false);
		self
	}

	/// 0 leaves the wheel for hours out.
	pub fn max_hours(self, hours: u32) -> Self {
		self.change(|picker| picker.max_hours = hours)
	}

	/// Whether there is a wheel for seconds.
	pub fn has_seconds(self, has_seconds: bool) -> Self {
		self.change(|picker| picker.has_seconds = has_seconds)
	}

	/// What stands after the hours, minutes and seconds.
	pub fn units(self, hours: impl Into<String>, minutes: impl Into<String>, seconds: impl Into<String>) -> Self {
		let units = [hours.into(), minutes.into(), seconds.into()];
		self.change(|picker| picker.units = units)
	}

	/// How many numbers show at once. An odd number leaves no half ones.
	pub fn rows(mut self, rows: usize) -> Self {
		self.inner.wheels.rows = rows.max(1);
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.wheels.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.wheels.font_size = size;
		self
	}

	/// Gets all of it in seconds.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> DurationPicker {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn seconds_are_split_over_the_wheels() {
		let mut picker = DurationPicker::builder().seconds(3725).build();
		assert_eq!(picker.semantics().unwrap().value.unwrap(), "1 h 2 min 5 s");
		picker.set_seconds(u32::MAX, true);
		assert_eq!(picker.seconds(), 24 * 3600 - 1);
	}

	#[test]
	fn wheels_that_are_left_out_hold_nothing() {
		let picker = DurationPicker::builder().max_hours(0).has_seconds(false).seconds(725).build();
		assert_eq!((picker.seconds(), picker.wheels.columns.len()), (720, 1));
		let most = DurationPicker::builder().max_hours(0).seconds(99_999).build();
		assert_eq!(most.seconds(), 3599);
	}
}
