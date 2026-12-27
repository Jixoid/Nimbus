// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Widget};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{DColor, MonetRole};


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum DividerOrientation {
	#[default]
	Horizontal,
	Vertical,
}

/// Thin horizontal or vertical hairline separator.
pub struct Divider {
	pub orientation: DividerOrientation,
	pub thickness: f32,
	pub inset_start: f32,
	pub inset_end: f32,
	pub color: Option<DColor>,
}

impl Default for Divider {
	fn default() -> Self {
		Self {
			orientation: DividerOrientation::Horizontal,
			thickness: 1.0,
			inset_start: 0.0,
			inset_end: 0.0,
			color: None,
		}
	}
}

impl Divider {
	pub fn horizontal() -> Self {
		Self::default()
	}

	pub fn vertical() -> Self {
		Self {
			orientation: DividerOrientation::Vertical,
			..Default::default()
		}
	}

	pub fn builder() -> DividerBuilder {
		DividerBuilder::new()
	}
}

impl Widget for Divider {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let t = self.thickness.max(0.5);
		let size = match self.orientation {
			DividerOrientation::Horizontal => {
				let w = if constraints.max_width.is_finite() {
					constraints.max_width
				} else {
					constraints.min_width
				};
				Vec2::new(w, t)
			}
			DividerOrientation::Vertical => {
				let h = if constraints.max_height.is_finite() {
					constraints.max_height
				} else {
					constraints.min_height
				};
				Vec2::new(t, h)
			}
		};
		constraints.constrain(size)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let col = self
			.color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SurfaceOutlineVariant]);
		let t = self.thickness.max(0.5);
		let b = ctx.bounds;

		let rect = match self.orientation {
			DividerOrientation::Horizontal => {
				let w = (b.width() - self.inset_start - self.inset_end).max(0.0);
				if w <= 0.0 {
					return;
				}
				Rect::new(b.x() + self.inset_start, b.y() + (b.height() - t) * 0.5, w, t)
			}
			DividerOrientation::Vertical => {
				let h = (b.height() - self.inset_start - self.inset_end).max(0.0);
				if h <= 0.0 {
					return;
				}
				Rect::new(b.x() + (b.width() - t) * 0.5, b.y() + self.inset_start, t, h)
			}
		};
		canvas.draw(RectShape::new(rect, col));
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"thickness" => self.thickness = value.expect_f32()?.max(0.5),
			"inset_start" => self.inset_start = value.expect_f32()?.max(0.0),
			"inset_end" => self.inset_end = value.expect_f32()?.max(0.0),
			"color" => self.color = Some(value.expect_dcolor()?),
			"vertical" => {
				self.orientation = if value.expect_bool()? {
					DividerOrientation::Vertical
				} else {
					DividerOrientation::Horizontal
				};
			}
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[derive(Default)]
pub struct DividerBuilder {
	inner: Divider,
}

impl DividerBuilder {
	pub fn new() -> Self {
		Self { inner: Divider::default() }
	}

	pub fn vertical(mut self) -> Self {
		self.inner.orientation = DividerOrientation::Vertical;
		self
	}

	pub fn orientation(mut self, orientation: DividerOrientation) -> Self {
		self.inner.orientation = orientation;
		self
	}

	pub fn thickness(mut self, thickness: f32) -> Self {
		self.inner.thickness = thickness.max(0.5);
		self
	}

	pub fn inset(mut self, start: f32, end: f32) -> Self {
		self.inner.inset_start = start.max(0.0);
		self.inner.inset_end = end.max(0.0);
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn build(self) -> Divider {
		self.inner
	}
}

impl From<DividerBuilder> for Divider {
	fn from(builder: DividerBuilder) -> Self {
		builder.build()
	}
}
