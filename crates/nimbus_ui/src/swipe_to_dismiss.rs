// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::time::Duration;

use nimbus_core::{
	Animated, BoxConstraints, DrawCtx, Easing, EventCtx, EventResponse, Haptic, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx,
	PropertyError, PropertyValue, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{DColor, MonetRole};

use crate::icon_button::IconDrawer;


/// How much of its width it has to be moved by, or how fast, in points per second.
const ENOUGH: f32 = 0.4;
const FAST: f32 = 900.0;
const ICON_SIZE: f32 = 24.0;

/// Takes its child away when a finger pushes it to a side. Nothing shows that this can be done and a mouse cannot do it, so
/// there has to be another way too, such as a button or a menu.
pub struct SwipeToDismiss {
	/// What is behind the child.
	pub color: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub icon: Option<IconDrawer>,
	/// After the child left. It stays away until it is removed or [`reset`](Self::reset).
	pub on_dismissed: Option<MethodCallback>,
	offset: Animated<f32>,
	is_touched: bool,
	is_leaving: bool,
	is_gone: bool,
	width: f32,
}

impl Default for SwipeToDismiss {
	fn default() -> Self {
		Self {
			color: None,
			corner_radius: None,
			icon: None,
			on_dismissed: None,
			offset: Animated::new(0.0),
			is_touched: false,
			is_leaving: false,
			is_gone: false,
			width: 0.0,
		}
	}
}

impl SwipeToDismiss {
	pub fn new<M, F: IntoMethod<M>>(on_dismissed: F) -> Self {
		Self { on_dismissed: Some(MethodCallback::new(on_dismissed)), ..Self::default() }
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.icon = Some(Box::new(drawer));
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.corner_radius = Some(radius);
		self
	}

	/// Brings the child back.
	pub fn reset(&mut self) {
		(self.is_leaving, self.is_gone) = (false, false);
		self.offset.snap_to(0.0);
	}

	fn leave(&mut self, side: f32) {
		self.is_leaving = true;
		self.offset.set_target(side * self.width, Duration::from_millis(180), Easing::Decelerate);
	}
}

impl Widget for SwipeToDismiss {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		ctx.set_clip_children(true);
		let mut size: Vec2<f32> = Vec2::ZERO;
		let offset = self.offset.value();
		for child in ctx.children() {
			let child_size = ctx.layout_child(child, constraints);
			ctx.set_child_position(child, Vec2::new(offset, 0.0));
			size = Vec2::new(size.x.max(child_size.x), size.y.max(child_size.y));
		}
		let size = constraints.constrain(size);
		self.width = size.x;
		if self.is_leaving && !self.is_gone && !self.offset.is_animating() {
			self.is_gone = true;
			if let Some(callback) = &self.on_dismissed {
				callback.call0();
			}
		}
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds, offset) = (&ctx.theme.monet, ctx.bounds, self.offset.value());
		if self.offset.is_animating() || self.is_leaving && !self.is_gone {
			ctx.request_layout();
			ctx.request_redraw();
		}
		if offset.abs() < 0.5 {
			return;
		}
		let color = self.color.map_or(monet[MonetRole::ErrorContainer], |color| color.get(monet));
		canvas.draw(RectShape::new(bounds, color).radius(self.corner_radius.unwrap_or(ctx.theme.radius.medium)));
		if let Some(draw_icon) = &self.icon {
			let x = if offset > 0.0 { bounds.x() + ICON_SIZE } else { bounds.max.x - ICON_SIZE * 2.0 };
			let mut color = monet[MonetRole::OnErrorContainer];
			color.a *= (offset.abs() / (ICON_SIZE * 2.0)).min(1.0);
			draw_icon(ctx, canvas, Rect::new(x, bounds.center().y - ICON_SIZE * 0.5, ICON_SIZE, ICON_SIZE), color);
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::TouchScroll { delta } if !self.is_leaving => {
				if !self.is_touched && delta.x.abs() <= delta.y.abs() {
					return EventResponse::Ignored;
				}
				self.is_touched = true;
				let (before, enough) = (self.offset.value(), self.width * ENOUGH);
				self.offset.snap_to(before + delta.x);
				if before.abs() < enough && self.offset.value().abs() >= enough {
					ctx.vibrate(Haptic::Tick);
				}
			}
			InputEvent::TouchScrollEnd if self.is_touched => {
				self.is_touched = false;
				let offset = self.offset.value();
				if offset.abs() >= self.width * ENOUGH {
					self.leave(offset.signum());
				} else {
					self.offset.set_target_spring(0.0, Spring::SMOOTH);
				}
			}
			InputEvent::PointerScroll { .. } => {
				let Some(velocity) = ctx.fling_velocity() else { return EventResponse::Ignored };
				let offset = self.offset.value();
				if !self.is_leaving && velocity.x.abs() > FAST && velocity.x * offset > 0.0 {
					self.leave(offset.signum());
				} else {
					// The rest of it changes nothing.
					return EventResponse::Ignored;
				}
			}
			_ => return EventResponse::Ignored,
		}
		ctx.request_layout();
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"color" => self.color = Some(value.expect_dcolor()?),
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_dismissed"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let is_known = self.is_method(method_name);
		if is_known {
			self.on_dismissed = Some(callback);
		}
		is_known
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::Arc;
	use std::sync::atomic::{AtomicU32, Ordering};

	use nimbus_core::UiTree;
	use crate::Spacer;

	#[test]
	fn only_a_long_way_takes_the_child_away() {
		let count = Arc::new(AtomicU32::new(0));
		let dismissed = count.clone();
		let mut tree = UiTree::new();
		let id = tree.insert_root(SwipeToDismiss::new(move || {
			dismissed.fetch_add(1, Ordering::Relaxed);
		}));
		let child = tree.insert_child(id, Spacer::new(300.0, 60.0));
		let size = Vec2::new(300.0, 60.0);
		tree.layout_all(size);
		assert!(!tree.dispatch_touch_scroll_to(id, Vec2::new(5.0, 9.0)), "that is for the page");

		for (way, expected) in [(-60.0, 0), (-180.0, 1)] {
			assert!(tree.dispatch_touch_scroll_to(id, Vec2::new(way, 0.0)));
			tree.layout_all(size);
			assert_eq!(tree.bounds(child).x(), way);
			assert!(tree.dispatch_touch_scroll_end(id));
			std::thread::sleep(Duration::from_millis(250));
			tree.layout_all(size);
			tree.layout_all(size);
			assert_eq!(count.load(Ordering::Relaxed), expected);
			tree.get_widget_mut::<SwipeToDismiss>(id).unwrap().reset();
		}
	}
}
