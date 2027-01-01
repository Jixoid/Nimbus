// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{Anchor, BoxConstraints, DrawCtx, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Widget};
use nimbus_math::{Insets, Vec2};
use nimbus_render2d::Canvas2D;


/// Keeps its children clear of the system bars, the camera cutout and the keyboard in a window that is
/// edge to edge. It has to reach the edges of the window itself, or be in an
/// [`AdaptiveScaffold`](crate::AdaptiveScaffold), which tells it what edges it is at. In other windows it adds nothing.
pub struct SafeArea {
	pub left: bool,
	pub top: bool,
	pub right: bool,
	pub bottom: bool,
}

impl Default for SafeArea {
	fn default() -> Self {
		Self {
			left: true,
			top: true,
			right: true,
			bottom: true,
		}
	}
}

impl SafeArea {
	pub fn builder() -> SafeAreaBuilder {
		SafeAreaBuilder::new()
	}
}

impl Widget for SafeArea {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let safe = ctx.tree.safe_insets();
		let on = |edge: bool, size: f32| if edge { size } else { 0.0 };
		let pad = Insets::new(
			on(self.left, safe.left),
			on(self.top, safe.top),
			on(self.right, safe.right),
			on(self.bottom, safe.bottom),
		);
		let inner = constraints.deflate(pad.horizontal(), pad.vertical());

		let mut content: Vec2<f32> = Vec2::ZERO;
		let mut placed = Vec::new();
		for child in ctx.children() {
			let anchor = ctx.child_anchor(child).unwrap_or(Anchor::Fill);
			let size = if inner.max_width.is_finite() && inner.max_height.is_finite() {
				ctx.layout_child(child, anchor.child_constraints(inner.max_size()))
			} else {
				ctx.layout_child(child, inner)
			};
			content = Vec2::new(content.x.max(size.x), content.y.max(size.y));
			placed.push((child, anchor, size));
		}
		let area = inner.constrain(content);
		for (child, anchor, size) in placed {
			ctx.set_child_position(child, Vec2::new(pad.left, pad.top) + anchor.position(area, size));
		}
		constraints.constrain(area + Vec2::new(pad.horizontal(), pad.vertical()))
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"left" => self.left = value.expect_bool()?,
			"top" => self.top = value.expect_bool()?,
			"right" => self.right = value.expect_bool()?,
			"bottom" => self.bottom = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[derive(Default)]
pub struct SafeAreaBuilder {
	inner: SafeArea,
}

impl SafeAreaBuilder {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn left(mut self, keep_clear: bool) -> Self {
		self.inner.left = keep_clear;
		self
	}

	pub fn top(mut self, keep_clear: bool) -> Self {
		self.inner.top = keep_clear;
		self
	}

	pub fn right(mut self, keep_clear: bool) -> Self {
		self.inner.right = keep_clear;
		self
	}

	pub fn bottom(mut self, keep_clear: bool) -> Self {
		self.inner.bottom = keep_clear;
		self
	}

	pub fn build(self) -> SafeArea {
		self.inner
	}
}

impl From<SafeAreaBuilder> for SafeArea {
	fn from(builder: SafeAreaBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use nimbus_math::Rect;
	use crate::{Dialog, Stack};

	const WINDOW: Rect<f32> = Rect {
		min: Vec2::new(0.0, 0.0),
		max: Vec2::new(400.0, 800.0),
	};
	const BARS: Insets = Insets::new(0.0, 40.0, 0.0, 20.0);

	#[test]
	fn keeps_only_the_edges_it_is_asked_for_clear() {
		let mut tree = UiTree::new();
		let area = tree.insert_root(SafeArea::builder().bottom(false).build());
		let page = tree.insert_child(area, Stack::default());
		tree.layout_in_window(WINDOW, BARS, true);
		assert_eq!(tree.bounds(area), WINDOW);
		assert_eq!(tree.bounds(page), Rect::new(0.0, 40.0, 400.0, 760.0));
	}

	#[test]
	fn adds_nothing_where_the_window_already_keeps_clear() {
		let mut tree = UiTree::new();
		let area = tree.insert_root(SafeArea::default());
		let page = tree.insert_child(area, Stack::default());
		tree.layout_in_window(WINDOW, BARS, false);
		assert_eq!(tree.bounds(page), Rect::new(0.0, 40.0, 400.0, 740.0));
	}

	#[test]
	fn a_dialog_is_in_the_same_place_in_both_kinds_of_window() {
		let top = |edge_to_edge: bool| {
			let mut tree = UiTree::new();
			let dialog = tree.insert_root(Dialog::builder().title("Hi").open(true).build());
			let child = tree.insert_child(dialog, Stack::default());
			tree.layout_in_window(WINDOW, Insets::new(0.0, 40.0, 0.0, 300.0), edge_to_edge);
			tree.bounds(child).min
		};
		assert_eq!(top(true), top(false));
	}
}
