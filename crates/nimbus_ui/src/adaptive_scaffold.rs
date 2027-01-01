// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, ObjectID, UiTree, Widget};
use nimbus_math::{Insets, Vec2};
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
///
/// A slot may hold more than the bar itself, such as a [`SafeArea`](crate::SafeArea) with the [`NavigationRail`] in it. Each slot
/// keeps clear only of what covers its own edges of the window: beside a rail the content has nothing to keep clear at the
/// left, and above a bar nothing at the bottom.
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

	/// The rail in the slot, which may be wrapped in other widgets.
	fn find_rail(tree: &UiTree, id: ObjectID) -> Option<ObjectID> {
		if tree.get_widget::<NavigationRail>(id).is_some() {
			return Some(id);
		}
		tree.children(id).iter().find_map(|&child| Self::find_rail(tree, child))
	}

	/// Gives the rail the width for this size, which is returned.
	fn adapt_rail(&self, tree: &mut UiTree, slot: ObjectID, expanded: bool) -> Option<f32> {
		let id = Self::find_rail(tree, slot)?;
		let wanted = (expanded, self.compact_rail_width, self.expanded_rail_width);
		let rail = tree.get_widget::<NavigationRail>(id)?;
		// Only then, or it would be laid out again each time.
		if (rail.expanded, rail.compact_width, rail.expanded_width) != wanted {
			let rail = tree.get_widget_mut::<NavigationRail>(id)?;
			(rail.expanded, rail.compact_width, rail.expanded_width) = wanted;
		}
		Some(if expanded { self.expanded_rail_width } else { self.compact_rail_width })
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
		let mut rail_width = None;
		if let Some(rail_id) = self.nav_rail {
			ctx.tree.set_visible(rail_id, show_rail);
			rail_width = self.adapt_rail(ctx.tree, rail_id, sc == SizeClass::Expanded);
		}
		if let Some(bar_id) = self.player_bar {
			ctx.tree.set_visible(bar_id, show_player_bar);
		}

		let safe = ctx.tree.safe_insets();
		let at_bottom = Insets { top: 0.0, ..safe };

		// Measure bottom dock height (either mobile bottom_bar or desktop player_bar)
		let mut bottom_h = 0.0f32;
		if show_bottom && let Some(bottom_id) = self.bottom_bar {
			let bsize = ctx.layout_child_with_insets(
				bottom_id,
				BoxConstraints {
					min_width: size.x,
					max_width: size.x,
					min_height: 0.0,
					max_height: size.y,
				},
				at_bottom,
			);
			bottom_h = bsize.y;
			ctx.set_child_position(bottom_id, Vec2::new(0.0, (size.y - bottom_h).max(0.0)));
		} else if show_player_bar && let Some(bar_id) = self.player_bar {
			let bsize = ctx.layout_child_with_insets(
				bar_id,
				BoxConstraints {
					min_width: size.x,
					max_width: size.x,
					min_height: 0.0,
					max_height: size.y,
				},
				at_bottom,
			);
			bottom_h = bsize.y;
			ctx.set_child_position(bar_id, Vec2::new(0.0, (size.y - bottom_h).max(0.0)));
		}

		let upper_h = (size.y - bottom_h).max(0.0);
		let above = Insets { bottom: if bottom_h > 0.0 { 0.0 } else { safe.bottom }, ..safe };

		let mut rail_w = 0.0f32;
		if show_rail && let Some(rail_id) = self.nav_rail {
			// What is around the rail may take all the width that it gets.
			let most = rail_width.map_or(f32::INFINITY, |width| width + safe.left).min(size.x * 0.5);
			let rsize = ctx.layout_child_with_insets(
				rail_id,
				BoxConstraints {
					min_width: 0.0,
					max_width: most,
					min_height: upper_h,
					max_height: upper_h,
				},
				Insets { right: 0.0, ..above },
			);
			rail_w = rsize.x;
			ctx.set_child_position(rail_id, Vec2::ZERO);
		}

		if let Some(content_id) = self.content {
			let content_size = Vec2::new((size.x - rail_w).max(0.0), upper_h);
			let insets = Insets { left: if rail_w > 0.0 { 0.0 } else { safe.left }, ..above };
			ctx.layout_child_with_insets(content_id, BoxConstraints::tight(content_size), insets);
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
	use crate::{Card, SafeArea, Spacer};
	use nimbus_core::Anchor;
	use nimbus_math::Rect;

	/// On its side: the camera at the left, the clock at the top and the gesture line at the bottom.
	const TURNED: Insets = Insets::new(30.0, 24.0, 10.0, 16.0);

	#[test]
	fn a_rail_in_a_safe_area_still_gets_its_width() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(AdaptiveScaffold::default());
		let content = tree.insert_child(root, SafeArea::default());
		let page = tree.insert_child(content, Spacer::new(10.0, 10.0));
		let slot = tree.insert_child(root, SafeArea::builder().right(false).build());
		let rail = tree.insert_child(slot, NavigationRail::default());
		let scaffold = tree.get_widget_mut::<AdaptiveScaffold>(root).unwrap();
		(scaffold.content, scaffold.nav_rail) = (Some(content), Some(slot));

		for (width, is_expanded, rail_width) in [(720.0, false, 80.0), (1100.0, true, 220.0), (720.0, false, 80.0)] {
			tree.layout_in_window(Rect::new(0.0, 0.0, width, 500.0), TURNED, true);
			assert_eq!(tree.get_widget::<NavigationRail>(rail).unwrap().expanded, is_expanded);
			assert_eq!(tree.bounds(rail), Rect::new(30.0, 24.0, rail_width, 500.0 - 24.0 - 16.0));
			// The rail is at the left edge, so the page has nothing to keep clear there.
			let left = 30.0 + rail_width;
			assert_eq!(tree.bounds(page), Rect::new(left, 24.0, width - left - 10.0, 500.0 - 24.0 - 16.0));
		}
	}

	#[test]
	fn only_what_is_at_an_edge_keeps_clear_of_it() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(AdaptiveScaffold::default());
		let content = tree.insert_child(root, SafeArea::default());
		let page = tree.insert_child(content, Spacer::new(10.0, 10.0));
		let bottom = tree.insert_child(root, SafeArea::default());
		let bar = tree.insert_child(bottom, Spacer::new(10.0, 60.0));
		tree.set_anchor(bar, Some(Anchor::BottomFill));
		let sheet = tree.insert_child(root, SafeArea::default());
		let over = tree.insert_child(sheet, Card::default());
		let scaffold = tree.get_widget_mut::<AdaptiveScaffold>(root).unwrap();
		(scaffold.content, scaffold.bottom_bar) = (Some(content), Some(bottom));

		let window = Rect::new(0.0, 0.0, 400.0, 800.0);
		tree.layout_in_window(window, Insets::new(0.0, 40.0, 0.0, 20.0), true);
		assert_eq!(tree.bounds(over), Rect::new(0.0, 40.0, 400.0, 740.0), "what lies over all has all edges");
		assert_eq!(tree.bounds(page).y(), 40.0);
		assert_eq!(tree.bounds(page).max.y, tree.bounds(bottom).y());
		assert_eq!(tree.bounds(bar).max.y, 780.0);

		// Without a bar the same page reaches the bottom.
		tree.get_widget_mut::<AdaptiveScaffold>(root).unwrap().bottom_bar = None;
		tree.set_visible(bottom, false);
		tree.update_layout(window, Insets::new(0.0, 40.0, 0.0, 20.0), true);
		assert_eq!(tree.bounds(page), Rect::new(0.0, 40.0, 400.0, 740.0));
	}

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
