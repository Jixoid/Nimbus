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


pub type ChipIconDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send>;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ChipStyle {
	/// Toggleable filter chip with selected state styling.
	#[default]
	Filter,
	/// Soft surface-tinted tonal pill.
	Tonal,
	/// Bordered transparent pill.
	Outlined,
	/// Solid primary-filled pill.
	Solid,
}

/// Compact pill-shaped button or filter chip with optional leading icon.
pub struct Chip {
	pub label: String,
	pub style: ChipStyle,
	pub selected: bool,
	pub enabled: bool,
	pub height: f32,
	pub padding_x: f32,
	pub icon_size: f32,
	pub icon_gap: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub radius: Option<f32>,
	pub color: Option<DColor>,
	pub text_color: Option<DColor>,
	pub icon: Option<ChipIconDrawer>,
	pub on_click: Option<MethodCallback>,
}

impl Default for Chip {
	fn default() -> Self {
		Self {
			label: String::new(),
			style: ChipStyle::Filter,
			selected: false,
			enabled: true,
			height: 34.0,
			padding_x: 14.0,
			icon_size: 16.0,
			icon_gap: 6.0,
			font: None,
			font_size: 13.5,
			radius: None,
			color: None,
			text_color: None,
			icon: None,
			on_click: None,
		}
	}
}

impl Chip {
	pub fn new(label: impl Into<String>) -> Self {
		Self {
			label: label.into(),
			..Default::default()
		}
	}

	pub fn builder() -> ChipBuilder {
		ChipBuilder::new()
	}

	pub fn set_selected(&mut self, selected: bool) {
		self.selected = selected;
	}
}

impl Widget for Chip {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Button, &self.label).on(self.selected))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let (tw, th) = if self.label.is_empty() {
			(0.0, 0.0)
		} else {
			ctx.measure_text_with_font(&self.label, self.font, self.font_size)
		};
		let icon_w = if self.icon.is_some() {
			self.icon_size + if self.label.is_empty() { 0.0 } else { self.icon_gap }
		} else {
			0.0
		};
		let w = self.padding_x * 2.0 + icon_w + tw;
		let h = self.height.max(th + 8.0);
		constraints.constrain(Vec2::new(w.ceil(), h.ceil()))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let b = ctx.bounds;
		let radius = self.radius.unwrap_or(b.height() * 0.5);

		let (mut bg, mut fg, border) = match self.style {
			ChipStyle::Solid => (
				monet[MonetRole::Primary],
				monet[MonetRole::OnPrimary],
				None,
			),
			ChipStyle::Tonal => (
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
			ChipStyle::Outlined => (
				if self.selected {
					monet[MonetRole::SecondaryContainer]
				} else {
					Color::TRANSPARENT
				},
				if self.selected {
					monet[MonetRole::OnSecondaryContainer]
				} else {
					monet[MonetRole::OnSurface]
				},
				Some(monet[MonetRole::SurfaceOutline]),
			),
			ChipStyle::Filter => {
				if self.selected {
					(
						monet[MonetRole::SecondaryContainer],
						monet[MonetRole::OnSecondaryContainer],
						None,
					)
				} else {
					(
						Color::TRANSPARENT,
						monet[MonetRole::OnSurfaceVariant],
						Some(monet[MonetRole::SurfaceOutlineVariant]),
					)
				}
			}
		};

		if let Some(c) = self.color {
			bg = c.get(monet);
		}
		if let Some(c) = self.text_color {
			fg = c.get(monet);
		}
		if !self.enabled {
			bg.a *= 0.45;
			fg.a *= 0.45;
		}

		let mut shape = RectShape::new(b, bg).radius(radius);
		if let Some(bc) = border {
			let mut bc = bc;
			if !self.enabled {
				bc.a *= 0.45;
			}
			shape = shape.border(bc, ctx.theme.stroke.thin);
		}
		canvas.draw(shape);
		if self.enabled && (ctx.pressed || ctx.hovered) {
			let overlay = monet[MonetRole::OnSurface];
			let a = if ctx.pressed { 0.14 } else { 0.08 };
			canvas.draw(RectShape::new(b, Color::new(overlay.r, overlay.g, overlay.b, a)).radius(radius));
		}

		let mut x = b.x() + self.padding_x;
		let cy = b.center().y;
		if let Some(draw_icon) = &self.icon {
			let ir = Rect::new(x, cy - self.icon_size * 0.5, self.icon_size, self.icon_size);
			draw_icon(ctx, canvas, ir, fg);
			x += self.icon_size + self.icon_gap;
		}

		if !self.label.is_empty() {
			let font = Font::of(self.font, self.font_size);
			let max_w = (b.max.x - self.padding_x - x).max(0.0);
			let fitted = font.fit(&self.label, max_w);
			let (_lw, lh) = font.measure_text(&fitted);
			canvas.draw(TextShape::new(&fitted, font, self.font_size, Vec2::new(x, cy - lh * 0.5), fg));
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
			"label" | "text" => self.label = value.expect_str()?.to_string(),
			"selected" => self.selected = value.expect_bool()?,
			"enabled" => self.enabled = value.expect_bool()?,
			"height" => self.height = value.expect_f32()?.max(20.0),
			"font_size" => self.font_size = value.expect_f32()?.max(8.0),
			"radius" => self.radius = Some(value.expect_f32()?.max(0.0)),
			"color" => self.color = Some(value.expect_dcolor()?),
			"text_color" => self.text_color = Some(value.expect_dcolor()?),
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
pub struct ChipBuilder {
	inner: Chip,
}

impl ChipBuilder {
	pub fn new() -> Self {
		Self { inner: Chip::default() }
	}

	pub fn label(mut self, label: impl Into<String>) -> Self {
		self.inner.label = label.into();
		self
	}

	pub fn style(mut self, style: ChipStyle) -> Self {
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

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height.max(20.0);
		self
	}

	pub fn padding_x(mut self, padding_x: f32) -> Self {
		self.inner.padding_x = padding_x.max(4.0);
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size.max(8.0);
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.icon = Some(Box::new(drawer));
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

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn text_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.text_color = Some(color.into());
		self
	}

	pub fn on_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Chip {
		self.inner
	}
}

impl From<ChipBuilder> for Chip {
	fn from(builder: ChipBuilder) -> Self {
		builder.build()
	}
}
