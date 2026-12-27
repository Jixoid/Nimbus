// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Widget};
use nimbus_math::Vec2;
use nimbus_render2d::Canvas2D;


/// Material 3 window width size classes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
	/// Narrow / phone portrait (`< 600dp`).
	Compact,
	/// Tablet portrait / foldable (`600..840dp`).
	Medium,
	/// Desktop / tablet landscape (`>= 840dp`).
	Expanded,
}

impl SizeClass {
	pub fn from_width(width: f32) -> Self {
		if width >= 840.0 {
			Self::Expanded
		} else if width >= 600.0 {
			Self::Medium
		} else {
			Self::Compact
		}
	}
}


/// Centers its child horizontally and constrains its width to `max_width`.
pub struct MaxWidth {
	pub max_width: f32,
	pub horizontal_padding: f32,
	pub center: bool,
}

impl Default for MaxWidth {
	fn default() -> Self {
		Self {
			max_width: 960.0,
			horizontal_padding: 0.0,
			center: true,
		}
	}
}

impl MaxWidth {
	pub fn new(max_width: f32) -> Self {
		Self {
			max_width: max_width.max(0.0),
			..Default::default()
		}
	}

	pub fn padding(mut self, horizontal_padding: f32) -> Self {
		self.horizontal_padding = horizontal_padding.max(0.0);
		self
	}

	pub fn center(mut self, center: bool) -> Self {
		self.center = center;
		self
	}
}

impl Widget for MaxWidth {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let children = ctx.children();
		if children.is_empty() {
			return constraints.constrain(Vec2::ZERO);
		}

		let avail_w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			self.max_width + self.horizontal_padding * 2.0
		};
		let inner_avail = (avail_w - self.horizontal_padding * 2.0).max(0.0);
		let child_max_w = inner_avail.min(self.max_width);
		let child_min_w = constraints.min_width.min(child_max_w);
		let child_constraints = BoxConstraints {
			min_width: child_min_w,
			max_width: child_max_w,
			min_height: constraints.min_height,
			max_height: constraints.max_height,
		};

		let mut max_child_h = 0.0f32;
		let mut max_child_w = 0.0f32;
		let mut laid_out = Vec::with_capacity(children.len());
		for child in children {
			let size = ctx.layout_child(child, child_constraints);
			max_child_w = max_child_w.max(size.x);
			max_child_h = max_child_h.max(size.y);
			laid_out.push((child, size));
		}

		let total_w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			max_child_w + self.horizontal_padding * 2.0
		};
		let total_size = constraints.constrain(Vec2::new(total_w, max_child_h));

		for (child, size) in laid_out {
			let x = if self.center {
				((total_size.x - size.x) * 0.5).max(self.horizontal_padding.min((total_size.x - size.x).max(0.0)))
			} else {
				self.horizontal_padding
			};
			ctx.set_child_position(child, Vec2::new(x, 0.0));
		}

		total_size
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"max_width" => self.max_width = value.expect_f32()?.max(0.0),
			"horizontal_padding" => self.horizontal_padding = value.expect_f32()?.max(0.0),
			"center" => self.center = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


/// Lays out children in a responsive grid whose column count adapts to the available width.
pub struct ResponsiveGrid {
	pub min_item_width: f32,
	pub max_columns: usize,
	pub min_columns: usize,
	pub gap: f32,
	pub row_gap: f32,
	pub padding: f32,
	pub fill_width: bool,
}

impl Default for ResponsiveGrid {
	fn default() -> Self {
		Self {
			min_item_width: 156.0,
			max_columns: 8,
			min_columns: 1,
			gap: 12.0,
			row_gap: 16.0,
			padding: 0.0,
			fill_width: true,
		}
	}
}

impl ResponsiveGrid {
	pub fn new(min_item_width: f32) -> Self {
		Self {
			min_item_width: min_item_width.max(24.0),
			..Default::default()
		}
	}

	pub fn builder() -> ResponsiveGridBuilder {
		ResponsiveGridBuilder::new()
	}

	pub fn columns_for_width(&self, inner_width: f32) -> usize {
		let min_cols = self.min_columns.max(1);
		let max_cols = self.max_columns.max(min_cols);
		if inner_width <= 0.0 {
			return min_cols;
		}
		let raw = ((inner_width + self.gap) / (self.min_item_width.max(1.0) + self.gap)).floor() as usize;
		raw.clamp(min_cols, max_cols)
	}
}

impl Widget for ResponsiveGrid {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let children = ctx.children();
		let avail_w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			self.min_item_width * self.min_columns.max(2) as f32 + self.gap * self.min_columns.saturating_sub(1) as f32 + self.padding * 2.0
		};
		let inner_w = (avail_w - self.padding * 2.0).max(0.0);

		if children.is_empty() {
			return constraints.constrain(Vec2::new(if self.fill_width { avail_w } else { self.padding * 2.0 }, 0.0));
		}

		let cols = self.columns_for_width(inner_w);
		let total_gap = self.gap * (cols.saturating_sub(1) as f32);
		let item_w = ((inner_w - total_gap) / cols as f32).max(1.0);
		let child_constraints = BoxConstraints {
			min_width: item_w,
			max_width: item_w,
			min_height: 0.0,
			max_height: f32::INFINITY,
		};

		let mut y = self.padding;
		for row in children.chunks(cols) {
			let mut row_h = 0.0f32;
			let mut placed = Vec::with_capacity(row.len());
			for &child in row {
				let size = ctx.layout_child(child, child_constraints);
				row_h = row_h.max(size.y);
				placed.push(child);
			}
			for (i, child) in placed.into_iter().enumerate() {
				let x = self.padding + i as f32 * (item_w + self.gap);
				ctx.set_child_position(child, Vec2::new(x, y));
			}
			y += row_h + self.row_gap;
		}
		if y > self.padding {
			y -= self.row_gap;
		}
		y += self.padding;

		let out_w = if self.fill_width { avail_w } else { self.padding * 2.0 + cols as f32 * item_w + total_gap };
		constraints.constrain(Vec2::new(out_w, y))
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"min_item_width" => self.min_item_width = value.expect_f32()?.max(24.0),
			"gap" => self.gap = value.expect_f32()?.max(0.0),
			"row_gap" => self.row_gap = value.expect_f32()?.max(0.0),
			"padding" => self.padding = value.expect_f32()?.max(0.0),
			"min_columns" => self.min_columns = (value.expect_f32()?.max(1.0)) as usize,
			"max_columns" => self.max_columns = (value.expect_f32()?.max(1.0)) as usize,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[derive(Default)]
pub struct ResponsiveGridBuilder {
	inner: ResponsiveGrid,
}

impl ResponsiveGridBuilder {
	pub fn new() -> Self {
		Self { inner: ResponsiveGrid::default() }
	}

	pub fn min_item_width(mut self, width: f32) -> Self {
		self.inner.min_item_width = width.max(24.0);
		self
	}

	pub fn min_columns(mut self, cols: usize) -> Self {
		self.inner.min_columns = cols.max(1);
		self
	}

	pub fn max_columns(mut self, cols: usize) -> Self {
		self.inner.max_columns = cols.max(1);
		self
	}

	pub fn gap(mut self, gap: f32) -> Self {
		self.inner.gap = gap.max(0.0);
		self
	}

	pub fn row_gap(mut self, row_gap: f32) -> Self {
		self.inner.row_gap = row_gap.max(0.0);
		self
	}

	pub fn padding(mut self, padding: f32) -> Self {
		self.inner.padding = padding.max(0.0);
		self
	}

	pub fn build(self) -> ResponsiveGrid {
		self.inner
	}
}

impl From<ResponsiveGridBuilder> for ResponsiveGrid {
	fn from(builder: ResponsiveGridBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use crate::Spacer;
	use nimbus_core::UiTree;

	#[test]
	fn size_class_breakpoints() {
		assert_eq!(SizeClass::from_width(360.0), SizeClass::Compact);
		assert_eq!(SizeClass::from_width(599.9), SizeClass::Compact);
		assert_eq!(SizeClass::from_width(600.0), SizeClass::Medium);
		assert_eq!(SizeClass::from_width(839.9), SizeClass::Medium);
		assert_eq!(SizeClass::from_width(840.0), SizeClass::Expanded);
		assert_eq!(SizeClass::from_width(1280.0), SizeClass::Expanded);
	}

	#[test]
	fn max_width_centers_child() {
		let mut tree = UiTree::new();
		let wrap = tree.insert_root(MaxWidth::new(600.0));
		let child = tree.insert_child(wrap, Spacer::new(800.0, 40.0));
		tree.layout_all(Vec2::new(1000.0, 200.0));
		let b = tree.bounds(child);
		assert!((b.width() - 600.0).abs() < 0.01);
		assert!((b.x() - 200.0).abs() < 0.01);
	}

	#[test]
	fn responsive_grid_adapts_columns() {
		let grid = ResponsiveGrid::builder()
			.min_item_width(160.0)
			.min_columns(2)
			.max_columns(6)
			.gap(12.0)
			.build();
		assert_eq!(grid.columns_for_width(360.0), 2);
		assert_eq!(grid.columns_for_width(540.0), 3);
		assert_eq!(grid.columns_for_width(900.0), 5);
		assert_eq!(grid.columns_for_width(1600.0), 6);

		let mut tree = UiTree::new();
		let gid = tree.insert_root(grid);
		let mut children = Vec::new();
		for _ in 0..5 {
			children.push(tree.insert_child(gid, Spacer::new(10.0, 50.0)));
		}
		tree.layout_all(Vec2::new(540.0, 400.0));
		assert_eq!(tree.bounds(children[0]).y(), tree.bounds(children[2]).y());
		assert!(tree.bounds(children[3]).y() > tree.bounds(children[0]).max.y);
		assert!((tree.bounds(children[0]).width() - tree.bounds(children[1]).width()).abs() < 0.01);
	}
}
