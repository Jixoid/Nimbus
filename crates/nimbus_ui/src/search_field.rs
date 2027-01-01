// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeState, InputEvent, IntoMethod, LayoutCtx, MethodCallback,
	MouseButton, PropertyCtx, PropertyError, PropertyValue, Semantics, TextSelection, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, FontId, RectShape};
use nimbus_theme::MonetRole;

use crate::Edit;


/// From an edge to the text, where the magnifying glass and the cross are.
const SIDE: f32 = 48.0;

/// A text field to search with. A cross empties it.
pub struct SearchField {
	pub edit: Edit,
	pub height: f32,
	clears: bool,
}

impl Default for SearchField {
	fn default() -> Self {
		let mut edit = Edit::default();
		(edit.inside, edit.font_size) = (Some((SIDE, SIDE)), 16.0);
		Self {
			edit,
			height: 48.0,
			clears: false,
		}
	}
}

impl SearchField {
	pub fn new(placeholder: impl Into<String>) -> Self {
		let mut field = Self::default();
		field.edit.placeholder = placeholder.into();
		field
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.edit.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.edit.font_size = size;
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.edit.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_enter<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.edit.on_enter = Some(MethodCallback::new(callback));
		self
	}

	pub fn text(&self) -> &str {
		self.edit.text()
	}

	pub fn set_text(&mut self, text: impl Into<String>) {
		self.edit.set_text(text);
	}

	fn is_on_cross(&self, bounds: Rect<f32>, position: Vec2<f32>) -> bool {
		!self.text().is_empty() && position.x >= bounds.max.x - SIDE && bounds.contains_point(position)
	}
}

impl Widget for SearchField {
	fn semantics(&self) -> Option<Semantics> {
		self.edit.semantics()
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 320.0 };
		constraints.constrain(Vec2::new(width, self.height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		let mut shape = RectShape::new(bounds, monet[MonetRole::SurfaceContainerHigh]).radius(bounds.height() * 0.5);
		if ctx.focused && ctx.focus_visible {
			shape = shape.border(monet[MonetRole::Primary], ctx.theme.stroke.thick);
		}
		canvas.draw(shape);

		let color = monet[MonetRole::OnSurfaceVariant];
		let glass = Vec2::new(bounds.x() + SIDE * 0.5 - 1.0, bounds.center().y - 2.0);
		let ring = Rect::new(glass.x - 6.0, glass.y - 6.0, 12.0, 12.0);
		canvas.draw(RectShape::new(ring, Color::TRANSPARENT).radius(6.0).border(color, 2.0));
		canvas.draw(CurveShape::line(glass + Vec2::new(5.0, 5.0), glass + Vec2::new(10.0, 10.0), 2.0, color));
		if !self.text().is_empty() {
			let (at, half) = (Vec2::new(bounds.max.x - SIDE * 0.5, bounds.center().y), 5.0);
			for y in [-half, half] {
				canvas.draw(CurveShape::line(at - Vec2::new(half, y), at + Vec2::new(half, y), 2.0, color));
			}
		}
		self.edit.draw(ctx, canvas);
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} if self.is_on_cross(ctx.bounds(), *position) => {
				self.clears = true;
				return EventResponse::Handled;
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} if std::mem::take(&mut self.clears) => {
				if self.is_on_cross(ctx.bounds(), *position) {
					self.edit.set_text("");
					if let Some(callback) = &self.edit.on_changed {
						callback.call1("");
					}
					ctx.request_redraw();
				}
				return EventResponse::Handled;
			}
			InputEvent::PointerCancel => self.clears = false,
			InputEvent::PointerMoved { .. } | InputEvent::Click { .. } if self.clears => return EventResponse::Handled,
			_ => {}
		}
		self.edit.handle_event(ctx, event)
	}

	fn cursor(&self) -> Cursor {
		self.edit.cursor()
	}

	fn takes_handwriting(&self) -> bool {
		self.edit.takes_handwriting()
	}

	fn text_selection(&self) -> Option<TextSelection> {
		self.edit.text_selection()
	}

	fn ime_state(&self) -> Option<ImeState> {
		self.edit.ime_state()
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"text" | "placeholder" | "font_size" => self.edit.set_property(key, value, ctx)?,
			"height" => self.height = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		self.edit.is_method(name)
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		self.edit.bind_method(method_name, callback)
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::UiTree;

	#[test]
	fn the_cross_empties_it_and_says_so() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let texts = log.clone();
		let mut tree = UiTree::new();
		let id = tree.insert_root(SearchField::new("City").on_changed(move |text: String| texts.lock().unwrap().push(text)));
		tree.layout_all(Vec2::new(300.0, 48.0));
		let click = |tree: &mut UiTree| {
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(280.0, 24.0));
			}
		};
		click(&mut tree);
		tree.get_widget_mut::<SearchField>(id).unwrap().set_text("Ankara");
		click(&mut tree);
		assert_eq!(tree.get_widget::<SearchField>(id).unwrap().text(), "");
		assert_eq!(*log.lock().unwrap(), [""]);
	}
}
