// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::any;

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	Animated, BoxConstraints, DrawCtx, EventCtx, EventResponse, InputEvent, Interpolate, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx,
	PropertyValue, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};


pub struct Switch {
	pub label: String,
	pub checked: bool,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub color: Option<DColor>,
	pub on_changed: Option<MethodCallback>,
	pub progress: Animated<f32>,
}

impl Default for Switch {
	fn default() -> Self {
		Self {
			label: any::type_name::<Self>().to_string(),
			checked: false,
			font: None,
			font_size: 15.0,
			color: None,
			on_changed: None,
			progress: Animated::new(0.0),
		}
	}
}

pub(crate) const SWITCH_SIZE: Vec2<f32> = Vec2::new(51.0, 26.0);

/// The switch alone, which other widgets show too. `progress` goes from 0 to 1 when it is turned on.
pub(crate) fn draw_switch(ctx: &DrawCtx, canvas: &mut Canvas2D, track: Rect<f32>, progress: &Animated<f32>) {
	let monet = &ctx.theme.monet;
	let t = progress.value();
	if progress.is_animating() {
		ctx.request_redraw();
	}

	let t_clamped = t.clamp(0.0, 1.0);
	let active_bg = monet[MonetRole::Primary];
	let inactive_bg = Color::TRANSPARENT;
	let track_bg = inactive_bg.interpolate(&active_bg, t_clamped);

	let border_color = if ctx.hovered {
		monet[MonetRole::Primary]
	} else {
		monet[MonetRole::PrimaryOutline]
	};
	let border_w = (1.0 - t_clamped) * ctx.theme.stroke.thick;

	let track_radius = ctx.theme.radius.large.min(track.height() * 0.5);
	let mut track_shape = RectShape::new(track, track_bg).radius(track_radius);
	if border_w > 0.05 {
		track_shape = track_shape.border(border_color, border_w);
	}
	if t_clamped > 0.02 {
		track_shape = track_shape.noise(0.15 * t_clamped);
	}
	canvas.draw(track_shape);

	let inactive_thumb_x = track.x() + 6.0;
	let active_thumb_x = track.x() + track.width() - 18.0 - 4.0;
	let thumb_x = inactive_thumb_x.interpolate(&active_thumb_x, t);

	let thumb_size = 14.0f32.interpolate(&18.0f32, t_clamped);
	let thumb_y = track.y() + (track.height() - thumb_size) * 0.5;
	let thumb_radius = thumb_size * 0.5;

	let thumb_inactive_color = monet[MonetRole::Primary];
	let thumb_active_color = monet[MonetRole::SurfaceContainerLow];
	let thumb_color = thumb_inactive_color.interpolate(&thumb_active_color, t_clamped);

	canvas.draw(
		RectShape::new(Rect::new(thumb_x, thumb_y, thumb_size, thumb_size), thumb_color)
			.radius(thumb_radius)
			.noise(0.15 * (1.0 - t_clamped)),
	);
}

impl Widget for Switch {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Switch, &self.label).on(self.checked))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let Vec2 { x: switch_w, y: switch_h } = SWITCH_SIZE;

		if self.label.is_empty() {
			constraints.constrain(Vec2::new(switch_w, switch_h))
		} else {
			let (text_w, text_h) = ctx.measure_text_with_font(&self.label, self.font, self.font_size);
			let total_w = if constraints.max_width.is_finite() && constraints.max_width > (text_w + 8.0 + switch_w) {
				constraints.max_width
			} else {
				text_w + 8.0 + switch_w
			};
			let total_h = (text_h + 8.0).max(switch_h);
			constraints.constrain(Vec2::new(total_w.ceil(), total_h.ceil()))
		}
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let Vec2 { x: switch_w, y: switch_h } = SWITCH_SIZE;

		let track_x = if self.label.is_empty() {
			ctx.bounds.x()
		} else {
			ctx.bounds.x() + ctx.bounds.width() - switch_w
		};
		let track_y = ctx.bounds.y() + (ctx.bounds.height() - switch_h) * 0.5;
		let track_rect = Rect::new(track_x, track_y, SWITCH_SIZE.x, SWITCH_SIZE.y);

		draw_switch(ctx, canvas, track_rect, &self.progress);

		if !self.label.is_empty() {
			let (_, text_h) = Font::of(self.font, self.font_size).measure_text(&self.label);
			let text_x = ctx.bounds.x();
			let text_y = ctx.bounds.y() + (ctx.bounds.height() - text_h) * 0.5;

			let font = Font::of(self.font, self.font_size);

			let text_color = self.color.map(|c| c.get(monet)).unwrap_or_else(|| monet[MonetRole::OnSurface]);
			canvas.draw(TextShape::new(
				&font.fit(&self.label, ctx.bounds.width() - switch_w - 8.0),
				font,
				self.font_size,
				Vec2::new(text_x, text_y),
				text_color,
			));
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if event.is_activation() {
			self.checked = !self.checked;
			let target = if self.checked { 1.0 } else { 0.0 };
			self.progress.set_target_spring(target, Spring::INTERACTIVE);
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.checked);
			}
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		EventResponse::Ignored
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"checked" => {
				let b = value.expect_bool()?;
				self.checked = b;
				self.progress.snap_to(if b { 1.0 } else { 0.0 });
			}
			"text" => self.label = value.expect_str()?.to_string(),
			"font_size" => self.font_size = value.expect_f32()?,
			"color" => self.color = Some(value.expect_dcolor()?),
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if self.is_method(method_name) {
			self.on_changed = Some(callback);
			true
		} else {
			false
		}
	}
}

impl Switch {
	pub fn builder() -> SwitchBuilder {
		SwitchBuilder::new()
	}

	pub fn set_checked(&mut self, checked: bool, animate: bool) {
		self.checked = checked;
		let target = if checked { 1.0 } else { 0.0 };
		if animate {
			self.progress.set_target_spring(target, Spring::INTERACTIVE);
		} else {
			self.progress.snap_to(target);
		}
	}
}


#[derive(Default)]
pub struct SwitchBuilder {
	inner: Switch,
}

impl SwitchBuilder {
	pub fn new() -> Self {
		Self { inner: Switch::default() }
	}

	pub fn text(mut self, text: impl Into<String>) -> Self {
		self.inner.label = text.into();
		self
	}

	pub fn label(mut self, label: impl Into<String>) -> Self {
		self.inner.label = label.into();
		self
	}

	pub fn checked(mut self, checked: bool) -> Self {
		self.inner.checked = checked;
		self.inner.progress.snap_to(if checked { 1.0 } else { 0.0 });
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Switch {
		self.inner
	}
}

impl From<SwitchBuilder> for Switch {
	fn from(builder: SwitchBuilder) -> Self {
		builder.build()
	}
}
