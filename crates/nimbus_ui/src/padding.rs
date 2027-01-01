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


/// Room around its children, which may differ on each side.
#[derive(Default)]
pub struct Padding {
	pub insets: Insets,
}

impl Padding {
	pub fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
		Self { insets: Insets::new(left, top, right, bottom) }
	}

	pub fn all(size: f32) -> Self {
		Self::new(size, size, size, size)
	}

	/// The same at the left and right, and the same at the top and bottom.
	pub fn symmetric(x: f32, y: f32) -> Self {
		Self::new(x, y, x, y)
	}
}

/// Lays the children out over each other within `insets`. Those with an anchor are placed by it in the room that is left.
pub(crate) fn layout_padded(ctx: &mut LayoutCtx, constraints: BoxConstraints, insets: Insets) -> Vec2<f32> {
	let around = Vec2::new(insets.horizontal(), insets.vertical());
	let origin = Vec2::new(insets.left, insets.top);
	let inner = constraints.deflate(around.x, around.y);

	let mut content: Vec2<f32> = Vec2::ZERO;
	let mut placed = Vec::new();
	for child in ctx.children() {
		let anchor = ctx.child_anchor(child);
		// One with an anchor is as large as it wants to be, also where its parent has to be larger.
		let size = match anchor {
			Some(_) => ctx.layout_child(child, BoxConstraints::new(0.0, inner.max_width, 0.0, inner.max_height)),
			None => ctx.layout_child(child, inner),
		};
		content = Vec2::new(content.x.max(size.x), content.y.max(size.y));
		placed.push((child, anchor, size));
	}

	let size = constraints.constrain(content + around);
	let room = Vec2::new((size.x - around.x).max(0.0), (size.y - around.y).max(0.0));
	for (child, anchor, child_size) in placed {
		let position = anchor.map_or(Vec2::ZERO, |anchor| {
			let fills = matches!(anchor, Anchor::Fill | Anchor::TopFill | Anchor::BottomFill | Anchor::LeftFill | Anchor::RightFill);
			let child_size = if fills { ctx.layout_child(child, anchor.child_constraints(room)) } else { child_size };
			anchor.position(room, child_size)
		});
		ctx.set_child_position(child, origin + position);
	}
	size
}

impl Widget for Padding {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		layout_padded(ctx, constraints, self.insets)
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		let size = value.expect_f32()?;
		match key {
			"left" => self.insets.left = size,
			"top" => self.insets.top = size,
			"right" => self.insets.right = size,
			"bottom" => self.insets.bottom = size,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use nimbus_math::Rect;
	use crate::{Spacer, Stack};

	#[test]
	fn each_side_has_its_own_room() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(Stack::default());
		let padding = tree.insert_child(root, Padding::new(1.0, 2.0, 30.0, 40.0));
		let child = tree.insert_child(padding, Spacer::new(50.0, 20.0));
		tree.layout_all(Vec2::new(400.0, 300.0));
		assert_eq!(tree.bounds(padding), Rect::new(0.0, 0.0, 81.0, 62.0));
		assert_eq!(tree.bounds(child), Rect::new(1.0, 2.0, 50.0, 20.0));
		for (anchor, expected) in [(Anchor::BottomRight, Rect::new(320.0, 240.0, 50.0, 20.0)), (Anchor::Fill, Rect::new(1.0, 2.0, 369.0, 258.0))] {
			tree.set_anchor(padding, Some(Anchor::Fill));
			tree.set_anchor(child, Some(anchor));
			tree.layout_all(Vec2::new(400.0, 300.0));
			assert_eq!(tree.bounds(child), expected);
		}
	}
}
