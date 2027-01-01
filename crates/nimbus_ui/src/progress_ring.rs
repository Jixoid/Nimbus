// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use nimbus_core::{
	Animated, BoxConstraints, DrawCtx, Easing, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, RectShape};
use nimbus_theme::{DColor, MonetRole};


/// A circle that fills clockwise from the top. Its children are in the middle of it.
pub struct ProgressRing {
	pub diameter: f32,
	pub thickness: f32,
	pub color: Option<DColor>,
	pub track_color: Option<DColor>,
	/// A dot on the ring, from 0 to 1, such as where the last lap ended.
	pub marker: Option<f32>,
	value: RefCell<Animated<f32>>,
}

impl Default for ProgressRing {
	fn default() -> Self {
		Self {
			diameter: 120.0,
			thickness: 8.0,
			color: None,
			track_color: None,
			marker: None,
			value: RefCell::new(Animated::new(0.0)),
		}
	}
}

impl ProgressRing {
	pub fn new(diameter: f32, thickness: f32) -> Self {
		Self { diameter, thickness, ..Self::default() }
	}

	pub fn value(&self) -> f32 {
		*self.value.borrow().target()
	}

	/// From 0 to 1. What changes many times a second, such as a clock, needs no animation.
	pub fn set_value(&mut self, value: f32, animate: bool) {
		let value = value.clamp(0.0, 1.0);
		let shown = self.value.get_mut();
		if animate {
			shown.set_target(value, Duration::from_millis(250), Easing::EmphasizedDecelerate);
		} else {
			shown.snap_to(value);
		}
	}
}

/// Puts the children into the middle of a circle, where they have `room` in each direction.
pub(crate) fn layout_in_circle(ctx: &mut LayoutCtx, constraints: BoxConstraints, diameter: f32, room: impl Fn(f32) -> f32) -> Vec2<f32> {
	let diameter = diameter.min(constraints.max_width).min(constraints.max_height);
	let size = constraints.constrain(Vec2::new(diameter, diameter));
	let room = room(size.x.min(size.y)).max(0.0);
	for child in ctx.children() {
		let child_size = ctx.layout_child(child, BoxConstraints::new(0.0, room, 0.0, room));
		ctx.set_child_position(child, (size - child_size) * 0.5);
	}
	size
}

impl Widget for ProgressRing {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Progress, "").number(self.value().into(), 0.0, 1.0, None))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let thickness = self.thickness;
		layout_in_circle(ctx, constraints, self.diameter, |diameter| diameter - thickness * 4.0)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, center) = (&ctx.theme.monet, ctx.bounds.center());
		let radius = (ctx.bounds.width().min(ctx.bounds.height()) - self.thickness) * 0.5;
		if radius <= 0.0 {
			return;
		}
		let value = self.value.borrow();
		if value.is_animating() {
			ctx.request_redraw();
		}
		let track = self.track_color.map_or(monet[MonetRole::SurfaceContainerHighest], |color| color.get(monet));
		canvas.draw(CurveShape::arc(center, radius, 0.0, TAU, self.thickness, track));
		let color = self.color.map_or(monet[MonetRole::Primary], |color| color.get(monet));
		let value = value.value().clamp(0.0, 1.0);
		if value > 0.0 {
			canvas.draw(CurveShape::arc(center, radius, -FRAC_PI_2, value * TAU, self.thickness, color));
		}
		if let Some(marker) = self.marker {
			let (sin, cos) = (marker * TAU - FRAC_PI_2).sin_cos();
			let (at, half) = (center + Vec2::new(cos, sin) * radius, self.thickness * 0.5);
			let dot = Rect::new(at.x - half, at.y - half, half * 2.0, half * 2.0);
			canvas.draw(RectShape::new(dot, monet[MonetRole::Tertiary]).radius(half));
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.set_value(value.expect_f32()?, true),
			"diameter" => self.diameter = value.expect_f32()?,
			"thickness" => self.thickness = value.expect_f32()?,
			"marker" => self.marker = Some(value.expect_f32()?),
			"color" => self.color = Some(value.expect_dcolor()?),
			"track_color" => self.track_color = Some(value.expect_dcolor()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use crate::{Spacer, Stack};

	#[test]
	fn what_is_in_it_is_in_the_middle() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(Stack::default());
		let ring = tree.insert_child(root, ProgressRing::new(200.0, 10.0));
		let child = tree.insert_child(ring, Spacer::new(60.0, 20.0));
		tree.layout_all(Vec2::new(400.0, 300.0));
		assert_eq!(tree.bounds(ring).size(), Vec2::new(200.0, 200.0));
		assert_eq!(tree.bounds(child).center(), tree.bounds(ring).center());
		tree.layout_all(Vec2::new(90.0, 300.0));
		assert_eq!(tree.bounds(ring).size(), Vec2::new(90.0, 90.0), "it stays round");
	}

	#[test]
	fn it_holds_nothing_beyond_its_ends() {
		let mut ring = ProgressRing::default();
		ring.set_value(1.7, true);
		assert_eq!(ring.value(), 1.0);
		ring.set_value(-1.0, false);
		assert_eq!(ring.value(), 0.0);
	}
}
