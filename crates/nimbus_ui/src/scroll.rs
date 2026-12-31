// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::time::Duration;

use nimbus_core::{
	Animated, BoxConstraints, ButtonState, DrawCtx, Easing, EventCtx, EventResponse, InputEvent, Instant, LayoutCtx, MouseButton,
	PropertyCtx, PropertyValue, Spring, Widget, fling_distance,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::{MonetRole, Theme};


/// Space kept around a focused widget that scrolls into view.
pub(crate) const REVEAL_MARGIN: f32 = 8.0;


/// Per second, how fast the stretch from a hit at the end comes and goes. It is a spring without swinging.
const REBOUND_RATE: f32 = 12.0;

/// Points per second above which a finger always gets to the next stop, however little it moved.
const NEXT_STOP_SPEED: f32 = 350.0;
/// Brings the content to a stop, without swinging.
const STOP_SPRING: Spring = Spring { mass: 1.0, stiffness: 170.0, damping: 26.0 };

/// The stretch after content ran into its end by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rebound {
	start: Instant,
	/// Points per second.
	speed: f32,
}

impl Rebound {
	fn value_at(&self, now: Instant) -> f32 {
		let t = now.duration_since(self.start).as_secs_f32();
		self.speed * t * (-REBOUND_RATE * t).exp()
	}

	fn is_over(&self, now: Instant) -> bool {
		now.duration_since(self.start).as_secs_f32() > 1.0 / REBOUND_RATE && self.value_at(now).abs() < 0.5
	}
}


#[derive(Clone, Debug, PartialEq)]
pub struct ScrollState {
	pub offset: f32,
	pub anim: Animated<f32>,
	pub overscroll: Animated<f32>,
	pub content_size: f32,
	pub viewport_size: f32,
	pub is_dragging: bool,
	pub drag_start_pos: f32,
	pub drag_start_offset: f32,
	pub hovered: bool,
	pub touch_scrolling: bool,
	rebound: Option<Rebound>,
	/// How far it is from one place to the next where the content may rest. The start and the end are such places too.
	stops: Option<f32>,
	/// The fling chose its stop, and the rest of it changes nothing.
	has_aimed: bool,
}

impl Default for ScrollState {
	fn default() -> Self {
		Self {
			offset: 0.0,
			anim: Animated::new(0.0),
			overscroll: Animated::new(0.0),
			content_size: 0.0,
			viewport_size: 0.0,
			is_dragging: false,
			drag_start_pos: 0.0,
			drag_start_offset: 0.0,
			hovered: false,
			touch_scrolling: false,
			rebound: None,
			stops: None,
			has_aimed: false,
		}
	}
}

impl ScrollState {
	pub fn new() -> Self {
		Self::default()
	}

	/// From now on the content comes to rest only at multiples of `distance`, and at the end. `None` lets it rest anywhere.
	pub fn set_stops(&mut self, distance: Option<f32>) {
		self.stops = distance.filter(|&distance| distance > 1.0);
	}

	/// The stop next to an offset.
	fn stop_at(&self, offset: f32) -> f32 {
		let max = self.max_offset();
		let Some(distance) = self.stops else { return offset.clamp(0.0, max) };
		let stop = ((offset / distance).round() * distance).clamp(0.0, max);
		if (max - offset).abs() < (stop - offset).abs() { max } else { stop }
	}

	/// Goes to the stop that a finger with this speed was heading for.
	fn settle(&mut self, velocity: f32) -> bool {
		let Some(distance) = self.stops else { return false };
		let from = self.anim.value();
		let mut to = self.stop_at(from - fling_distance(velocity));
		if velocity.abs() > NEXT_STOP_SPEED && (to - from) * -velocity <= 0.0 {
			// It would go back, although the finger went on.
			to = self.stop_at(if velocity < 0.0 { (from / distance).floor() + 1.0 } else { (from / distance).ceil() - 1.0 } * distance);
		}
		if (to - from).abs() < 0.5 {
			self.snap_to(to);
			let is_against_end = velocity.abs() > NEXT_STOP_SPEED;
			if is_against_end {
				self.rebound = Some(Rebound { start: Instant::now(), speed: velocity });
			}
			return is_against_end;
		}
		self.anim.set_target_spring_from(to, STOP_SPRING, -velocity);
		true
	}

	pub fn max_offset(&self) -> f32 {
		(self.content_size - self.viewport_size).max(0.0)
	}

	pub fn is_scrollable(&self) -> bool {
		self.max_offset() > 0.5
	}

	pub fn is_animating(&self) -> bool {
		self.anim.is_animating() || self.overscroll.is_animating() || self.rebound.is_some_and(|rebound| !rebound.is_over(Instant::now()))
	}

	pub fn target_offset(&self) -> f32 {
		*self.anim.target()
	}

	pub fn sync(&mut self) -> f32 {
		self.offset = self.anim.value().clamp(0.0, self.max_offset());
		self.offset
	}

	pub fn snap_to(&mut self, offset: f32) {
		self.offset = offset.clamp(0.0, self.max_offset());
		self.anim.snap_to(self.offset);
	}

	pub fn update(&mut self, content_size: f32, viewport_size: f32) {
		self.content_size = content_size;
		self.viewport_size = viewport_size;
		let max_off = self.max_offset();
		if self.offset > max_off {
			self.offset = max_off;
			self.anim.snap_to(max_off);
		}
	}

	pub fn apply_scroll(&mut self, delta: f32) -> bool {
		if !self.is_scrollable() {
			return false;
		}
		let current_target = *self.anim.target();
		let new_target = match self.stops {
			// Each notch of a wheel is one stop.
			Some(distance) if delta != 0.0 => self.stop_at(current_target - delta.signum() * delta.abs().max(distance)),
			_ => (current_target - delta).clamp(0.0, self.max_offset()),
		};
		if (new_target - current_target).abs() < 0.001 {
			return false;
		}
		self.anim.set_target(new_target, Duration::from_millis(160), Easing::Decelerate);
		self.offset = self.anim.value();
		true
	}

	/// Scrolls the least that brings `start..end` of the content into view.
	pub fn show(&mut self, start: f32, end: f32) -> bool {
		let target = self.target_offset();
		let to = if start < target || end - start > self.viewport_size {
			start
		} else if end > target + self.viewport_size {
			end - self.viewport_size
		} else {
			return false;
		};
		self.apply_scroll(target - to)
	}

	pub fn apply_touch_scroll(&mut self, delta: f32) -> bool {
		if !self.is_scrollable() {
			return false;
		}

		if let Some(rebound) = self.rebound.take() {
			self.overscroll.snap_to(self.overscroll.value() + rebound.value_at(Instant::now()));
		}
		let mut remaining = delta;
		let cur_over = self.overscroll.value();
		if cur_over.abs() > 0.01 && (cur_over * remaining) < 0.0 {
			let next_over = cur_over + remaining;
			if (cur_over > 0.0 && next_over <= 0.0) || (cur_over < 0.0 && next_over >= 0.0) {
				remaining = next_over;
				self.overscroll.snap_to(0.0);
			} else {
				self.overscroll.snap_to(next_over);
				return true;
			}
		}

		let max_off = self.max_offset();
		let cur_off = self.anim.value();
		let raw_next = cur_off - remaining;
		let clamped = raw_next.clamp(0.0, max_off);
		self.snap_to(clamped);

		let excess = clamped - raw_next;
		if excess.abs() > 0.001 {
			let next_over = (self.overscroll.value() + excess).clamp(-400.0, 400.0);
			self.overscroll.snap_to(next_over);
		}
		true
	}

	/// Scrolling that goes on after the finger was lifted. What is left of its speed at the end stretches the content.
	pub fn apply_fling(&mut self, delta: f32, velocity: f32) -> bool {
		if !self.is_scrollable() {
			return false;
		}
		if self.stops.is_some() {
			if !std::mem::replace(&mut self.has_aimed, true) {
				self.settle(velocity);
			}
			return true;
		}
		let from = self.anim.value();
		let wanted = from - delta;
		self.snap_to(wanted);
		if (self.offset - from).abs() < 0.001 {
			return false;
		}
		if (self.offset - wanted).abs() > 0.001 {
			self.rebound = Some(Rebound { start: Instant::now(), speed: velocity });
		}
		true
	}

	pub fn end_touch_scroll(&mut self) -> bool {
		self.touch_scrolling = false;
		// A fling that comes right after aims again.
		self.has_aimed = false;
		let is_settling = self.settle(0.0);
		if self.overscroll.value().abs() > 0.01 {
			self.overscroll.set_target(0.0, Duration::from_millis(260), Easing::Decelerate);
			true
		} else {
			is_settling
		}
	}

	pub fn stretch_transform(&self, bounds: Rect<f32>, is_vertical: bool) -> Option<([f32; 2], [f32; 2])> {
		let rebound = self.rebound.map_or(0.0, |rebound| rebound.value_at(Instant::now()));
		let v = self.overscroll.value() + rebound;
		if v.abs() < 0.5 {
			return None;
		}
		let extent = self.viewport_size.max(200.0);
		let s = 1.0 + 0.14 * (1.0 - (-v.abs() / (extent * 0.65)).exp());
		if is_vertical {
			let origin_y = if v > 0.0 { bounds.y() } else { bounds.y() + bounds.height() };
			Some(([bounds.x(), origin_y], [1.0, s]))
		} else {
			let origin_x = if v > 0.0 { bounds.x() } else { bounds.x() + bounds.width() };
			Some(([origin_x, bounds.y()], [s, 1.0]))
		}
	}

	pub fn thumb_rect(&self, bounds: Rect<f32>, is_vertical: bool) -> Option<Rect<f32>> {
		if !self.is_scrollable() {
			return None;
		}

		let thickness = if self.is_dragging || self.hovered { 6.0 } else { 4.0 };
		let margin = 2.0;

		let cur_offset = self.anim.value().clamp(0.0, self.max_offset());

		if is_vertical {
			let track_len = (bounds.height() - margin * 2.0).max(1.0);
			let ratio = (self.viewport_size / self.content_size).clamp(0.05, 1.0);
			let thumb_len = (track_len * ratio).clamp(20.0_f32.min(track_len), track_len);
			let scrollable_track = track_len - thumb_len;

			let scroll_ratio = if self.max_offset() > 0.0 {
				cur_offset / self.max_offset()
			} else {
				0.0
			};

			let thumb_y = bounds.y() + margin + scroll_ratio * scrollable_track;
			let thumb_x = bounds.x() + bounds.width() - thickness - margin;

			Some(Rect::new(thumb_x, thumb_y, thickness, thumb_len))
		} else {
			let track_len = (bounds.width() - margin * 2.0).max(1.0);
			let ratio = (self.viewport_size / self.content_size).clamp(0.05, 1.0);
			let thumb_len = (track_len * ratio).clamp(20.0_f32.min(track_len), track_len);
			let scrollable_track = track_len - thumb_len;

			let scroll_ratio = if self.max_offset() > 0.0 {
				cur_offset / self.max_offset()
			} else {
				0.0
			};

			let thumb_x = bounds.x() + margin + scroll_ratio * scrollable_track;
			let thumb_y = bounds.y() + bounds.height() - thickness - margin;

			Some(Rect::new(thumb_x, thumb_y, thumb_len, thickness))
		}
	}

	pub fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent, bounds: Rect<f32>, is_vertical: bool) -> EventResponse {
		if !self.is_scrollable() {
			return EventResponse::Ignored;
		}

		match event {
			InputEvent::PointerScroll { delta } => {
				let along = |way: Vec2<f32>| if is_vertical || delta.x.abs() <= 0.001 { way.y } else { way.x };
				let scrolled = match ctx.fling_velocity() {
					Some(velocity) => self.apply_fling(along(*delta), along(velocity)),
					None => self.apply_scroll(along(*delta)),
				};
				if scrolled {
					ctx.request_redraw();
					ctx.request_layout();
					return EventResponse::Handled;
				}
			}

			InputEvent::TouchScroll { delta } => {
				if !self.touch_scrolling {
					let primary = if is_vertical { delta.y.abs() } else { delta.x.abs() };
					let cross = if is_vertical { delta.x.abs() } else { delta.y.abs() };
					if primary <= cross || primary < 0.001 {
						return EventResponse::Ignored;
					}
					self.touch_scrolling = true;
				}
				let scroll_amount = if is_vertical { delta.y } else { delta.x };
				if self.apply_touch_scroll(scroll_amount) {
					ctx.request_redraw();
					ctx.request_layout();
					return EventResponse::Handled;
				}
			}

			InputEvent::TouchScrollEnd => {
				if self.end_touch_scroll() {
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position,
			} => match state {
				ButtonState::Pressed => {
					if let Some(thumb) = self.thumb_rect(bounds, is_vertical)
						&& thumb.contains_point(*position)
					{
						self.is_dragging = true;
						self.drag_start_pos = if is_vertical { position.y } else { position.x };
						self.drag_start_offset = self.anim.value();
						ctx.request_redraw();
						return EventResponse::Handled;
					}
				}
				ButtonState::Released => {
					if self.is_dragging {
						self.is_dragging = false;
						ctx.request_redraw();
						return EventResponse::Handled;
					}
				}
			},

			InputEvent::PointerMoved { position } => {
				if self.is_dragging {
					let margin = 2.0;
					let track_len = if is_vertical {
						(bounds.height() - margin * 2.0).max(1.0)
					} else {
						(bounds.width() - margin * 2.0).max(1.0)
					};
					let ratio = (self.viewport_size / self.content_size).clamp(0.05, 1.0);
					let thumb_len = (track_len * ratio).clamp(20.0_f32.min(track_len), track_len);
					let scrollable_track = (track_len - thumb_len).max(1.0);

					let current_pos = if is_vertical { position.y } else { position.x };
					let delta_px = current_pos - self.drag_start_pos;
					let offset_delta = (delta_px / scrollable_track) * self.max_offset();

					let new_offset = (self.drag_start_offset + offset_delta).clamp(0.0, self.max_offset());
					let old_offset = self.offset;
					self.snap_to(new_offset);
					if (self.offset - old_offset).abs() > 0.001 {
						ctx.request_redraw();
						ctx.request_layout();
					}
					return EventResponse::Handled;
				} else if let Some(thumb) = self.thumb_rect(bounds, is_vertical) {
					let is_hovered = thumb.contains_point(*position);
					if is_hovered != self.hovered {
						self.hovered = is_hovered;
						ctx.request_redraw();
					}
				}
			}

			_ => {}
		}

		EventResponse::Ignored
	}

	pub fn draw(&self, canvas: &mut Canvas2D, bounds: Rect<f32>, is_vertical: bool, theme: &Theme) {
		if let Some(thumb) = self.thumb_rect(bounds, is_vertical) {
			let color = if self.is_dragging {
				theme.monet[MonetRole::Primary]
			} else if self.hovered {
				theme.monet[MonetRole::SurfaceOutline]
			} else {
				theme.monet[MonetRole::SurfaceOutlineVariant]
			};

			let radius = if is_vertical { thumb.width() * 0.5 } else { thumb.height() * 0.5 };

			canvas.draw(RectShape::new(thumb, color).radius(radius));
		}
	}
}


pub struct ScrollView {
	pub scrollable_x: bool,
	pub scrollable_y: bool,
	/// Whether the thumb is drawn and can be dragged. Without it the content scrolls all the same.
	pub scrollbar: bool,
	pub scroll_x: ScrollState,
	pub scroll_y: ScrollState,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for ScrollView {
	fn default() -> Self {
		Self {
			scrollable_x: false,
			scrollable_y: true,
			scrollbar: true,
			scroll_x: ScrollState::new(),
			scroll_y: ScrollState::new(),
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl Widget for ScrollView {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let children = ctx.children();
		if children.is_empty() {
			return constraints.constrain(Vec2::ZERO);
		}

		let child_constraints = BoxConstraints::new(
			0.0,
			if self.scrollable_x { f32::INFINITY } else { constraints.max_width },
			0.0,
			if self.scrollable_y { f32::INFINITY } else { constraints.max_height },
		);

		let mut content_w = 0.0f32;
		let mut content_h = 0.0f32;

		for child in &children {
			let sz = ctx.layout_child(*child, child_constraints);
			content_w = content_w.max(sz.x);
			content_h = content_h.max(sz.y);
		}

		let final_size = constraints.constrain(Vec2::new(content_w, content_h));

		if self.scrollable_x || self.scrollable_y {
			ctx.set_clip_children(true);
		}

		if self.scrollable_x {
			self.scroll_x.update(content_w, final_size.x);
		}
		if self.scrollable_y {
			self.scroll_y.update(content_h, final_size.y);
		}

		let offset_x = if self.scrollable_x {
			self.scroll_x.sync();
			self.scroll_x.offset
		} else {
			0.0
		};
		let offset_y = if self.scrollable_y {
			self.scroll_y.sync();
			self.scroll_y.offset
		} else {
			0.0
		};

		for child in &children {
			ctx.set_child_position(*child, Vec2::new(-offset_x, -offset_y));
		}

		final_size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		if self.scrollbar && self.scrollable_y {
			self.scroll_y.draw(canvas, ctx.bounds, true, ctx.theme);
		}
		if self.scrollbar && self.scrollable_x {
			self.scroll_x.draw(canvas, ctx.bounds, false, ctx.theme);
		}

		if (self.scrollable_x && self.scroll_x.is_animating()) || (self.scrollable_y && self.scroll_y.is_animating()) {
			ctx.request_layout();
			ctx.request_redraw();
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		if !self.scrollbar && matches!(event, InputEvent::PointerButton { .. } | InputEvent::PointerMoved { .. }) {
			return EventResponse::Ignored;
		}
		if matches!(event, InputEvent::TouchScrollEnd) {
			let mut handled = false;
			if self.scrollable_y && self.scroll_y.handle_event(ctx, event, bounds, true) == EventResponse::Handled {
				handled = true;
			}
			if self.scrollable_x && self.scroll_x.handle_event(ctx, event, bounds, false) == EventResponse::Handled {
				handled = true;
			}
			return if handled { EventResponse::Handled } else { EventResponse::Ignored };
		}

		let mut resp = EventResponse::Ignored;

		if self.scrollable_y {
			resp = self.scroll_y.handle_event(ctx, event, bounds, true);
		}
		if resp == EventResponse::Ignored && self.scrollable_x {
			resp = self.scroll_x.handle_event(ctx, event, bounds, false);
		}

		resp
	}

	fn reveal(&mut self, ctx: &mut EventCtx, bounds: Rect<f32>, target: Rect<f32>) {
		let y = target.y() - bounds.y() + self.scroll_y.offset;
		let x = target.x() - bounds.x() + self.scroll_x.offset;
		let shown_y = self.scrollable_y && self.scroll_y.show(y - REVEAL_MARGIN, y + target.height() + REVEAL_MARGIN);
		let shown_x = self.scrollable_x && self.scroll_x.show(x - REVEAL_MARGIN, x + target.width() + REVEAL_MARGIN);
		if shown_x || shown_y {
			ctx.request_layout();
		}
	}

	fn children_stretch(&self) -> Option<([f32; 2], [f32; 2])> {
		let bounds = self.last_bounds.get();
		let sy = if self.scrollable_y {
			self.scroll_y.stretch_transform(bounds, true)
		} else {
			None
		};
		let sx = if self.scrollable_x {
			self.scroll_x.stretch_transform(bounds, false)
		} else {
			None
		};
		match (sx, sy) {
			(Some((ox, sx_v)), Some((oy, sy_v))) => Some(([ox[0], oy[1]], [sx_v[0], sy_v[1]])),
			(Some(x), None) => Some(x),
			(None, Some(y)) => Some(y),
			(None, None) => None,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"scrollable_x" => self.scrollable_x = value.expect_bool()?,
			"scrollable_y" => self.scrollable_y = value.expect_bool()?,
			"scrollbar" => self.scrollbar = value.expect_bool()?,
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}
}

impl ScrollView {
	pub fn builder() -> ScrollViewBuilder {
		ScrollViewBuilder::new()
	}
}


#[derive(Default)]
pub struct ScrollViewBuilder {
	inner: ScrollView,
}

impl ScrollViewBuilder {
	pub fn new() -> Self {
		Self {
			inner: ScrollView::default(),
		}
	}

	pub fn scrollable_x(mut self, scrollable: bool) -> Self {
		self.inner.scrollable_x = scrollable;
		self
	}

	pub fn scrollable_y(mut self, scrollable: bool) -> Self {
		self.inner.scrollable_y = scrollable;
		self
	}

	pub fn scrollbar(mut self, shown: bool) -> Self {
		self.inner.scrollbar = shown;
		self
	}

	pub fn build(self) -> ScrollView {
		self.inner
	}
}

impl From<ScrollViewBuilder> for ScrollView {
	fn from(builder: ScrollViewBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	fn state() -> ScrollState {
		let mut state = ScrollState::new();
		state.update(2000.0, 500.0);
		state
	}

	#[test]
	fn a_fling_moves_at_once_and_a_wheel_smoothly() {
		let mut state = state();
		assert!(state.apply_fling(-50.0, -3000.0));
		assert_eq!((state.offset, state.is_animating()), (50.0, false));
		assert!(state.apply_scroll(-50.0));
		assert!(state.offset < 60.0 && state.is_animating());
	}

	#[test]
	fn with_stops_the_content_never_rests_in_between() {
		let mut state = state();
		state.set_stops(Some(400.0));
		let mut rests_at = |from: f32, velocity: f32| {
			state.snap_to(from);
			state.touch_scrolling = true;
			state.end_touch_scroll();
			if velocity != 0.0 {
				assert!(state.apply_fling(-1.0, velocity));
				let target = state.target_offset();
				assert!(state.apply_fling(-30.0, velocity * 0.5));
				assert_eq!(state.target_offset(), target, "the rest of a fling changes nothing");
			}
			state.target_offset()
		};
		assert_eq!((rests_at(590.0, 0.0), rests_at(610.0, 0.0)), (400.0, 800.0));
		// Slow ones get to the next stop, fast ones further.
		assert_eq!((rests_at(430.0, -500.0), rests_at(430.0, -3000.0)), (800.0, 1500.0));
		assert_eq!((rests_at(770.0, 500.0), rests_at(1500.0, 500.0)), (400.0, 1200.0));
		// The end is a stop too, and nothing lies beyond.
		assert_eq!((rests_at(1370.0, 0.0), rests_at(1500.0, -900.0), rests_at(0.0, 900.0)), (1500.0, 1500.0, 0.0));
	}

	#[test]
	fn a_wheel_goes_from_stop_to_stop() {
		let mut state = state();
		state.set_stops(Some(400.0));
		for stop in [400.0, 800.0, 1200.0, 1500.0] {
			assert!(state.apply_scroll(-50.0));
			assert_eq!(state.target_offset(), stop);
		}
		assert!(!state.apply_scroll(-50.0) && !state.apply_scroll(0.0));
		assert!(state.apply_scroll(50.0));
		assert_eq!(state.target_offset(), 1200.0);
	}

	#[test]
	fn a_fling_stretches_the_end_and_stops() {
		let mut state = state();
		state.snap_to(1480.0);
		assert!(state.apply_fling(-50.0, -3000.0));
		assert_eq!(state.offset, 1500.0);
		assert!(state.is_animating());
		assert!(!state.apply_fling(-50.0, -3000.0));

		let rebound = state.rebound.unwrap();
		let at = |millis: u64| rebound.value_at(rebound.start + Duration::from_millis(millis));
		assert!(at(80) < -80.0 && at(300) > at(80));
		assert!(rebound.is_over(rebound.start + Duration::from_secs(1)) && !rebound.is_over(rebound.start));
	}
}
