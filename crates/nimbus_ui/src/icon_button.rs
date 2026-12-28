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


pub type IconDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send>;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum IconButtonStyle {
	#[default]
	Standard,
	Tonal,
	Filled,
	Outlined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Badge {
	Dot,
	Count(u32),
}

/// Circular or rounded-square icon button with optional dot/count badge.
pub struct IconButton {
	pub size: f32,
	pub icon_size: f32,
	pub style: IconButtonStyle,
	pub selected: bool,
	pub enabled: bool,
	pub badge: Option<Badge>,
	pub font: Option<FontId>,
	pub background: Option<DColor>,
	pub color: Option<DColor>,
	pub icon: Option<IconDrawer>,
	pub on_click: Option<MethodCallback>,
}

impl Default for IconButton {
	fn default() -> Self {
		Self {
			size: 40.0,
			icon_size: 22.0,
			style: IconButtonStyle::Standard,
			selected: false,
			enabled: true,
			badge: None,
			font: None,
			background: None,
			color: None,
			icon: None,
			on_click: None,
		}
	}
}

impl IconButton {
	pub fn new(drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		Self {
			icon: Some(Box::new(drawer)),
			..Default::default()
		}
	}

	pub fn builder() -> IconButtonBuilder {
		IconButtonBuilder::new()
	}

	pub fn set_badge(&mut self, badge: Option<Badge>) {
		self.badge = badge;
	}
}

impl Widget for IconButton {
	fn semantics(&self) -> Option<Semantics> {
		let button = Semantics::new(Role::Button, "");
		Some(if self.selected { button.on(true) } else { button })
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let s = self.size.max(24.0);
		constraints.constrain(Vec2::new(s, s))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let b = ctx.bounds;
		let side = b.width().min(b.height());
		let rect = Rect::new(b.center().x - side * 0.5, b.center().y - side * 0.5, side, side);
		let r = side * 0.5;

		let (mut bg, mut fg, border) = match self.style {
			IconButtonStyle::Filled => (
				monet[MonetRole::Primary],
				monet[MonetRole::OnPrimary],
				None,
			),
			IconButtonStyle::Tonal => (
				if self.selected {
					monet[MonetRole::SecondaryContainer]
				} else {
					monet[MonetRole::SurfaceContainerHigh]
				},
				if self.selected {
					monet[MonetRole::OnSecondaryContainer]
				} else {
					monet[MonetRole::OnSurface]
				},
				None,
			),
			IconButtonStyle::Outlined => (
				if self.selected {
					monet[MonetRole::SecondaryContainer]
				} else {
					Color::TRANSPARENT
				},
				if self.selected {
					monet[MonetRole::OnSecondaryContainer]
				} else {
					monet[MonetRole::OnSurfaceVariant]
				},
				Some(monet[MonetRole::SurfaceOutline]),
			),
			IconButtonStyle::Standard => (
				Color::TRANSPARENT,
				if self.selected {
					monet[MonetRole::Primary]
				} else {
					monet[MonetRole::OnSurfaceVariant]
				},
				None,
			),
		};

		if let Some(c) = self.background {
			bg = c.get(monet);
		}
		if let Some(c) = self.color {
			fg = c.get(monet);
		}
		if !self.enabled {
			bg.a *= 0.45;
			fg.a *= 0.45;
		}

		if bg.a > 0.001 || border.is_some() {
			let mut shape = RectShape::new(rect, bg).radius(r);
			if let Some(bc) = border {
				shape = shape.border(bc, ctx.theme.stroke.thin);
			}
			canvas.draw(shape);
		}
		if self.enabled && (ctx.pressed || ctx.hovered) {
			let overlay = monet[MonetRole::OnSurface];
			let a = if ctx.pressed { 0.14 } else { 0.08 };
			canvas.draw(RectShape::new(rect, Color::new(overlay.r, overlay.g, overlay.b, a)).radius(r));
		}

		if let Some(draw_icon) = &self.icon {
			let is = self.icon_size.min(side * 0.8);
			let ir = Rect::new(rect.center().x - is * 0.5, rect.center().y - is * 0.5, is, is);
			draw_icon(ctx, canvas, ir, fg);
		}

		if let Some(badge) = &self.badge {
			let badge_bg = monet[MonetRole::Error];
			let anchor = Vec2::new(rect.max.x - side * 0.22, rect.y() + side * 0.22);
			match badge {
				Badge::Dot => {
					let d = 7.0;
					canvas.draw(RectShape::new(Rect::new(anchor.x - d * 0.5, anchor.y - d * 0.5, d, d), badge_bg).radius(d * 0.5));
				}
				Badge::Count(n) if *n > 0 => {
					let label = if *n > 99 { "99+".to_string() } else { n.to_string() };
					let font = Font::of(self.font, 10.0);
					let (bw, bh) = font.measure_text(&label);
					let ph = (bh + 4.0).max(16.0);
					let pw = (bw + 8.0).max(ph);
					let brect = Rect::new(anchor.x - pw * 0.4, anchor.y - ph * 0.5, pw, ph);
					canvas.draw(RectShape::new(brect, badge_bg).radius(ph * 0.5));
					canvas.draw(TextShape::new(
						&label,
						font,
						10.0,
						Vec2::new(brect.x() + (pw - bw) * 0.5, brect.y() + (ph - bh) * 0.5),
						monet[MonetRole::OnError],
					));
				}
				Badge::Count(_) => {}
			}
		}
	}

	fn cursor(&self) -> Cursor {
		if self.enabled { Cursor::Pointer } else { Cursor::Default }
	}

	fn focusable(&self) -> bool {
		self.enabled
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if self.enabled && event.is_activation() {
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
			"size" => self.size = value.expect_f32()?.max(24.0),
			"icon_size" => self.icon_size = value.expect_f32()?.max(8.0),
			"selected" => self.selected = value.expect_bool()?,
			"enabled" => self.enabled = value.expect_bool()?,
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
pub struct IconButtonBuilder {
	inner: IconButton,
}

impl IconButtonBuilder {
	pub fn new() -> Self {
		Self { inner: IconButton::default() }
	}

	pub fn size(mut self, size: f32) -> Self {
		self.inner.size = size.max(24.0);
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size.max(8.0);
		self
	}

	pub fn style(mut self, style: IconButtonStyle) -> Self {
		self.inner.style = style;
		self
	}

	pub fn selected(mut self, selected: bool) -> Self {
		self.inner.selected = selected;
		self
	}

	pub fn enabled(mut self, enabled: bool) -> Self {
		self.inner.enabled = enabled;
		self
	}

	pub fn badge(mut self, badge: Badge) -> Self {
		self.inner.badge = Some(badge);
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn background(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.icon = Some(Box::new(drawer));
		self
	}

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> IconButton {
		self.inner
	}
}

impl From<IconButtonBuilder> for IconButton {
	fn from(builder: IconButtonBuilder) -> Self {
		builder.build()
	}
}
