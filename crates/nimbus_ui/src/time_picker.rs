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


/// A time of day, on wheels for the hour, the minute and, with 12 hours, the half of the day. Its hours are always those from
/// 0 to 23, however it shows them.
pub struct TimePicker {
	pub on_changed: Option<MethodCallback>,
	wheels: Wheels,
	use_24h: bool,
	minute_step: u32,
	periods: [String; 2],
}

impl Default for TimePicker {
	fn default() -> Self {
		let mut picker = Self {
			on_changed: None,
			wheels: Wheels::new(32.0),
			use_24h: true,
			minute_step: 1,
			periods: ["AM".to_string(), "PM".to_string()],
		};
		picker.rebuild(0, 0);
		picker
	}
}

impl TimePicker {
	pub fn builder() -> TimePickerBuilder {
		TimePickerBuilder::default()
	}

	fn rebuild(&mut self, hour: u32, minute: u32) {
		let hours = if self.use_24h {
			Wheel::new((0..24).map(|hour| format!("{hour:02}")), true)
		} else {
			Wheel::new((0..12).map(|hour| if hour == 0 { 12 } else { hour }.to_string()), true)
		};
		let minutes = Wheel::new((0..60).step_by(self.minute_step as usize).map(|minute| format!("{minute:02}")), true);
		self.wheels.columns = vec![Column::new(hours), Column { separator: ":", ..Column::new(minutes) }];
		if !self.use_24h {
			self.wheels.columns.push(Column::new(Wheel::new(self.periods.clone(), false)));
		}
		self.set_time(hour, minute, false);
	}

	pub fn hour(&self) -> u32 {
		let hour = self.wheels.index(0) as u32;
		if self.use_24h { hour } else { hour + 12 * self.wheels.index(2) as u32 }
	}

	pub fn minute(&self) -> u32 {
		self.wheels.index(1) as u32 * self.minute_step
	}

	/// A minute between two steps becomes the one before.
	pub fn set_time(&mut self, hour: u32, minute: u32, animate: bool) {
		let hour = hour % 24;
		let on_wheel = if self.use_24h { hour } else { hour % 12 };
		let indices = [on_wheel, minute % 60 / self.minute_step, hour / 12];
		for (column, index) in self.wheels.columns.iter_mut().zip(indices) {
			column.wheel.set(index as usize, animate);
		}
	}

	pub fn set_24h(&mut self, use_24h: bool) {
		if self.use_24h != use_24h {
			let (hour, minute) = (self.hour(), self.minute());
			self.use_24h = use_24h;
			self.rebuild(hour, minute);
		}
	}

	fn set_minute_step(&mut self, step: u32) {
		let (hour, minute) = (self.hour(), self.minute());
		self.minute_step = step.clamp(1, 30);
		self.rebuild(hour, minute);
	}
}

impl Widget for TimePicker {
	fn semantics(&self) -> Option<Semantics> {
		let label = |column: &Column| column.wheel.labels[column.wheel.index()].clone();
		let parts: Vec<String> = self.wheels.columns.iter().map(label).collect();
		let period = parts.get(2).map_or(String::new(), |period| format!(" {period}"));
		Some(Semantics::new(Role::SpinBox, "").value(format!("{}:{}{period}", parts[0], parts[1])))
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
			callback.call2(self.hour(), self.minute());
		}
		response
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		let (hour, minute) = (self.hour(), self.minute());
		match key {
			"hour" => self.set_time(value.expect_f32()?.max(0.0) as u32, minute, false),
			"minute" => self.set_time(hour, value.expect_f32()?.max(0.0) as u32, false),
			"use_24h" => self.set_24h(value.expect_bool()?),
			"minute_step" => self.set_minute_step(value.expect_f32()?.max(1.0) as u32),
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
pub struct TimePickerBuilder {
	inner: TimePicker,
}

impl TimePickerBuilder {
	pub fn time(mut self, hour: u32, minute: u32) -> Self {
		self.inner.set_time(hour, minute, false);
		self
	}

	pub fn use_24h(mut self, use_24h: bool) -> Self {
		self.inner.set_24h(use_24h);
		self
	}

	/// 5 leaves only every fifth minute.
	pub fn minute_step(mut self, step: u32) -> Self {
		self.inner.set_minute_step(step);
		self
	}

	/// What the halves of the day are called, instead of AM and PM.
	pub fn periods(mut self, am: impl Into<String>, pm: impl Into<String>) -> Self {
		self.inner.periods = [am.into(), pm.into()];
		let (hour, minute) = (self.inner.hour(), self.inner.minute());
		self.inner.rebuild(hour, minute);
		self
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

	/// Gets the hour, from 0 to 23, and the minute.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> TimePicker {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::{ButtonState, MouseButton, UiTree};

	#[test]
	fn the_hours_are_the_same_however_they_are_shown() {
		for hour in 0..24 {
			let mut picker = TimePicker::builder().use_24h(false).time(hour, 7).build();
			assert_eq!((picker.hour(), picker.minute()), (hour, 7));
			picker.set_24h(true);
			assert_eq!((picker.hour(), picker.minute()), (hour, 7));
		}
		let told = |hour| TimePicker::builder().use_24h(false).time(hour, 5).build().semantics().unwrap().value.unwrap();
		assert_eq!([told(0), told(12), told(23)], ["12:05 AM", "12:05 PM", "11:05 PM"]);
	}

	#[test]
	fn steps_leave_out_minutes() {
		let mut picker = TimePicker::builder().minute_step(5).time(8, 42).build();
		assert_eq!(picker.minute(), 40);
		picker.set_time(8, 55, false);
		picker.wheels.columns[1].wheel.step(1.0);
		assert_eq!((picker.hour(), picker.minute()), (8, 0), "the hour stays");
	}

	#[test]
	fn a_tap_beside_the_middle_digits_and_a_finger_change_the_time() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let times = log.clone();
		let mut tree = UiTree::new();
		let on_changed = move |hour: i32, minute: i32| times.lock().unwrap().push((hour, minute));
		let id = tree.insert_root(TimePicker::builder().time(7, 30).on_changed(on_changed).build());
		tree.layout_all(Vec2::new(300.0, 280.0));
		let last = || log.lock().unwrap().drain(..).next_back();

		let click = |tree: &mut UiTree, at: Vec2<f32>| {
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, at);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, at);
		};
		click(&mut tree, Vec2::new(200.0, 140.0 + 56.0));
		assert_eq!(last(), Some((7, 31)));
		// That was the minute, so this is for the minute too.
		let key = |tree: &mut UiTree, name: &str, text: Option<&str>| {
			assert!(tree.dispatch_key(&InputEvent::Key { key_name: name.into(), text: text.map(Into::into), pressed: true }));
		};
		for digit in ["4", "5"] {
			key(&mut tree, digit, Some(digit));
		}
		assert_eq!(last(), Some((7, 45)));
		key(&mut tree, "ArrowLeft", None);
		key(&mut tree, "ArrowUp", None);
		assert_eq!(last(), Some((6, 45)));

		let start = Vec2::new(100.0, 140.0);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, start);
		assert_eq!(tree.dispatch_touch_scroll(start, Vec2::new(0.0, -112.0)), Some(id));
		assert!(tree.dispatch_touch_scroll_end(id));
		assert_eq!(last().unwrap().1, 45);
	}
}
