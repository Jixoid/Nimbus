// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyError,
	PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::icon_button::IconDrawer;


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum FabVariant {
	#[default]
	Primary,
	Secondary,
	Surface,
}

/// Material 3 floating action button (icon-only or extended with label).
pub struct Fab {
	pub label: Option<String>,
	pub icon: Option<IconDrawer>,
	pub variant: FabVariant,
	pub size: f32,
	pub icon_size: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub radius: Option<f32>,
	pub elevation: f32,
	pub background: Option<DColor>,
	pub color: Option<DColor>,
	pub on_click: Option<MethodCallback>,
}

impl Default for Fab {
	fn default() -> Self {
		Self {
			label: None,
			icon: None,
			variant: FabVariant::Primary,
			size: 56.0,
			icon_size: 24.0,
			font: None,
			font_size: 14.5,
			radius: None,
			elevation: 12.0,
			background: None,
			color: None,
			on_click: None,
		}
	}
}

impl Fab {
	pub fn builder() -> FabBuilder {
		FabBuilder::new()
	}
}

impl Widget for Fab {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Button, self.label.as_deref().unwrap_or_default()))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let h = self.size.max(40.0);
		let w = if let Some(label) = &self.label
			&& !label.is_empty()
		{
			let (tw, _) = ctx.measure_text_with_font(label, self.font, self.font_size);
			let icon_w = if self.icon.is_some() { self.icon_size + 10.0 } else { 0.0 };
			(20.0 + icon_w + tw + 20.0).max(h)
		} else {
			h
		};
		constraints.constrain(Vec2::new(w.ceil(), h.ceil()))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let b = ctx.bounds;
		let radius = self.radius.unwrap_or_else(|| (b.height() * 0.28).min(16.0));

		let (mut bg, mut fg) = match self.variant {
			FabVariant::Primary => (monet[MonetRole::PrimaryContainer], monet[MonetRole::OnPrimaryContainer]),
			FabVariant::Secondary => (monet[MonetRole::SecondaryContainer], monet[MonetRole::OnSecondaryContainer]),
			FabVariant::Surface => (monet[MonetRole::SurfaceContainerHigh], monet[MonetRole::Primary]),
		};
		if let Some(c) = self.background {
			bg = c.get(monet);
		}
		if let Some(c) = self.color {
			fg = c.get(monet);
		}

		let shadow_a = if ctx.pressed {
			0.18
		} else if ctx.hovered {
			0.34
		} else {
			0.26
		};
		canvas.draw(
			RectShape::new(b, bg)
				.radius(radius)
				.shadow(Color::new(0.0, 0.0, 0.0, shadow_a), Vec2::new(0.0, 4.0), self.elevation),
		);

		if ctx.pressed || ctx.hovered {
			let base = monet[MonetRole::OnSurface];
			let a = if ctx.pressed { 0.12 } else { 0.07 };
			canvas.draw(RectShape::new(b, Color::new(base.r, base.g, base.b, a)).radius(radius));
		}

		let cy = b.center().y;
		let has_label = self.label.as_deref().is_some_and(|s| !s.is_empty());
		if has_label {
			let mut x = b.x() + 20.0;
			if let Some(draw_icon) = &self.icon {
				let ir = Rect::new(x, cy - self.icon_size * 0.5, self.icon_size, self.icon_size);
				draw_icon(ctx, canvas, ir, fg);
				x += self.icon_size + 10.0;
			}
			let label = self.label.as_deref().unwrap_or("");
			let font = Font::of(self.font, self.font_size);
			let fitted = font.fit(label, (b.max.x - 20.0 - x).max(0.0));
			let (_lw, lh) = font.measure_text(&fitted);
			canvas.draw(TextShape::new(&fitted, font, self.font_size, Vec2::new(x, cy - lh * 0.5), fg));
		} else if let Some(draw_icon) = &self.icon {
			let is = self.icon_size.min(b.width().min(b.height()) * 0.65);
			let ir = Rect::new(b.center().x - is * 0.5, cy - is * 0.5, is, is);
			draw_icon(ctx, canvas, ir, fg);
		}
	}

	fn cursor(&self) -> Cursor {
		Cursor::Pointer
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if event.is_activation() {
			if let Some(cb) = &mut self.on_click {
				cb.call(&[]);
			}
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		EventResponse::Ignored
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"label" | "text" => {
				let s = value.expect_str()?;
				self.label = if s.is_empty() { None } else { Some(s.to_string()) };
			}
			"size" => self.size = value.expect_f32()?.max(40.0),
			"icon_size" => self.icon_size = value.expect_f32()?.max(12.0),
			"font_size" => self.font_size = value.expect_f32()?.max(8.0),
			"radius" => self.radius = Some(value.expect_f32()?.max(0.0)),
			"elevation" => self.elevation = value.expect_f32()?.max(0.0),
			"background" => self.background = Some(value.expect_dcolor()?),
			"color" => self.color = Some(value.expect_dcolor()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_click"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if method_name == "on_click" {
			self.on_click = Some(callback);
			true
		} else {
			false
		}
	}
}


#[derive(Default)]
pub struct FabBuilder {
	inner: Fab,
}

impl FabBuilder {
	pub fn new() -> Self {
		Self { inner: Fab::default() }
	}

	pub fn label(mut self, label: impl Into<String>) -> Self {
		self.inner.label = Some(label.into());
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.icon = Some(Box::new(drawer));
		self
	}

	pub fn variant(mut self, variant: FabVariant) -> Self {
		self.inner.variant = variant;
		self
	}

	pub fn size(mut self, size: f32) -> Self {
		self.inner.size = size.max(40.0);
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size.max(12.0);
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size.max(8.0);
		self
	}

	pub fn radius(mut self, radius: f32) -> Self {
		self.inner.radius = Some(radius.max(0.0));
		self
	}

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Fab {
		self.inner
	}
}

impl From<FabBuilder> for Fab {
	fn from(builder: FabBuilder) -> Self {
		builder.build()
	}
}
