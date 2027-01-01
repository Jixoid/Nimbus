// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::f32::consts::{FRAC_PI_2, TAU};

use nimbus_core::{
	BoxConstraints, ButtonState, Direction, DrawCtx, EventCtx, EventResponse, Haptic, InputEvent, IntoMethod, LayoutCtx, MethodCallback,
	MouseButton, PropertyCtx, PropertyError, PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::icon_button::IconDrawer;
use crate::progress_ring::layout_in_circle;


const DAY: u32 = 24 * 60;
/// How near a finger has to be to a handle.
const REACH: f32 = 26.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Grab {
	Start,
	End,
	/// All of it, with how many minutes the finger is after the start.
	Both(u32),
}

/// A part of the day on a dial of 24 hours with midnight at the top, such as when someone sleeps. Each end can be dragged, and
/// what is between them. Its children are in the middle of it.
pub struct RangeDial {
	/// Minutes since midnight. The range goes over midnight when it ends before it starts.
	start: u32,
	end: u32,
	/// In minutes.
	pub step: u32,
	pub diameter: f32,
	pub thickness: f32,
	pub color: Option<DColor>,
	pub font: Option<FontId>,
	pub start_icon: Option<IconDrawer>,
	pub end_icon: Option<IconDrawer>,
	pub on_changed: Option<MethodCallback>,
	/// When it is let go of, or a key moved it.
	pub on_finished: Option<MethodCallback>,
	grab: Option<Grab>,
	before: (u32, u32),
	/// Whether keys move the end.
	moves_end: bool,
}

impl Default for RangeDial {
	fn default() -> Self {
		Self {
			start: 22 * 60,
			end: 6 * 60,
			step: 5,
			diameter: 260.0,
			thickness: 36.0,
			color: None,
			font: None,
			start_icon: None,
			end_icon: None,
			on_changed: None,
			on_finished: None,
			grab: None,
			before: (0, 0),
			moves_end: false,
		}
	}
}

fn angle_of(minutes: u32) -> f32 {
	minutes as f32 / DAY as f32 * TAU - FRAC_PI_2
}

impl RangeDial {
	pub fn builder() -> RangeDialBuilder {
		RangeDialBuilder::default()
	}

	/// Both in minutes since midnight.
	pub fn range(&self) -> (u32, u32) {
		(self.start, self.end)
	}

	pub fn set_range(&mut self, start: u32, end: u32) {
		(self.start, self.end) = (start % DAY, end % DAY);
	}

	/// In minutes. All of the day when it ends where it starts.
	pub fn length(&self) -> u32 {
		match (self.end + DAY - self.start) % DAY {
			0 => DAY,
			length => length,
		}
	}

	fn radius(&self, bounds: Rect<f32>) -> f32 {
		((bounds.width().min(bounds.height()) - self.thickness) * 0.5).max(0.0)
	}

	fn place_of(&self, bounds: Rect<f32>, minutes: u32) -> Vec2<f32> {
		let (sin, cos) = angle_of(minutes).sin_cos();
		bounds.center() + Vec2::new(cos, sin) * self.radius(bounds)
	}

	fn minutes_at(&self, bounds: Rect<f32>, position: Vec2<f32>) -> u32 {
		let way = position - bounds.center();
		let part = ((way.y.atan2(way.x) + FRAC_PI_2) / TAU).rem_euclid(1.0);
		(part * DAY as f32).round() as u32 % DAY
	}

	fn grab_at(&self, bounds: Rect<f32>, position: Vec2<f32>) -> Option<Grab> {
		let distance = |minutes| (self.place_of(bounds, minutes) - position).length();
		let (start, end) = (distance(self.start), distance(self.end));
		let reach = REACH.max(self.thickness * 0.5);
		if start.min(end) <= reach {
			return Some(if start < end { Grab::Start } else { Grab::End });
		}
		let from_ring = ((position - bounds.center()).length() - self.radius(bounds)).abs();
		let after_start = (self.minutes_at(bounds, position) + DAY - self.start) % DAY;
		(from_ring <= reach && after_start < self.length()).then_some(Grab::Both(after_start))
	}

	fn drag(&mut self, grab: Grab, minutes: u32) {
		let snap = |minutes: u32| {
			let step = self.step.max(1);
			(minutes + step / 2) / step * step % DAY
		};
		let (mut start, mut end) = (self.start, self.end);
		match grab {
			Grab::Start => start = snap(minutes),
			Grab::End => end = snap(minutes),
			Grab::Both(after_start) => {
				let length = self.length();
				start = snap((minutes + DAY - after_start) % DAY);
				end = (start + length) % DAY;
			}
		}
		// A range without a length would look like a whole day.
		if start != end {
			(self.start, self.end) = (start, end);
		}
	}

	fn tell(&self, callback: &Option<MethodCallback>) {
		if let Some(callback) = callback {
			callback.call2(self.start, self.end);
		}
	}

	fn draw_handle(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, minutes: u32, icon: &Option<IconDrawer>, is_lit: bool, color: Color) {
		let (at, half) = (self.place_of(ctx.bounds, minutes), self.thickness * 0.5 - 4.0);
		let square = |half: f32| Rect::new(at.x - half, at.y - half, half * 2.0, half * 2.0);
		let monet = &ctx.theme.monet;
		canvas.draw(RectShape::new(square(half), monet[MonetRole::SurfaceContainerLowest]).radius(half));
		if is_lit {
			canvas.draw(RectShape::new(square(half), Color { a: 0.24, ..color }).radius(half));
		}
		if let Some(draw_icon) = icon {
			draw_icon(ctx, canvas, square(half * 0.64), color);
		}
	}
}

impl Widget for RangeDial {
	fn semantics(&self) -> Option<Semantics> {
		let time = |minutes: u32| format!("{:02}:{:02}", minutes / 60, minutes % 60);
		Some(Semantics::new(Role::Slider, "").value(format!("{} – {}", time(self.start), time(self.end))))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let thickness = self.thickness;
		// As wide as the square in the circle that the numbers leave.
		layout_in_circle(ctx, constraints, self.diameter, |diameter| (diameter - thickness * 2.0 - 52.0) * 0.8)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds, center) = (&ctx.theme.monet, ctx.bounds, ctx.bounds.center());
		let radius = self.radius(bounds);
		canvas.draw(CurveShape::arc(center, radius, 0.0, TAU, self.thickness, monet[MonetRole::SurfaceContainerHighest]));

		let inside = radius - self.thickness * 0.5;
		let (faint, font) = (monet[MonetRole::OnSurfaceVariant], Font::of(self.font, 12.0));
		for hour in 0..24 {
			let (sin, cos) = angle_of(hour * 60).sin_cos();
			let way = Vec2::new(cos, sin);
			if hour % 6 == 0 {
				let text = hour.to_string();
				let (width, height) = font.measure_text(&text);
				let at = center + way * (inside - 16.0) - Vec2::new(width, height) * 0.5;
				canvas.draw(TextShape::new(&text, font, 12.0, at, faint));
			} else {
				let length = if hour % 2 == 0 { 5.0 } else { 2.0 };
				let color = Color { a: faint.a * 0.5, ..faint };
				canvas.draw(CurveShape::line(center + way * (inside - 12.0), center + way * (inside - 12.0 - length), 1.5, color));
			}
		}

		let color = self.color.map_or(monet[MonetRole::Primary], |color| color.get(monet));
		canvas.draw(CurveShape::arc(center, radius, angle_of(self.start), self.length() as f32 / DAY as f32 * TAU, self.thickness, color));
		let has_keys = ctx.focused && ctx.focus_visible;
		let is_lit = |grab: Grab, by_keys: bool| self.grab == Some(grab) || matches!(self.grab, Some(Grab::Both(_))) || has_keys && by_keys;
		self.draw_handle(ctx, canvas, self.start, &self.start_icon, is_lit(Grab::Start, !self.moves_end), color);
		self.draw_handle(ctx, canvas, self.end, &self.end_icon, is_lit(Grab::End, self.moves_end), color);
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, _direction: Direction) -> bool {
		true
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		self.grab.is_some()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				self.grab = self.grab_at(bounds, *position);
				self.before = self.range();
				match self.grab {
					Some(Grab::Start) => self.moves_end = false,
					Some(Grab::End) => self.moves_end = true,
					Some(Grab::Both(_)) => {}
					None => return EventResponse::Ignored,
				}
			}
			InputEvent::PointerMoved { position } => {
				let Some(grab) = self.grab else { return EventResponse::Ignored };
				let before = self.range();
				self.drag(grab, self.minutes_at(bounds, *position));
				if before != self.range() {
					if ctx.is_touch() {
						ctx.vibrate(Haptic::Tick);
					}
					self.tell(&self.on_changed);
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} => {
				if self.grab.take().is_none() {
					return EventResponse::Ignored;
				}
				if self.before != self.range() {
					self.tell(&self.on_finished);
				}
			}
			InputEvent::PointerCancel => {
				if self.grab.take().is_none() {
					return EventResponse::Ignored;
				}
				if self.before != self.range() {
					(self.start, self.end) = self.before;
					self.tell(&self.on_changed);
				}
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} => {
				let step = self.step.max(1);
				let by = match key_name.as_str() {
					"ArrowLeft" | "ArrowDown" => DAY - step,
					"ArrowRight" | "ArrowUp" => step,
					"PageDown" => DAY - 60,
					"PageUp" => 60,
					// To the other end.
					"Enter" | "Space" | " " => {
						self.moves_end = !self.moves_end;
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					_ => return EventResponse::Ignored,
				};
				let (grab, at) = if self.moves_end { (Grab::End, self.end) } else { (Grab::Start, self.start) };
				self.drag(grab, (at + by) % DAY);
				self.tell(&self.on_changed);
				self.tell(&self.on_finished);
			}
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"start" => self.start = value.expect_f32()?.max(0.0) as u32 % DAY,
			"end" => self.end = value.expect_f32()?.max(0.0) as u32 % DAY,
			"step" => self.step = value.expect_f32()?.max(1.0) as u32,
			"diameter" => self.diameter = value.expect_f32()?,
			"thickness" => self.thickness = value.expect_f32()?,
			"color" => self.color = Some(value.expect_dcolor()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_finished")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => self.on_changed = Some(callback),
			"on_finished" => self.on_finished = Some(callback),
			_ => return false,
		}
		true
	}
}


#[derive(Default)]
pub struct RangeDialBuilder {
	inner: RangeDial,
}

impl RangeDialBuilder {
	/// Both in minutes since midnight.
	pub fn range(mut self, start: u32, end: u32) -> Self {
		self.inner.set_range(start, end);
		self
	}

	pub fn step(mut self, minutes: u32) -> Self {
		self.inner.step = minutes.max(1);
		self
	}

	pub fn diameter(mut self, diameter: f32) -> Self {
		self.inner.diameter = diameter;
		self
	}

	pub fn thickness(mut self, thickness: f32) -> Self {
		self.inner.thickness = thickness;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	/// On the handle at the start.
	pub fn start_icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.start_icon = Some(Box::new(drawer));
		self
	}

	pub fn end_icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.inner.end_icon = Some(Box::new(drawer));
		self
	}

	/// Gets the start and the end, for every step while it is dragged.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	/// Gets the start and the end when it is let go of.
	pub fn on_finished<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_finished = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> RangeDial {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::UiTree;

	#[test]
	fn a_range_may_go_over_midnight() {
		assert_eq!(RangeDial::builder().range(23 * 60, 7 * 60).build().length(), 480);
		assert_eq!(RangeDial::builder().range(60, 90).build().length(), 30);
		assert_eq!(RangeDial::builder().range(60, 60 + DAY).build().length(), DAY);
	}

	#[test]
	fn a_finger_moves_an_end_or_all_of_it_but_not_what_is_beside() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let finished = log.clone();
		let mut tree = UiTree::new();
		let on_finished = move |start: i32, end: i32| finished.lock().unwrap().push((start, end));
		let id = tree.insert_root(RangeDial::builder().range(0, 6 * 60).step(30).on_finished(on_finished).build());
		tree.layout_all(Vec2::new(260.0, 260.0));
		let mut drag = |from: u32, to: u32| {
			let place = |tree: &UiTree, minutes| tree.get_widget::<RangeDial>(id).unwrap().place_of(tree.bounds(id), minutes);
			let (from, to) = (place(&tree, from), place(&tree, to));
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, from);
			let blocks = tree.get_widget::<RangeDial>(id).unwrap().blocks_touch_scroll(Vec2::ZERO);
			tree.dispatch_pointer_move(to);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, to);
			(blocks, log.lock().unwrap().pop())
		};
		assert_eq!(drag(0, 22 * 60 + 10), (true, Some((22 * 60, 6 * 60))));
		assert_eq!(drag(6 * 60, 8 * 60), (true, Some((22 * 60, 8 * 60))));
		assert_eq!(drag(3 * 60, 5 * 60), (true, Some((0, 10 * 60))));
		assert_eq!(drag(15 * 60, 18 * 60), (false, None), "a page can be scrolled there");
		assert_eq!(drag(10 * 60, 0), (true, None), "both ends cannot be at the same time");
	}
}
