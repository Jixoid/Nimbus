// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	BoxConstraints, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyError,
	PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


const ACTION_PADDING: f32 = 10.0;
const ACTION_HEIGHT: f32 = 36.0;

/// The title of a part of a page, with something to do for all of it at the right, such as "Show all".
pub struct SectionHeader {
	pub title: String,
	/// Without it there is only the title.
	pub action: String,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub action_font: Option<FontId>,
	pub on_action: Option<MethodCallback>,
}

impl Default for SectionHeader {
	fn default() -> Self {
		Self {
			title: String::new(),
			action: String::new(),
			font: None,
			font_size: 18.0,
			action_font: None,
			on_action: None,
		}
	}
}

impl SectionHeader {
	pub fn new(title: impl Into<String>) -> Self {
		Self { title: title.into(), ..Self::default() }
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.font_size = size;
		self
	}

	pub fn action_font(mut self, font: FontId) -> Self {
		self.action_font = Some(font);
		self
	}

	pub fn action<M, F: IntoMethod<M>>(mut self, label: impl Into<String>, callback: F) -> Self {
		self.action = label.into();
		self.on_action = Some(MethodCallback::new(callback));
		self
	}

	fn action_text_font(&self) -> Font<'static> {
		Font::of(self.action_font.or(self.font), 14.0)
	}

	fn action_rect(&self, bounds: Rect<f32>) -> Option<Rect<f32>> {
		if self.action.is_empty() {
			return None;
		}
		let width = (self.action_text_font().measure_text(&self.action).0 + ACTION_PADDING * 2.0).min(bounds.width());
		Some(Rect::new(bounds.max.x - width, bounds.center().y - ACTION_HEIGHT * 0.5, width, ACTION_HEIGHT))
	}
}

impl Widget for SectionHeader {
	fn semantics(&self) -> Option<Semantics> {
		Some(if self.action.is_empty() {
			Semantics::new(Role::Text, &self.title)
		} else {
			Semantics::new(Role::Button, &self.action).value(&self.title)
		})
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 400.0 };
		constraints.constrain(Vec2::new(width, ACTION_HEIGHT.max(self.font_size * 1.5)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		let mut right = bounds.max.x;
		if let Some(rect) = self.action_rect(bounds) {
			let color = monet[MonetRole::Primary];
			if ctx.pressed || ctx.hovered {
				let layer = Color { a: if ctx.pressed { 0.16 } else { 0.08 }, ..color };
				canvas.draw(RectShape::new(rect, layer).radius(ACTION_HEIGHT * 0.5));
			}
			let font = self.action_text_font();
			let (_, height) = font.measure_text(&self.action);
			let at = Vec2::new(rect.x() + ACTION_PADDING, rect.center().y - height * 0.5);
			canvas.draw(TextShape::new(&self.action, font, font.size(), at, color));
			right = rect.x();
		}
		let font = Font::of(self.font, self.font_size);
		let title = font.fit(&self.title, (right - bounds.x()).max(0.0));
		let (_, height) = font.measure_text(&title);
		let at = Vec2::new(bounds.x(), bounds.center().y - height * 0.5);
		canvas.draw(TextShape::new(&title, font, self.font_size, at, monet[MonetRole::OnSurface]));
	}

	fn is_hit(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> bool {
		self.action_rect(bounds).is_some_and(|rect| rect.contains_point(pos))
	}

	fn cursor(&self) -> Cursor {
		Cursor::Pointer
	}

	fn focusable(&self) -> bool {
		!self.action.is_empty()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match &self.on_action {
			Some(callback) if event.is_activation() => callback.call0(),
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"action" => self.action = value.expect_str()?.to_string(),
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_action"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let is_known = self.is_method(method_name);
		if is_known {
			self.on_action = Some(callback);
		}
		is_known
	}
}
