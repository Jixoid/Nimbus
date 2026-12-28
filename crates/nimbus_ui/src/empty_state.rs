// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyError,
	PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::icon_button::IconDrawer;


/// Centered placeholder shown when a list, search, or view has no content.
pub struct EmptyState {
	pub title: String,
	pub message: String,
	pub action_label: Option<String>,
	pub icon: Option<IconDrawer>,
	pub icon_size: f32,
	pub title_font: Option<FontId>,
	pub body_font: Option<FontId>,
	pub title_size: f32,
	pub body_size: f32,
	pub on_action: Option<MethodCallback>,

	action_rect: Cell<Rect<f32>>,
	action_hovered: bool,
	action_pressed: bool,
}

impl Default for EmptyState {
	fn default() -> Self {
		Self {
			title: String::new(),
			message: String::new(),
			action_label: None,
			icon: None,
			icon_size: 48.0,
			title_font: None,
			body_font: None,
			title_size: 18.0,
			body_size: 14.0,
			on_action: None,
			action_rect: Cell::new(Rect::ZERO),
			action_hovered: false,
			action_pressed: false,
		}
	}
}

impl EmptyState {
	pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
		Self {
			title: title.into(),
			message: message.into(),
			..Default::default()
		}
	}

	pub fn builder() -> EmptyStateBuilder {
		EmptyStateBuilder::new()
	}
}

impl Widget for EmptyState {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Text, format!("{}\n{}", self.title, self.message)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			320.0
		};
		let mut h = 32.0;
		if self.icon.is_some() {
			h += self.icon_size + 16.0;
		}
		if !self.title.is_empty() {
			h += self.title_size * 1.4 + 6.0;
		}
		if !self.message.is_empty() {
			h += self.body_size * 2.2;
		}
		if self.action_label.as_deref().is_some_and(|s| !s.is_empty()) {
			h += 18.0 + 38.0;
		}
		h += 32.0;
		constraints.constrain(Vec2::new(w, h.max(constraints.min_height)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let b = ctx.bounds;
		let max_text_w = (b.width() - 48.0).clamp(120.0, 420.0);
		let cx = b.center().x;

		let title_font = Font::of(self.title_font, self.title_size);
		let body_font = Font::of(self.body_font, self.body_size);

		let mut content_h = 0.0;
		if self.icon.is_some() {
			content_h += self.icon_size + 16.0;
		}
		let title_fitted = if self.title.is_empty() {
			String::new()
		} else {
			title_font.fit(&self.title, max_text_w).into_owned()
		};
		let (tw, th) = if title_fitted.is_empty() {
			(0.0, 0.0)
		} else {
			content_h += self.title_size * 1.35 + 6.0;
			title_font.measure_text(&title_fitted)
		};
		let msg_fitted = if self.message.is_empty() {
			String::new()
		} else {
			body_font.fit(&self.message, max_text_w).into_owned()
		};
		let (mw, mh) = if msg_fitted.is_empty() {
			(0.0, 0.0)
		} else {
			content_h += self.body_size * 1.4;
			body_font.measure_text(&msg_fitted)
		};
		let has_action = self.action_label.as_deref().is_some_and(|s| !s.is_empty());
		if has_action {
			content_h += 18.0 + 38.0;
		}

		let mut y = b.y() + ((b.height() - content_h) * 0.5).max(16.0);

		if let Some(draw_icon) = &self.icon {
			let ir = Rect::new(cx - self.icon_size * 0.5, y, self.icon_size, self.icon_size);
			let col = monet[MonetRole::OnSurfaceVariant];
			draw_icon(ctx, canvas, ir, Color::new(col.r, col.g, col.b, col.a * 0.65));
			y += self.icon_size + 16.0;
		}

		if !title_fitted.is_empty() {
			canvas.draw(TextShape::new(
				&title_fitted,
				title_font,
				self.title_size,
				Vec2::new(cx - tw * 0.5, y + (self.title_size * 1.35 - th) * 0.5),
				monet[MonetRole::OnSurface],
			));
			y += self.title_size * 1.35 + 6.0;
		}

		if !msg_fitted.is_empty() {
			canvas.draw(TextShape::new(
				&msg_fitted,
				body_font,
				self.body_size,
				Vec2::new(cx - mw * 0.5, y + (self.body_size * 1.4 - mh) * 0.5),
				monet[MonetRole::OnSurfaceVariant],
			));
			y += self.body_size * 1.4;
		}

		if let Some(label) = self.action_label.as_deref().filter(|s| !s.is_empty()) {
			y += 18.0;
			let btn_font = Font::of(self.title_font, 14.0);
			let (lw, lh) = btn_font.measure_text(label);
			let bw = (lw + 32.0).max(96.0);
			let bh = 38.0;
			let rect = Rect::new(cx - bw * 0.5, y, bw, bh);
			self.action_rect.set(rect);

			let bg = monet[MonetRole::SecondaryContainer];
			let fg = monet[MonetRole::OnSecondaryContainer];
			canvas.draw(RectShape::new(rect, bg).radius(bh * 0.5));
			if self.action_pressed || self.action_hovered {
				let ov = monet[MonetRole::OnSurface];
				let a = if self.action_pressed { 0.14 } else { 0.08 };
				canvas.draw(RectShape::new(rect, Color::new(ov.r, ov.g, ov.b, a)).radius(bh * 0.5));
			}
			canvas.draw(TextShape::new(
				label,
				btn_font,
				14.0,
				Vec2::new(rect.center().x - lw * 0.5, rect.center().y - lh * 0.5),
				fg,
			));
		} else {
			self.action_rect.set(Rect::ZERO);
		}
	}

	fn cursor(&self) -> Cursor {
		if self.action_hovered { Cursor::Pointer } else { Cursor::Default }
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let rect = self.action_rect.get();
		if rect.width() <= 0.0 {
			return EventResponse::Ignored;
		}
		match event {
			InputEvent::PointerMoved { position } => {
				let hov = rect.contains_point(*position);
				if hov != self.action_hovered {
					self.action_hovered = hov;
					ctx.request_redraw();
				}
			}
			InputEvent::PointerLeft => {
				if self.action_hovered {
					self.action_hovered = false;
					ctx.request_redraw();
				}
			}
			InputEvent::PointerButton {
				button: nimbus_core::MouseButton::Left,
				state: nimbus_core::ButtonState::Pressed,
				position,
			} if rect.contains_point(*position) => {
				self.action_pressed = true;
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerButton {
				button: nimbus_core::MouseButton::Left,
				state: nimbus_core::ButtonState::Released,
				position,
			} if self.action_pressed => {
				self.action_pressed = false;
				if rect.contains_point(*position)
					&& let Some(cb) = &mut self.on_action
				{
					cb.call(&[]);
				}
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerCancel if self.action_pressed => {
				self.action_pressed = false;
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			_ => {}
		}
		EventResponse::Ignored
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"message" => self.message = value.expect_str()?.to_string(),
			"action_label" => {
				let s = value.expect_str()?;
				self.action_label = if s.is_empty() { None } else { Some(s.to_string()) };
			}
			"icon_size" => self.icon_size = value.expect_f32()?.max(16.0),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_action"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if method_name == "on_action" {
			self.on_action = Some(callback);
			true
		} else {
			false
		}
	}
}


#[derive(Default)]
pub struct EmptyStateBuilder {
	inner: EmptyState,
}

impl EmptyStateBuilder {
	pub fn new() -> Self {
		Self { inner: EmptyState::default() }
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn message(mut self, message: impl Into<String>) -> Self {
		self.inner.message = message.into();
		self
	}

	pub fn action(mut self, label: impl Into<String>) -> Self {
		self.inner.action_label = Some(label.into());
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.icon = Some(Box::new(drawer));
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size.max(16.0);
		self
	}

	pub fn title_font(mut self, font: FontId) -> Self {
		self.inner.title_font = Some(font);
		self
	}

	pub fn body_font(mut self, font: FontId) -> Self {
		self.inner.body_font = Some(font);
		self
	}

	pub fn on_action<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_action = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> EmptyState {
		self.inner
	}
}

impl From<EmptyStateBuilder> for EmptyState {
	fn from(builder: EmptyStateBuilder) -> Self {
		builder.build()
	}
}
