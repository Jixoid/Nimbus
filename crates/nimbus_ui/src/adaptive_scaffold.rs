// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, ObjectID, Widget};
use nimbus_math::Vec2;
use nimbus_render2d::Canvas2D;

use crate::navigation_rail::NavigationRail;
use crate::responsive::SizeClass;


/// Responsive application shell that switches between:
/// - **Compact (`< 600dp`):** `content` + optional `bottom_bar` (bottom navigation bar + mini player)
/// - **Medium (`600..840dp`):** compact `nav_rail` + `content`, optional bottom `player_bar`
/// - **Expanded (`>= 840dp`):** expanded `nav_rail` + `content`, optional bottom `player_bar`
///
/// Any child added to the scaffold that is NOT one of the registered slots is laid out full-bleed
/// over the scaffold as an overlay (e.g. `PlayerPage`, `BottomSheet`, `ToastHost`).
pub struct AdaptiveScaffold {
	pub content: Option<ObjectID>,
	pub bottom_bar: Option<ObjectID>,
	pub nav_rail: Option<ObjectID>,
	pub player_bar: Option<ObjectID>,
	pub compact_rail_width: f32,
	pub expanded_rail_width: f32,
	pub player_bar_visible: bool,
	last_size_class: Option<SizeClass>,
}

impl Default for AdaptiveScaffold {
	fn default() -> Self {
		Self {
			content: None,
			bottom_bar: None,
			nav_rail: None,
			player_bar: None,
			compact_rail_width: 80.0,
			expanded_rail_width: 220.0,
			player_bar_visible: false,
			last_size_class: None,
		}
	}
}

impl AdaptiveScaffold {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn size_class(&self) -> SizeClass {
		self.last_size_class.unwrap_or(SizeClass::Compact)
	}

	pub fn set_player_bar_visible(&mut self, visible: bool) {
		self.player_bar_visible = visible;
	}
}

impl Widget for AdaptiveScaffold {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(Vec2::new(
			if constraints.max_width.is_finite() { constraints.max_width } else { 960.0 },
			if constraints.max_height.is_finite() { constraints.max_height } else { 640.0 },
		));
		let sc = SizeClass::from_width(size.x);
		self.last_size_class = Some(sc);

		let show_rail = sc != SizeClass::Compact && self.nav_rail.is_some();
		let show_bottom = !show_rail && self.bottom_bar.is_some();
		let show_player_bar = show_rail && self.player_bar_visible && self.player_bar.is_some();

		if let Some(bottom_id) = self.bottom_bar {
			ctx.tree.set_visible(bottom_id, show_bottom);
		}
		if let Some(rail_id) = self.nav_rail {
			ctx.tree.set_visible(rail_id, show_rail);
			if let Some(rail) = ctx.tree.get_widget_mut::<NavigationRail>(rail_id) {
				rail.expanded = sc == SizeClass::Expanded;
				rail.compact_width = self.compact_rail_width;
				rail.expanded_width = self.expanded_rail_width;
			}
		}
		if let Some(bar_id) = self.player_bar {
			ctx.tree.set_visible(bar_id, show_player_bar);
		}

		// Measure bottom dock height (either mobile bottom_bar or desktop player_bar)
		let mut bottom_h = 0.0f32;
		if show_bottom && let Some(bottom_id) = self.bottom_bar {
			let bsize = ctx.layout_child(
				bottom_id,
				BoxConstraints {
					min_width: size.x,
					max_width: size.x,
					min_height: 0.0,
					max_height: size.y,
				},
			);
			bottom_h = bsize.y;
			ctx.set_child_position(bottom_id, Vec2::new(0.0, (size.y - bottom_h).max(0.0)));
		} else if show_player_bar && let Some(bar_id) = self.player_bar {
			let bsize = ctx.layout_child(
				bar_id,
				BoxConstraints {
					min_width: size.x,
					max_width: size.x,
					min_height: 0.0,
					max_height: size.y,
				},
			);
			bottom_h = bsize.y;
			ctx.set_child_position(bar_id, Vec2::new(0.0, (size.y - bottom_h).max(0.0)));
		}

		let upper_h = (size.y - bottom_h).max(0.0);

		let mut rail_w = 0.0f32;
		if show_rail && let Some(rail_id) = self.nav_rail {
			let rsize = ctx.layout_child(
				rail_id,
				BoxConstraints {
					min_width: 0.0,
					max_width: size.x * 0.5,
					min_height: upper_h,
					max_height: upper_h,
				},
			);
			rail_w = rsize.x;
			ctx.set_child_position(rail_id, Vec2::ZERO);
		}

		if let Some(content_id) = self.content {
			let content_size = Vec2::new((size.x - rail_w).max(0.0), upper_h);
			ctx.layout_child(content_id, BoxConstraints::tight(content_size));
			ctx.set_child_position(content_id, Vec2::new(rail_w, 0.0));
		}

		// Any extra child is laid out full-bleed as an overlay.
		for child in ctx.children() {
			if Some(child) == self.content
				|| Some(child) == self.bottom_bar
				|| Some(child) == self.nav_rail
				|| Some(child) == self.player_bar
			{
				continue;
			}
			ctx.layout_child(child, BoxConstraints::tight(size));
			ctx.set_child_position(child, Vec2::ZERO);
		}

		size
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}
}


#[cfg(test)]
mod tests {
	use super::*;
	use crate::Spacer;
	use nimbus_core::UiTree;

	#[test]
	fn switches_between_bottom_bar_and_navigation_rail() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(AdaptiveScaffold::default());
		let content = tree.insert_child(root, Spacer::new(100.0, 100.0));
		let bottom = tree.insert_child(root, Spacer::new(100.0, 68.0));
		let rail = tree.insert_child(root, NavigationRail::default());
		let player_bar = tree.insert_child(root, Spacer::new(100.0, 84.0));
		{
			let sc = tree.get_widget_mut::<AdaptiveScaffold>(root).unwrap();
			sc.content = Some(content);
			sc.bottom_bar = Some(bottom);
			sc.nav_rail = Some(rail);
			sc.player_bar = Some(player_bar);
			sc.player_bar_visible = true;
		}

		// Compact (< 600)
		tree.layout_all(Vec2::new(412.0, 915.0));
		assert!(tree.is_visible(bottom));
		assert!(!tree.is_visible(rail));
		assert!(!tree.is_visible(player_bar));
		assert_eq!(tree.bounds(content).width(), 412.0);
		assert_eq!(tree.bounds(content).height(), 915.0 - 68.0);

		// Medium (600..840)
		tree.layout_all(Vec2::new(720.0, 900.0));
		assert!(!tree.is_visible(bottom));
		assert!(tree.is_visible(rail));
		assert!(tree.is_visible(player_bar));
		assert!(!tree.get_widget::<NavigationRail>(rail).unwrap().expanded);
		assert_eq!(tree.bounds(rail).width(), 80.0);
		assert_eq!(tree.bounds(content).x(), 80.0);
		assert_eq!(tree.bounds(content).width(), 640.0);
		assert_eq!(tree.bounds(content).height(), 900.0 - 84.0);

		// Expanded (>= 840)
		tree.layout_all(Vec2::new(1100.0, 760.0));
		assert!(tree.get_widget::<NavigationRail>(rail).unwrap().expanded);
		assert_eq!(tree.bounds(rail).width(), 220.0);
		assert_eq!(tree.bounds(content).x(), 220.0);
		assert_eq!(tree.bounds(content).width(), 880.0);
	}
}
