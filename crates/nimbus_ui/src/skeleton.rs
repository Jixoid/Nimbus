// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::f32::consts::TAU;
use nimbus_except::Instant;

use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Widget};
use nimbus_math::{Color, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{DColor, MonetRole};


#[derive(Copy, Clone, Debug, PartialEq)]
pub enum SkeletonShape {
	Rect,
	Rounded(f32),
	Circle,
}

impl Default for SkeletonShape {
	fn default() -> Self {
		Self::Rounded(8.0)
	}
}

/// Pulsing placeholder block used while async content is loading.
pub struct Skeleton {
	pub width: Option<f32>,
	pub height: f32,
	pub shape: SkeletonShape,
	pub color: Option<DColor>,
	pub animated: bool,
	start_time: Instant,
}

impl Default for Skeleton {
	fn default() -> Self {
		Self {
			width: None,
			height: 16.0,
			shape: SkeletonShape::Rounded(8.0),
			color: None,
			animated: true,
			start_time: Instant::now(),
		}
	}
}

impl Skeleton {
	pub fn new(height: f32) -> Self {
		Self {
			height: height.max(1.0),
			..Default::default()
		}
	}

	pub fn line(width: Option<f32>, height: f32) -> Self {
		Self {
			width,
			height: height.max(1.0),
			shape: SkeletonShape::Rounded((height * 0.4).min(8.0)),
			..Default::default()
		}
	}

	pub fn circle(diameter: f32) -> Self {
		Self {
			width: Some(diameter.max(4.0)),
			height: diameter.max(4.0),
			shape: SkeletonShape::Circle,
			..Default::default()
		}
	}

	pub fn rounded(width: Option<f32>, height: f32, radius: f32) -> Self {
		Self {
			width,
			height: height.max(1.0),
			shape: SkeletonShape::Rounded(radius.max(0.0)),
			..Default::default()
		}
	}

	pub fn builder() -> SkeletonBuilder {
		SkeletonBuilder::new()
	}
}

impl Widget for Skeleton {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = self.width.unwrap_or_else(|| {
			if constraints.max_width.is_finite() {
				constraints.max_width
			} else {
				160.0
			}
		});
		constraints.constrain(Vec2::new(w, self.height.max(1.0)))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		if self.animated {
			ctx.request_redraw();
		}

		let b = ctx.bounds;
		if b.width() <= 0.0 || b.height() <= 0.0 {
			return;
		}

		let monet = &ctx.theme.monet;
		let base = self
			.color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SurfaceContainerHighest]);
		let pulse = if self.animated {
			let t = self.start_time.elapsed().as_secs_f32() * 0.85;
			0.55 + 0.40 * (t * TAU).sin() * 0.5 + 0.20
		} else {
			0.8
		};
		let col = Color::new(base.r, base.g, base.b, (base.a * pulse.clamp(0.35, 1.0)).clamp(0.0, 1.0));
		let radius = match self.shape {
			SkeletonShape::Rect => 0.0,
			SkeletonShape::Rounded(r) => r.min(b.width().min(b.height()) * 0.5),
			SkeletonShape::Circle => b.width().min(b.height()) * 0.5,
		};
		canvas.draw(RectShape::new(b, col).radius(radius));
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"width" => self.width = Some(value.expect_f32()?.max(1.0)),
			"height" => self.height = value.expect_f32()?.max(1.0),
			"animated" => self.animated = value.expect_bool()?,
			"radius" => self.shape = SkeletonShape::Rounded(value.expect_f32()?.max(0.0)),
			"color" => self.color = Some(value.expect_dcolor()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[derive(Default)]
pub struct SkeletonBuilder {
	inner: Skeleton,
}

impl SkeletonBuilder {
	pub fn new() -> Self {
		Self { inner: Skeleton::default() }
	}

	pub fn width(mut self, width: f32) -> Self {
		self.inner.width = Some(width.max(1.0));
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height.max(1.0);
		self
	}

	pub fn shape(mut self, shape: SkeletonShape) -> Self {
		self.inner.shape = shape;
		self
	}

	pub fn animated(mut self, animated: bool) -> Self {
		self.inner.animated = animated;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn build(self) -> Skeleton {
		self.inner
	}
}

impl From<SkeletonBuilder> for Skeleton {
	fn from(builder: SkeletonBuilder) -> Self {
		builder.build()
	}
}
