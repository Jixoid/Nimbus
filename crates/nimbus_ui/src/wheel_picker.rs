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


/// A wheel that is turned to one of its items, by a finger, a mouse, keys, or the digits of a number in it.
pub struct WheelPicker {
	pub on_changed: Option<MethodCallback>,
	wheels: Wheels,
}

impl Default for WheelPicker {
	fn default() -> Self {
		let mut wheels = Wheels::new(24.0);
		wheels.columns.push(Column::new(Wheel::new([], false)));
		Self { on_changed: None, wheels }
	}
}

impl WheelPicker {
	pub fn builder() -> WheelPickerBuilder {
		WheelPickerBuilder::default()
	}

	pub fn items(&self) -> &[String] {
		&self.wheels.columns[0].wheel.labels
	}

	pub fn set_items(&mut self, items: impl IntoIterator<Item = impl Into<String>>) {
		let selected = self.selected();
		let wheel = &mut self.wheels.columns[0].wheel;
		*wheel = Wheel::new(items.into_iter().map(Into::into), wheel.wraps);
		wheel.set(selected, false);
	}

	pub fn selected(&self) -> usize {
		self.wheels.index(0)
	}

	pub fn set_selected(&mut self, index: usize, animate: bool) {
		self.wheels.columns[0].wheel.set(index, animate);
	}
}

impl Widget for WheelPicker {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::SpinBox, "").item(self.items().iter().map(String::as_str), Some(self.selected())))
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
			callback.call2(self.selected(), self.items()[self.selected()].clone());
		}
		response
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"items" => self.set_items(value.expect_array()?.iter().filter_map(PropertyValue::as_str)),
			"selected" => self.set_selected(value.expect_f32()?.max(0.0) as usize, false),
			"wraps" => self.wheels.columns[0].wheel.wraps = value.expect_bool()?,
			"unit" => self.wheels.columns[0].unit = value.expect_str()?.to_string(),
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
pub struct WheelPickerBuilder {
	inner: WheelPicker,
}

impl WheelPickerBuilder {
	pub fn items(mut self, items: impl IntoIterator<Item = impl Into<String>>) -> Self {
		self.inner.set_items(items);
		self
	}

	/// Comes after the items.
	pub fn selected(mut self, index: usize) -> Self {
		self.inner.set_selected(index, false);
		self
	}

	pub fn wraps(mut self, wraps: bool) -> Self {
		self.inner.wheels.columns[0].wheel.wraps = wraps;
		self
	}

	/// What stands after the chosen item, such as "min".
	pub fn unit(mut self, unit: impl Into<String>) -> Self {
		self.inner.wheels.columns[0].unit = unit.into();
		self
	}

	/// How many items show at once. An odd number leaves no half ones.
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

	/// Gets the index and the text of the item.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> WheelPicker {
		self.inner
	}
}
