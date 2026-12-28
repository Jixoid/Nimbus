// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


pub type TileSlotDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>) + Send>;

/// Reusable Material 3 list tile supporting click, long-press, and right-click context actions.
pub struct ListTile {
	pub title: String,
	pub subtitle: String,
	pub leading: Option<TileSlotDrawer>,
	pub trailing: Option<TileSlotDrawer>,
	pub leading_width: f32,
	pub trailing_width: f32,
	pub height: f32,
	pub padding_x: f32,
	pub radius: f32,
	pub selected: bool,
	pub title_font: Option<FontId>,
	pub subtitle_font: Option<FontId>,
	pub title_size: f32,
	pub subtitle_size: f32,
	pub on_click: Option<MethodCallback>,
	pub on_menu: Option<MethodCallback>,

	suppress_release_click: bool,
}

impl Default for ListTile {
	fn default() -> Self {
		Self {
			title: String::new(),
			subtitle: String::new(),
			leading: None,
			trailing: None,
			leading_width: 44.0,
			trailing_width: 40.0,
			height: 60.0,
			padding_x: 16.0,
			radius: 10.0,
			selected: false,
			title_font: None,
			subtitle_font: None,
			title_size: 15.0,
			subtitle_size: 13.0,
			on_click: None,
			on_menu: None,
			suppress_release_click: false,
		}
	}
}

impl ListTile {
	pub fn new(title: impl Into<String>) -> Self {
		Self {
			title: title.into(),
			..Default::default()
		}
	}

	pub fn builder() -> ListTileBuilder {
		ListTileBuilder::new()
	}
}

impl Widget for ListTile {
	fn semantics(&self) -> Option<Semantics> {
		let tile = Semantics::new(Role::Button, &self.title);
		Some(if self.subtitle.is_empty() { tile } else { tile.value(&self.subtitle) })
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			320.0
		};
		constraints.constrain(Vec2::new(w, self.height.max(40.0)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let b = ctx.bounds;

		if self.selected {
			canvas.draw(RectShape::new(b, monet[MonetRole::SecondaryContainer]).radius(self.radius));
		}
		if ctx.pressed || ctx.hovered {
			let base = monet[MonetRole::OnSurface];
			let a = if ctx.pressed { 0.12 } else { 0.06 };
			canvas.draw(RectShape::new(b, Color::new(base.r, base.g, base.b, a)).radius(self.radius));
		}

		let cy = b.center().y;
		let mut x = b.x() + self.padding_x;

		if let Some(draw_leading) = &self.leading {
			let lrect = Rect::new(x, cy - self.leading_width * 0.5, self.leading_width, self.leading_width);
			draw_leading(ctx, canvas, lrect);
			x += self.leading_width + 12.0;
		}

		let mut right = b.max.x - self.padding_x;
		if let Some(draw_trailing) = &self.trailing {
			let trect = Rect::new(
				right - self.trailing_width,
				b.y(),
				self.trailing_width,
				b.height(),
			);
			draw_trailing(ctx, canvas, trect);
			right -= self.trailing_width + 8.0;
		}

		let text_w = (right - x).max(0.0);
		let title_fg = if self.selected {
			monet[MonetRole::OnSecondaryContainer]
		} else {
			monet[MonetRole::OnSurface]
		};
		let sub_fg = if self.selected {
			monet[MonetRole::OnSecondaryContainer]
		} else {
			monet[MonetRole::OnSurfaceVariant]
		};

		let title_font = Font::of(self.title_font, self.title_size);
		let fitted_title = title_font.fit(&self.title, text_w);
		let (_, th) = title_font.measure_text(&fitted_title);

		if self.subtitle.is_empty() {
			canvas.draw(TextShape::new(
				&fitted_title,
				title_font,
				self.title_size,
				Vec2::new(x, cy - th * 0.5),
				title_fg,
			));
		} else {
			let sub_font = Font::of(self.subtitle_font, self.subtitle_size);
			let fitted_sub = sub_font.fit(&self.subtitle, text_w);
			let (_, sh) = sub_font.measure_text(&fitted_sub);
			let gap = 2.0;
			let top = cy - (th + gap + sh) * 0.5;
			canvas.draw(TextShape::new(&fitted_title, title_font, self.title_size, Vec2::new(x, top), title_fg));
			canvas.draw(TextShape::new(
				&fitted_sub,
				sub_font,
				self.subtitle_size,
				Vec2::new(x, top + th + gap),
				sub_fg,
			));
		}
	}

	fn cursor(&self) -> Cursor {
		if self.on_click.is_some() || self.on_menu.is_some() {
			Cursor::Pointer
		} else {
			Cursor::Default
		}
	}

	fn focusable(&self) -> bool {
		self.on_click.is_some() || self.on_menu.is_some()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::LongPress { .. } if self.on_menu.is_some() => {
				self.suppress_release_click = true;
				if let Some(cb) = &mut self.on_menu {
					cb.call(&[]);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Released,
				..
			} if self.on_menu.is_some() => {
				if let Some(cb) = &mut self.on_menu {
					cb.call(&[]);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::PointerCancel => {
				self.suppress_release_click = false;
				EventResponse::Ignored
			}
			_ if event.is_activation() => {
				if self.suppress_release_click {
					self.suppress_release_click = false;
					return EventResponse::Handled;
				}
				if let Some(cb) = &mut self.on_click {
					cb.call(&[]);
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}
			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"subtitle" => self.subtitle = value.expect_str()?.to_string(),
			"height" => self.height = value.expect_f32()?.max(40.0),
			"padding_x" => self.padding_x = value.expect_f32()?.max(0.0),
			"radius" => self.radius = value.expect_f32()?.max(0.0),
			"selected" => self.selected = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_click" | "on_menu")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_click" => {
				self.on_click = Some(callback);
				true
			}
			"on_menu" => {
				self.on_menu = Some(callback);
				true
			}
			_ => false,
		}
	}
}


#[derive(Default)]
pub struct ListTileBuilder {
	inner: ListTile,
}

impl ListTileBuilder {
	pub fn new() -> Self {
		Self { inner: ListTile::default() }
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
		self.inner.subtitle = subtitle.into();
		self
	}

	pub fn leading(mut self, width: f32, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>) + Send + 'static) -> Self {
		self.inner.leading_width = width;
		self.inner.leading = Some(Box::new(drawer));
		self
	}

	pub fn trailing(mut self, width: f32, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>) + Send + 'static) -> Self {
		self.inner.trailing_width = width;
		self.inner.trailing = Some(Box::new(drawer));
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height.max(40.0);
		self
	}

	pub fn padding_x(mut self, padding_x: f32) -> Self {
		self.inner.padding_x = padding_x.max(0.0);
		self
	}

	pub fn radius(mut self, radius: f32) -> Self {
		self.inner.radius = radius.max(0.0);
		self
	}

	pub fn selected(mut self, selected: bool) -> Self {
		self.inner.selected = selected;
		self
	}

	pub fn title_font(mut self, font: FontId) -> Self {
		self.inner.title_font = Some(font);
		self
	}

	pub fn subtitle_font(mut self, font: FontId) -> Self {
		self.inner.subtitle_font = Some(font);
		self
	}

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_menu<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_menu = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> ListTile {
		self.inner
	}
}

impl From<ListTileBuilder> for ListTile {
	fn from(builder: ListTileBuilder) -> Self {
		builder.build()
	}
}
