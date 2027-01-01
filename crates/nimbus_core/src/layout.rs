// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_math::{Insets, Vec2};
use nimbus_render2d::{Font, FontId, FontManager};
use crate::id::ObjectID;
use crate::node::Anchor;
use crate::tree::UiTree;


#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BoxConstraints {
	pub min_width: f32,
	pub max_width: f32,
	pub min_height: f32,
	pub max_height: f32,
}

impl BoxConstraints {
	/// Fixes the given sides, as far as the constraints allow.
	pub fn tighten(self, width: Option<f32>, height: Option<f32>) -> Self {
		let fix = |size: Option<f32>, min: f32, max: f32| size.map_or((min, max), |s| (s.clamp(min, max), s.clamp(min, max)));
		let (min_width, max_width) = fix(width, self.min_width, self.max_width);
		let (min_height, max_height) = fix(height, self.min_height, self.max_height);
		Self::new(min_width, max_width, min_height, max_height)
	}

	pub fn new(min_width: f32, max_width: f32, min_height: f32, max_height: f32) -> Self {
		Self {
			min_width: min_width.max(0.0),
			max_width: max_width.max(min_width),
			min_height: min_height.max(0.0),
			max_height: max_height.max(min_height),
		}
	}

	pub fn tight(size: Vec2<f32>) -> Self {
		Self {
			min_width: size.x.max(0.0),
			max_width: size.x.max(0.0),
			min_height: size.y.max(0.0),
			max_height: size.y.max(0.0),
		}
	}

	pub fn loose(size: Vec2<f32>) -> Self {
		Self {
			min_width: 0.0,
			max_width: size.x.max(0.0),
			min_height: 0.0,
			max_height: size.y.max(0.0),
		}
	}

	pub fn unbounded() -> Self {
		Self {
			min_width: 0.0,
			max_width: f32::INFINITY,
			min_height: 0.0,
			max_height: f32::INFINITY,
		}
	}

	pub fn constrain(&self, size: Vec2<f32>) -> Vec2<f32> {
		Vec2::new(
			size.x.clamp(self.min_width, self.max_width),
			size.y.clamp(self.min_height, self.max_height),
		)
	}

	pub fn deflate(&self, horizontal: f32, vertical: f32) -> Self {
		let min_w = (self.min_width - horizontal).max(0.0);
		let max_w = if self.max_width.is_finite() {
			(self.max_width - horizontal).max(min_w)
		} else {
			f32::INFINITY
		};

		let min_h = (self.min_height - vertical).max(0.0);
		let max_h = if self.max_height.is_finite() {
			(self.max_height - vertical).max(min_h)
		} else {
			f32::INFINITY
		};

		Self {
			min_width: min_w,
			max_width: max_w,
			min_height: min_h,
			max_height: max_h,
		}
	}

	pub fn is_tight(&self) -> bool {
		self.min_width >= self.max_width && self.min_height >= self.max_height
	}

	pub fn max_size(&self) -> Vec2<f32> {
		Vec2::new(self.max_width, self.max_height)
	}

	pub fn min_size(&self) -> Vec2<f32> {
		Vec2::new(self.min_width, self.min_height)
	}
}


pub struct LayoutCtx<'a> {
	pub tree: &'a mut UiTree,
	pub node_id: ObjectID,
}

impl<'a> LayoutCtx<'a> {
	pub fn children(&self) -> Vec<ObjectID> {
		self
			.tree
			.children(self.node_id)
			.iter()
			.copied()
			.filter(|&id| self.tree.is_visible(id))
			.collect()
	}

	pub fn all_children(&self) -> Vec<ObjectID> {
		self.tree.children(self.node_id).to_vec()
	}

	pub fn is_child_visible(&self, child_id: ObjectID) -> bool {
		self.tree.is_visible(child_id)
	}

	pub fn layout_child(&mut self, child_id: ObjectID, constraints: BoxConstraints) -> Vec2<f32> {
		self.tree.layout_node(child_id, constraints)
	}

	/// Like [`layout_child`](Self::layout_child), for a child that does not reach all edges of the window: what is in it gets
	/// `insets` as [`UiTree::safe_insets`], so that it does not keep clear of a system bar that something else is beside.
	pub fn layout_child_with_insets(&mut self, child_id: ObjectID, constraints: BoxConstraints, insets: Insets) -> Vec2<f32> {
		self.tree.layout_node_with_insets(child_id, constraints, insets)
	}

	pub fn set_child_position(&mut self, child_id: ObjectID, local_pos: Vec2<f32>) {
		self.tree.set_child_position(self.node_id, child_id, local_pos);
	}

	/// From now on this widget is laid out whenever `other` is, such as a bar that looks at how far a view beside it is
	/// scrolled. `other` has to come first in the tree, or what the bar sees is from the last time.
	pub fn follow(&mut self, other: ObjectID) {
		if let Some(node) = self.tree.node_mut(other)
			&& !node.followers.contains(&self.node_id)
		{
			node.followers.push(self.node_id);
		}
	}

	pub fn set_clip_children(&mut self, clip: bool) {
		self.tree.set_clip_children(self.node_id, clip);
	}

	pub fn child_anchor(&self, child_id: ObjectID) -> Option<Anchor> {
		self.tree.anchor(child_id)
	}

	pub fn measure_text(&self, text: &str, font_size: f32) -> (f32, f32) {
		FontManager::default_font().measure_text(text, font_size)
	}

	pub fn measure_text_with_font(&self, text: &str, font: Option<FontId>, font_size: f32) -> (f32, f32) {
		Font::of(font, font_size).measure_text(text)
	}

	pub fn measure_text_with_face(&self, face: &nimbus_render2d::FontFace, text: &str, font_size: f32) -> (f32, f32) {
		face.measure_text(text, font_size)
	}
}
