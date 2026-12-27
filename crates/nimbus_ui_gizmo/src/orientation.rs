// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use nimbus_core::{
	Animated, BoxConstraints, ButtonState, Cursor, DrawCtx, Easing, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2, Vec3};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::camera::GizmoCamera;


const COLOR_X: Color = Color::new(0.95, 0.28, 0.32, 1.0);
const COLOR_Y: Color = Color::new(0.28, 0.84, 0.44, 1.0);
const COLOR_Z: Color = Color::new(0.26, 0.56, 0.98, 1.0);

const RING_WIDTH: f32 = 18.0;
const LETTER_SIZE: f32 = 10.5;
/// A finger does not hit the small N exactly.
const NORTH_REACH: f32 = 16.0;
/// The pointer turns the ring once it moved this far. Before that it may still be a tap.
const RING_SLOP: f32 = 3.0;


#[derive(Copy, Clone, Debug)]
struct RingDrag {
	start: Vec2<f32>,
	last: Vec2<f32>,
	is_turning: bool,
}


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CameraViewPreset {
	Right,  // +X
	Left,   // -X
	Top,    // +Y
	Bottom, // -Y
	Front,  // +Z
	Back,   // -Z
}

impl CameraViewPreset {
	pub fn name(self) -> &'static str {
		match self {
			Self::Right => "Right",
			Self::Left => "Left",
			Self::Top => "Top",
			Self::Bottom => "Bottom",
			Self::Front => "Front",
			Self::Back => "Back",
		}
	}

	pub fn orbit_angles(self) -> (f32, f32) {
		match self {
			Self::Front => (0.0, 0.0),
			Self::Back => (PI, 0.0),
			Self::Right => (FRAC_PI_2, 0.0),
			Self::Left => (-FRAC_PI_2, 0.0),
			Self::Top => (0.0, 1.54),
			Self::Bottom => (0.0, -1.54),
		}
	}
}


#[derive(Copy, Clone, Debug)]
struct AxisEndpoint {
	preset: CameraViewPreset,
	label: &'static str,
	dir: Vec3<f32>,
	color: Color,
	positive: bool,
}

const ENDPOINTS: [AxisEndpoint; 6] = [
	AxisEndpoint {
		preset: CameraViewPreset::Right,
		label: "X",
		dir: Vec3::new(1.0, 0.0, 0.0),
		color: COLOR_X,
		positive: true,
	},
	AxisEndpoint {
		preset: CameraViewPreset::Left,
		label: "-X",
		dir: Vec3::new(-1.0, 0.0, 0.0),
		color: COLOR_X,
		positive: false,
	},
	AxisEndpoint {
		preset: CameraViewPreset::Top,
		label: "Y",
		dir: Vec3::new(0.0, 1.0, 0.0),
		color: COLOR_Y,
		positive: true,
	},
	AxisEndpoint {
		preset: CameraViewPreset::Bottom,
		label: "-Y",
		dir: Vec3::new(0.0, -1.0, 0.0),
		color: COLOR_Y,
		positive: false,
	},
	AxisEndpoint {
		preset: CameraViewPreset::Front,
		label: "Z",
		dir: Vec3::new(0.0, 0.0, 1.0),
		color: COLOR_Z,
		positive: true,
	},
	AxisEndpoint {
		preset: CameraViewPreset::Back,
		label: "-Z",
		dir: Vec3::new(0.0, 0.0, -1.0),
		color: COLOR_Z,
		positive: false,
	},
];


pub struct OrientationGizmo {
	pub size: f32,
	pub margin: f32,
	camera_anim: Animated<GizmoCamera>,
	pub font: Option<FontId>,
	pub on_snap: Option<MethodCallback>,
	pub on_orbit: Option<MethodCallback>,
	/// Puts a compass ring around the axes, which turns the view and shows where north is.
	pub compass: bool,
	/// How far north is turned from the top, clockwise in radians.
	pub heading: f32,
	/// The ring was turned by this many radians, clockwise.
	pub on_rotate: Option<MethodCallback>,
	/// The N was tapped.
	pub on_north: Option<MethodCallback>,

	ring_drag: Option<RingDrag>,
	hovered_ring: bool,
	hovered_preset: Option<CameraViewPreset>,
	hovered_bg: bool,
	orbit_drag: Option<Vec2<f32>>,
	did_orbit_drag: bool,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for OrientationGizmo {
	fn default() -> Self {
		Self {
			size: 96.0,
			margin: 12.0,
			camera_anim: Animated::new(GizmoCamera::default()),
			font: None,
			on_snap: None,
			on_orbit: None,
			compass: false,
			heading: 0.0,
			on_rotate: None,
			on_north: None,
			ring_drag: None,
			hovered_ring: false,
			hovered_preset: None,
			hovered_bg: false,
			orbit_drag: None,
			did_orbit_drag: false,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl OrientationGizmo {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> OrientationGizmoBuilder {
		OrientationGizmoBuilder::new()
	}

	pub fn camera(&self) -> GizmoCamera {
		self.camera_anim.value()
	}

	pub fn set_camera(&mut self, camera: GizmoCamera) {
		self.camera_anim.snap_to(camera);
	}

	pub fn animate_camera(&mut self, camera: GizmoCamera) {
		self
			.camera_anim
			.set_target(camera, Duration::from_millis(280), Easing::EmphasizedDecelerate);
	}

	pub fn animate_camera_with(&mut self, camera: GizmoCamera, duration: Duration, easing: Easing) {
		self.camera_anim.set_target(camera, duration, easing);
	}

	fn sphere_center_and_radius(&self, bounds: Rect<f32>) -> (Vec2<f32>, f32) {
		let around = self.margin + self.ring_width();
		let inner = (bounds.width().min(bounds.height()) - around * 2.0).max(24.0);
		(bounds.center(), inner * 0.5)
	}

	fn ring_width(&self) -> f32 {
		if self.compass { RING_WIDTH } else { 0.0 }
	}

	fn is_on_ring(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> bool {
		let (center, sphere_r) = self.sphere_center_and_radius(bounds);
		let distance = pos.dist(&center);
		self.compass && distance > sphere_r && distance <= sphere_r + RING_WIDTH + self.margin
	}

	/// A point of the ring, `angle` radians clockwise from north.
	fn ring_point(&self, bounds: Rect<f32>, angle: f32, radius: f32) -> Vec2<f32> {
		let (sin, cos) = (self.heading + angle).sin_cos();
		bounds.center() + Vec2::new(sin, -cos) * radius
	}

	fn north_position(&self, bounds: Rect<f32>) -> Vec2<f32> {
		let (_, sphere_r) = self.sphere_center_and_radius(bounds);
		self.ring_point(bounds, 0.0, sphere_r + RING_WIDTH * 0.5)
	}

	fn turn_ring(&mut self, center: Vec2<f32>, position: Vec2<f32>) {
		let Some(drag) = &mut self.ring_drag else { return };
		if !drag.is_turning {
			if position.dist(&drag.start) < RING_SLOP {
				return;
			}
			drag.is_turning = true;
		}
		let (from, to) = (drag.last - center, position - center);
		// Across the middle, the angle means nothing.
		if to.x.hypot(to.y) < 8.0 {
			return;
		}
		drag.last = position;
		let turned = (from.x * to.y - from.y * to.x).atan2(from.x * to.x + from.y * to.y);
		self.heading += turned;
		if let Some(cb) = &self.on_rotate {
			cb.call1(turned);
		}
	}

	fn draw_ring(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		let bounds = ctx.bounds;
		let (center, sphere_r) = self.sphere_center_and_radius(bounds);
		let outer_r = sphere_r + RING_WIDTH;
		let with_alpha = |color: Color, alpha: f32| Color::new(color.r, color.g, color.b, alpha);

		let is_active = self.hovered_ring || self.ring_drag.is_some();
		let disc = Rect::new(center.x - outer_r, center.y - outer_r, outer_r * 2.0, outer_r * 2.0);
		canvas.draw(
			RectShape::new(disc, with_alpha(monet[MonetRole::SurfaceContainerHigh], if is_active { 0.80 } else { 0.62 }))
				.radius(outer_r)
				.border(with_alpha(monet[MonetRole::OnSurface], if is_active { 0.28 } else { 0.12 }), 1.0),
		);

		// Fine marks along the edge every 15 degrees, a little longer between two letters
		for i in (0..24).filter(|i| i % 6 != 0) {
			let angle = i as f32 * PI / 12.0;
			let (length, alpha) = if i % 3 == 0 { (5.0, 0.60) } else { (3.0, 0.32) };
			let from = self.ring_point(bounds, angle, outer_r - 3.0);
			let to = self.ring_point(bounds, angle, outer_r - 3.0 - length);
			canvas.draw(CurveShape::line(from, to, 1.0, with_alpha(monet[MonetRole::OnSurface], alpha)));
		}

		let font = Font::of(self.font, LETTER_SIZE);
		for (i, letter) in ["N", "E", "S", "W"].into_iter().enumerate() {
			let position = self.ring_point(bounds, i as f32 * FRAC_PI_2, sphere_r + RING_WIDTH * 0.5);
			let color = if i == 0 { monet[MonetRole::Primary] } else { with_alpha(monet[MonetRole::OnSurface], 0.80) };
			let (tw, th) = font.measure_text(letter);
			canvas.draw(TextShape::new(letter, font, LETTER_SIZE, Vec2::new(position.x - tw * 0.5, position.y - th * 0.5), color));
		}
	}

	fn projected_endpoints(&self, cam: &GizmoCamera, bounds: Rect<f32>) -> Vec<(f32, AxisEndpoint, Vec2<f32>)> {
		let (center, sphere_r) = self.sphere_center_and_radius(bounds);
		let arm_len = sphere_r * 0.68;

		let mut list = Vec::with_capacity(6);
		for ep in ENDPOINTS {
			let vx = ep.dir.dot(&cam.right);
			let vy = ep.dir.dot(&cam.up);
			let vz = -ep.dir.dot(&cam.forward);
			let pos = Vec2::new(center.x + vx * arm_len, center.y - vy * arm_len);
			list.push((vz, ep, pos));
		}

		list.sort_by(|a, b| a.0.total_cmp(&b.0));
		list
	}

	fn hit_endpoint(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> Option<CameraViewPreset> {
		let cam = self.camera_anim.value();
		let list = self.projected_endpoints(&cam, bounds);
		for (_, ep, p2d) in list.into_iter().rev() {
			let r = if ep.positive { 11.5 } else { 9.5 };
			let d = pos - p2d;
			if (d.x * d.x + d.y * d.y).sqrt() <= r {
				return Some(ep.preset);
			}
		}
		None
	}
}

impl Widget for OrientationGizmo {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let s = self.size.max(48.0) + (self.margin + self.ring_width()) * 2.0;
		constraints.constrain(Vec2::new(s, s))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let bounds = ctx.bounds;
		let (center, sphere_r) = self.sphere_center_and_radius(bounds);

		if self.compass {
			self.draw_ring(ctx, canvas);
		}

		let bg_alpha = if self.hovered_bg || self.orbit_drag.is_some() { 0.38 } else { 0.18 };
		let sphere_rect = Rect::new(center.x - sphere_r, center.y - sphere_r, sphere_r * 2.0, sphere_r * 2.0);
		canvas.draw(
			RectShape::new(sphere_rect, Color::new(0.10, 0.11, 0.14, if self.compass { bg_alpha * 0.5 } else { bg_alpha }))
				.radius(sphere_r)
				.border(Color::new(1.0, 1.0, 1.0, bg_alpha * 0.45), 1.0),
		);

		let font_size = 11.0;
		let font = Font::of(self.font, font_size);

		let cam = self.camera_anim.value();
		if self.camera_anim.is_animating() {
			ctx.request_redraw();
		}

		let list = self.projected_endpoints(&cam, bounds);

		for (depth, ep, pos) in list {
			let is_hovered = self.hovered_preset == Some(ep.preset);
			let depth_fade = (0.55 + 0.45 * ((depth + 1.0) * 0.5)).clamp(0.45, 1.0);

			if ep.positive {
				let mut arm_col = ep.color;
				arm_col.a *= depth_fade;
				canvas.draw(CurveShape::line(center, pos, 2.2, arm_col));

				let r = if is_hovered { 10.5 } else { 9.0 };
				let col = if is_hovered {
					Color::new(
						(ep.color.r + 0.18).min(1.0),
						(ep.color.g + 0.18).min(1.0),
						(ep.color.b + 0.18).min(1.0),
						1.0,
					)
				} else {
					arm_col
				};
				canvas.draw(RectShape::new(Rect::new(pos.x - r, pos.y - r, r * 2.0, r * 2.0), col).radius(r));

				let (tw, th) = Font::of(self.font, font_size).measure_text(ep.label);
				canvas.draw(TextShape::new(
					ep.label,
					font,
					font_size,
					Vec2::new(pos.x - tw * 0.5, pos.y - th * 0.5),
					Color::new(0.06, 0.06, 0.08, 1.0),
				));
			} else {
				let r = if is_hovered { 9.0 } else { 7.0 };
				let fill = if is_hovered {
					ep.color
				} else {
					Color::new(ep.color.r, ep.color.g, ep.color.b, 0.25 * depth_fade)
				};
				let border = Color::new(ep.color.r, ep.color.g, ep.color.b, 0.75 * depth_fade);
				canvas.draw(
					RectShape::new(Rect::new(pos.x - r, pos.y - r, r * 2.0, r * 2.0), fill)
						.radius(r)
						.border(border, 1.5),
				);

				if is_hovered {
					let (tw, th) = Font::of(self.font, 9.5).measure_text(ep.label);
					let small_font = Font::of(self.font, 9.5);
					canvas.draw(TextShape::new(
						ep.label,
						small_font,
						9.5,
						Vec2::new(pos.x - tw * 0.5, pos.y - th * 0.5),
						Color::new(0.06, 0.06, 0.08, 1.0),
					));
				}
			}
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		let (center, sphere_r) = self.sphere_center_and_radius(bounds);

		match event {
			InputEvent::PointerMoved { position } => {
				if self.ring_drag.is_some() {
					self.turn_ring(center, *position);
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if let Some(last) = self.orbit_drag {
					let delta = *position - last;
					if delta.x.abs() > 0.5 || delta.y.abs() > 0.5 {
						self.did_orbit_drag = true;
						self.orbit_drag = Some(*position);
						if let Some(cb) = &self.on_orbit {
							cb.call2(-delta.x * 0.012, delta.y * 0.012);
						}
						ctx.request_redraw();
					}
					return EventResponse::Handled;
				}

				let d = *position - center;
				let in_sphere = (d.x * d.x + d.y * d.y).sqrt() <= sphere_r;
				let hit = self.hit_endpoint(bounds, *position);
				let on_ring = hit.is_none() && self.is_on_ring(bounds, *position);
				if in_sphere != self.hovered_bg || hit != self.hovered_preset || on_ring != self.hovered_ring {
					self.hovered_bg = in_sphere;
					self.hovered_preset = hit;
					self.hovered_ring = on_ring;
					ctx.request_redraw();
				}
				if in_sphere || on_ring || hit.is_some() {
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}

			InputEvent::PointerLeft => {
				if self.hovered_bg || self.hovered_ring || self.hovered_preset.is_some() {
					self.hovered_bg = false;
					self.hovered_ring = false;
					self.hovered_preset = None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerCancel => {
				self.orbit_drag = None;
				self.did_orbit_drag = false;
				self.ring_drag = None;
				self.hovered_bg = false;
				self.hovered_ring = false;
				self.hovered_preset = None;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let d = *position - center;
				let in_sphere = (d.x * d.x + d.y * d.y).sqrt() <= sphere_r;
				if in_sphere || self.hit_endpoint(bounds, *position).is_some() {
					self.orbit_drag = Some(*position);
					self.did_orbit_drag = false;
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if self.is_on_ring(bounds, *position) {
					self.ring_drag = Some(RingDrag {
						start: *position,
						last: *position,
						is_turning: false,
					});
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				if let Some(drag) = self.ring_drag.take() {
					if !drag.is_turning
						&& position.dist(&self.north_position(bounds)) <= NORTH_REACH
						&& let Some(cb) = &self.on_north
					{
						cb.call0();
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if self.orbit_drag.take().is_some() {
					if !self.did_orbit_drag
						&& let Some(preset) = self.hit_endpoint(bounds, *position)
						&& let Some(cb) = &self.on_snap
					{
						cb.call1(preset.name());
					}
					self.did_orbit_drag = false;
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			_ => EventResponse::Ignored,
		}
	}

	fn is_hit(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> bool {
		// The corners around the ring belong to what is behind.
		bounds.contains_point(pos) && (!self.compass || pos.dist(&bounds.center()) <= bounds.width().min(bounds.height()) * 0.5)
	}

	fn cursor(&self) -> Cursor {
		if self.did_orbit_drag || self.ring_drag.is_some_and(|drag| drag.is_turning) { Cursor::Grabbing } else { Cursor::Default }
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"size" => self.size = value.expect_f32()?.max(48.0),
			"margin" => self.margin = value.expect_f32()?.max(0.0),
			"compass" => self.compass = value.expect_bool()?,
			"heading" => self.heading = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_snap" | "on_orbit" | "on_rotate" | "on_north")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_snap" => {
				self.on_snap = Some(callback);
				true
			}
			"on_orbit" => {
				self.on_orbit = Some(callback);
				true
			}
			"on_rotate" => {
				self.on_rotate = Some(callback);
				true
			}
			"on_north" => {
				self.on_north = Some(callback);
				true
			}
			_ => false,
		}
	}
}


#[derive(Default)]
pub struct OrientationGizmoBuilder {
	inner: OrientationGizmo,
}

impl OrientationGizmoBuilder {
	pub fn new() -> Self {
		Self {
			inner: OrientationGizmo::default(),
		}
	}

	pub fn size(mut self, size: f32) -> Self {
		self.inner.size = size.max(48.0);
		self
	}

	pub fn margin(mut self, margin: f32) -> Self {
		self.inner.margin = margin.max(0.0);
		self
	}

	pub fn camera(mut self, camera: GizmoCamera) -> Self {
		self.inner.set_camera(camera);
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn on_snap<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_snap = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_orbit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_orbit = Some(MethodCallback::new(callback));
		self
	}

	pub fn compass(mut self, compass: bool) -> Self {
		self.inner.compass = compass;
		self
	}

	pub fn on_rotate<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_rotate = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_north<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_north = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> OrientationGizmo {
		self.inner
	}
}

impl From<OrientationGizmoBuilder> for OrientationGizmo {
	fn from(builder: OrientationGizmoBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	use nimbus_core::ObjectID;

	#[test]
	fn the_ring_turns_and_a_tap_on_the_n_goes_north() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let (turns, orbits, norths) = (log.clone(), log.clone(), log.clone());
		let mut gizmo = OrientationGizmo::builder()
			.size(64.0)
			.margin(2.0)
			.compass(true)
			.on_rotate(move |turned: f32| turns.lock().expect("lock").push(("turn", turned)))
			.on_orbit(move |yaw: f32, _: f32| orbits.lock().expect("lock").push(("orbit", yaw)))
			.on_north(move || norths.lock().expect("lock").push(("north", 0.0)))
			.build();
		let bounds = Rect::new(0.0, 0.0, 104.0, 104.0);
		gizmo.last_bounds.set(bounds);
		assert!(!gizmo.is_hit(bounds, Vec2::new(3.0, 3.0)));

		let (mut redraw, mut layout) = (false, false);
		let mut ctx = EventCtx::new(ObjectID::default(), &mut redraw, &mut layout);
		let mut drag = |gizmo: &mut OrientationGizmo, points: &[(f32, f32)]| {
			let button = |state, (x, y): (f32, f32)| InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position: Vec2::new(x, y),
			};
			gizmo.handle_event(&mut ctx, &button(ButtonState::Pressed, points[0]));
			for &(x, y) in &points[1..] {
				gizmo.handle_event(&mut ctx, &InputEvent::PointerMoved { position: Vec2::new(x, y) });
			}
			gizmo.handle_event(&mut ctx, &button(ButtonState::Released, points[points.len() - 1]));
			std::mem::take(&mut *log.lock().expect("lock"))
		};

		// Away from the N, a tap does nothing.
		assert!(drag(&mut gizmo, &[(52.0, 93.0)]).is_empty());
		assert_eq!(drag(&mut gizmo, &[(52.0, 11.0), (53.0, 11.0)]), vec![("north", 0.0)]);

		// From the top over the right to the bottom is half a turn, and the N comes along.
		let turned = drag(&mut gizmo, &[(52.0, 11.0), (93.0, 52.0), (52.0, 93.0)]);
		assert!(turned.iter().all(|(kind, _)| *kind == "turn"));
		assert!((turned.iter().map(|(_, by)| by).sum::<f32>() - PI).abs() < 1e-4);
		assert!(gizmo.north_position(bounds).dist(&Vec2::new(52.0, 93.0)) < 0.1);

		assert_eq!(drag(&mut gizmo, &[(52.0, 52.0), (62.0, 52.0)])[0].0, "orbit");
	}
}
