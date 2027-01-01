// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{Anchor, BoxConstraints, DrawCtx, LayoutCtx, ObjectID, PropertyCtx, PropertyError, PropertyValue, Role, Semantics, Widget};
use nimbus_math::{Color, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::ScrollView;


const MARGIN: f32 = 4.0;
/// Between what is at the left and the title, and how far the title is from the edge when nothing is there.
const TITLE_GAP: f32 = 12.0;
/// How far the content scrolls while the bar appears.
const FADE: f32 = 32.0;

/// The top of a page that is edge to edge, over its scroll view. It is clear until the content scrolls under it. Children with
/// an anchor at the left, such as a button to go back, come before the title and the others at the right.
pub struct TopBar {
	pub title: String,
	/// The view that it lies over. Without one it is always filled. The view has to come before the bar in the tree.
	pub scroll: Option<ObjectID>,
	/// The title shows only after the content scrolled this far, for a page that has a large one of its own.
	pub title_after: f32,
	/// Without what the system keeps at the top of the screen.
	pub height: f32,
	pub color: Option<DColor>,
	pub font: Option<FontId>,
	pub font_size: f32,
	offset: f32,
	title_x: (f32, f32),
}

impl Default for TopBar {
	fn default() -> Self {
		Self {
			title: String::new(),
			scroll: None,
			title_after: 0.0,
			height: Self::HEIGHT,
			color: None,
			font: None,
			font_size: 20.0,
			offset: 0.0,
			title_x: (0.0, 0.0),
		}
	}
}

impl TopBar {
	pub const HEIGHT: f32 = 56.0;

	pub fn new(title: impl Into<String>) -> Self {
		Self { title: title.into(), ..Self::default() }
	}

	pub fn over(mut self, scroll: ObjectID) -> Self {
		self.scroll = Some(scroll);
		self
	}

	pub fn title_after(mut self, distance: f32) -> Self {
		self.title_after = distance;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.font_size = size;
		self
	}

	/// How much of the background and of the title shows.
	fn shown(&self) -> (f32, f32) {
		if self.scroll.is_none() {
			return (1.0, 1.0);
		}
		let after = |start: f32| ((self.offset - start) / FADE).clamp(0.0, 1.0);
		if self.title_after > 0.0 { (after(self.title_after - FADE), after(self.title_after)) } else { (after(0.0), 1.0) }
	}
}

impl Widget for TopBar {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Text, &self.title))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		if let Some(scroll) = self.scroll {
			ctx.follow(scroll);
			self.offset = ctx.tree.get_widget::<ScrollView>(scroll).map_or(0.0, |view| view.scroll_y.offset);
		}
		let safe = ctx.tree.safe_insets();
		let width = if constraints.max_width.is_finite() { constraints.max_width } else { 400.0 };
		let size = constraints.constrain(Vec2::new(width, safe.top + self.height));
		let room = BoxConstraints::new(0.0, size.x, 0.0, self.height);
		let (mut left, mut right) = (safe.left + MARGIN, size.x - safe.right - MARGIN);
		let (before, mut after): (Vec<_>, Vec<_>) = ctx.children().into_iter().partition(|&child| {
			matches!(ctx.child_anchor(child), Some(Anchor::TopLeft | Anchor::CenterLeft | Anchor::BottomLeft | Anchor::LeftFill))
		});
		for child in before {
			let child_size = ctx.layout_child(child, room);
			ctx.set_child_position(child, Vec2::new(left, safe.top + (self.height - child_size.y) * 0.5));
			left += child_size.x;
		}
		after.reverse();
		for child in after {
			let child_size = ctx.layout_child(child, room);
			right -= child_size.x;
			ctx.set_child_position(child, Vec2::new(right, safe.top + (self.height - child_size.y) * 0.5));
		}
		self.title_x = (left + TITLE_GAP, right - TITLE_GAP);
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		let (filled, title) = self.shown();
		let fade = |color: Color, part: f32| Color { a: color.a * part, ..color };
		if filled > 0.0 {
			let color = self.color.map_or(monet[MonetRole::SurfaceContainerLow], |color| color.get(monet));
			canvas.draw(RectShape::new(bounds, fade(color, filled)));
		}
		if title > 0.0 && !self.title.is_empty() {
			let font = Font::of(self.font, self.font_size);
			let text = font.fit(&self.title, (self.title_x.1 - self.title_x.0).max(0.0));
			let (_, height) = font.measure_text(&text);
			let at = Vec2::new(bounds.x() + self.title_x.0, bounds.max.y - (self.height + height) * 0.5);
			canvas.draw(TextShape::new(&text, font, self.font_size, at, fade(monet[MonetRole::OnSurface], title)));
		}
	}

	// Where it is clear, the content under it can be pressed.
	fn is_hit(&self, _bounds: nimbus_math::Rect<f32>, _pos: Vec2<f32>) -> bool {
		self.shown().0 > 0.5
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"title_after" => self.title_after = value.expect_f32()?,
			"height" => self.height = value.expect_f32()?,
			"color" => self.color = Some(value.expect_dcolor()?),
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::{Insets, UiTree};
	use nimbus_math::Rect;
	use crate::{Spacer, Stack};

	#[test]
	fn it_fills_when_the_content_scrolls_under_it() {
		let window = Rect::new(0.0, 0.0, 400.0, 800.0);
		let insets = Insets::new(0.0, 30.0, 0.0, 20.0);
		let mut tree = UiTree::new();
		let root = tree.insert_root(Stack::default());
		let scroll = tree.insert_child(root, ScrollView::default());
		tree.set_anchor(scroll, Some(Anchor::Fill));
		tree.insert_child(scroll, Spacer::new(100.0, 3000.0));
		let bar = tree.insert_child(root, TopBar::new("Alarms").over(scroll).title_after(100.0));
		tree.set_anchor(bar, Some(Anchor::TopFill));
		let back = tree.insert_child(bar, Spacer::new(48.0, 48.0));
		tree.set_anchor(back, Some(Anchor::CenterLeft));
		let actions = [0, 1].map(|_| tree.insert_child(bar, Spacer::new(40.0, 40.0)));
		tree.update_layout(window, insets, true);
		assert_eq!(tree.bounds(bar), Rect::new(0.0, 0.0, 400.0, 86.0));
		assert_eq!((tree.bounds(back).x(), tree.bounds(back).center().y), (4.0, 58.0));
		assert_eq!(actions.map(|action| tree.bounds(action).x()), [316.0, 356.0]);

		let shown = |tree: &UiTree| tree.get_widget::<TopBar>(bar).unwrap().shown();
		assert_eq!(shown(&tree), (0.0, 0.0));
		for (delta, expected) in [(-100.0, (1.0, 0.0)), (-32.0, (1.0, 1.0)), (132.0, (0.0, 0.0))] {
			// Only the view asks for a layout, and the bar comes along.
			assert!(tree.dispatch_touch_scroll_to(scroll, Vec2::new(0.0, delta)));
			assert!(tree.wants_layout() && !tree.needs_layout);
			tree.update_layout(window, insets, true);
			assert_eq!(shown(&tree), expected);
		}
	}
}
