// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use nimbus_except::Instant;
use nimbus_math::{Color, Quat, Rect, Vec2, Vec3};
use nimbus_theme::{ElevationTokens, Monet, RadiusTokens, Shadow, StrokeTokens, SubMonetPalette, SubMonetSurface, Theme};


static APP_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static IS_REDUCED: AtomicBool = AtomicBool::new(false);

/// How long each [`Animated`] takes, compared to normal: what the system says times what the application says. 0 ends them at
/// once. What follows a finger, and scrolling that goes on after one, keeps its speed.
pub fn animation_scale() -> f32 {
	if IS_REDUCED.load(Ordering::Relaxed) {
		return 0.0;
	}
	nimbus_platform::system_animation_scale() * f32::from_bits(APP_SCALE.load(Ordering::Relaxed))
}

/// A setting of the application, on top of that of the system. Counts for animations that start from now on.
pub fn set_animation_scale(scale: f32) {
	if scale.is_finite() {
		APP_SCALE.store(scale.clamp(0.0, 10.0).to_bits(), Ordering::Relaxed);
	}
}

/// Some systems only know whether there are animations at all.
pub(crate) fn set_reduced_motion(is_reduced: bool) {
	IS_REDUCED.store(is_reduced, Ordering::Relaxed);
}


pub trait Interpolate: Clone + Send + Sync + 'static {
	fn interpolate(&self, target: &Self, t: f32) -> Self;
}

impl Interpolate for f32 {
	#[inline]
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		*self + (*target - *self) * t
	}
}

impl Interpolate for Vec2<f32> {
	#[inline]
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Vec2::new(self.x.interpolate(&target.x, t), self.y.interpolate(&target.y, t))
	}
}

impl Interpolate for Vec3<f32> {
	#[inline]
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Vec3::new(
			self.x.interpolate(&target.x, t),
			self.y.interpolate(&target.y, t),
			self.z.interpolate(&target.z, t),
		)
	}
}

impl Interpolate for Quat<f32> {
	#[inline]
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		self.slerp(*target, t)
	}
}

impl Interpolate for Rect<f32> {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		if t <= 0.0 {
			return *self;
		}
		if (t - 1.0).abs() < 1e-5 {
			return *target;
		}

		// When spring overshoots past 1.0 or under 0.0, apply uniform physical scaling
		if t < 0.0 || t > 1.0 {
			return Rect::from_min_max(self.min.interpolate(&target.min, t), self.max.interpolate(&target.max, t));
		}

		let dx = (target.min.x + target.max.x) - (self.min.x + self.max.x);
		let dy = (target.min.y + target.max.y) - (self.min.y + self.max.y);

		// Fluid elastic stretch interpolation
		let t_lead = 1.0 - (1.0 - t).powf(1.4);
		let t_trail = t.powf(1.4);

		let (min_x, max_x) = if dx > 0.5 {
			let min_x = self.min.x + (target.min.x - self.min.x) * t_trail;
			let max_x = self.max.x + (target.max.x - self.max.x) * t_lead;
			(min_x, max_x)
		} else if dx < -0.5 {
			let min_x = self.min.x + (target.min.x - self.min.x) * t_lead;
			let max_x = self.max.x + (target.max.x - self.max.x) * t_trail;
			(min_x, max_x)
		} else {
			(
				self.min.x + (target.min.x - self.min.x) * t,
				self.max.x + (target.max.x - self.max.x) * t,
			)
		};

		let (min_y, max_y) = if dy > 0.5 {
			let min_y = self.min.y + (target.min.y - self.min.y) * t_trail;
			let max_y = self.max.y + (target.max.y - self.max.y) * t_lead;
			(min_y, max_y)
		} else if dy < -0.5 {
			let min_y = self.min.y + (target.min.y - self.min.y) * t_lead;
			let max_y = self.max.y + (target.max.y - self.max.y) * t_trail;
			(min_y, max_y)
		} else {
			(
				self.min.y + (target.min.y - self.min.y) * t,
				self.max.y + (target.max.y - self.max.y) * t,
			)
		};

		Rect::from_min_max(Vec2::new(min_x, min_y), Vec2::new(max_x, max_y))
	}
}

impl Interpolate for Color<f32> {
	#[inline]
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Color {
			r: self.r.interpolate(&target.r, t),
			g: self.g.interpolate(&target.g, t),
			b: self.b.interpolate(&target.b, t),
			a: self.a.interpolate(&target.a, t),
		}
	}
}

impl Interpolate for SubMonetSurface {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			main: self.main.interpolate(&target.main, t),
			on_main: self.on_main.interpolate(&target.on_main, t),
			variant: self.variant.interpolate(&target.variant, t),
			on_variant: self.on_variant.interpolate(&target.on_variant, t),
			dim: self.dim.interpolate(&target.dim, t),
			bright: self.bright.interpolate(&target.bright, t),
			container_lowest: self.container_lowest.interpolate(&target.container_lowest, t),
			container_low: self.container_low.interpolate(&target.container_low, t),
			container: self.container.interpolate(&target.container, t),
			container_high: self.container_high.interpolate(&target.container_high, t),
			container_highest: self.container_highest.interpolate(&target.container_highest, t),
			outline: self.outline.interpolate(&target.outline, t),
			outline_variant: self.outline_variant.interpolate(&target.outline_variant, t),
		}
	}
}

impl Interpolate for SubMonetPalette {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			main: self.main.interpolate(&target.main, t),
			on_main: self.on_main.interpolate(&target.on_main, t),
			container: self.container.interpolate(&target.container, t),
			on_container: self.on_container.interpolate(&target.on_container, t),
			fixed: self.fixed.interpolate(&target.fixed, t),
			fixed_dim: self.fixed_dim.interpolate(&target.fixed_dim, t),
			on_fixed: self.on_fixed.interpolate(&target.on_fixed, t),
			on_fixed_variant: self.on_fixed_variant.interpolate(&target.on_fixed_variant, t),
			outline: self.outline.interpolate(&target.outline, t),
		}
	}
}

impl Interpolate for Monet {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			primary: self.primary.interpolate(&target.primary, t),
			secondary: self.secondary.interpolate(&target.secondary, t),
			tertiary: self.tertiary.interpolate(&target.tertiary, t),
			error: self.error.interpolate(&target.error, t),
			surface: self.surface.interpolate(&target.surface, t),
			shadow: self.shadow.interpolate(&target.shadow, t),
		}
	}
}

impl Interpolate for Shadow {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			offset_x: self.offset_x.interpolate(&target.offset_x, t),
			offset_y: self.offset_y.interpolate(&target.offset_y, t),
			blur_radius: self.blur_radius.interpolate(&target.blur_radius, t),
			spread_radius: self.spread_radius.interpolate(&target.spread_radius, t),
			color: self.color.interpolate(&target.color, t),
		}
	}
}

impl Interpolate for ElevationTokens {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			level0: self.level0.interpolate(&target.level0, t),
			level1: self.level1.interpolate(&target.level1, t),
			level2: self.level2.interpolate(&target.level2, t),
			level3: self.level3.interpolate(&target.level3, t),
			level4: self.level4.interpolate(&target.level4, t),
			level5: self.level5.interpolate(&target.level5, t),
		}
	}
}

impl Interpolate for RadiusTokens {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		let full = if self.full >= f32::MAX * 0.5 || target.full >= f32::MAX * 0.5 {
			if t >= 0.5 { target.full } else { self.full }
		} else {
			self.full.interpolate(&target.full, t)
		};
		Self {
			none: self.none.interpolate(&target.none, t),
			xsmall: self.xsmall.interpolate(&target.xsmall, t),
			small: self.small.interpolate(&target.small, t),
			medium: self.medium.interpolate(&target.medium, t),
			large: self.large.interpolate(&target.large, t),
			xlarge: self.xlarge.interpolate(&target.xlarge, t),
			full,
		}
	}
}

impl Interpolate for StrokeTokens {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			thin: self.thin.interpolate(&target.thin, t),
			thick: self.thick.interpolate(&target.thick, t),
			heavier: self.heavier.interpolate(&target.heavier, t),
		}
	}
}

impl Interpolate for Theme {
	fn interpolate(&self, target: &Self, t: f32) -> Self {
		Self {
			monet: self.monet.interpolate(&target.monet, t),
			radius: self.radius.interpolate(&target.radius, t),
			elevation: self.elevation.interpolate(&target.elevation, t),
			stroke: self.stroke.interpolate(&target.stroke, t),
		}
	}
}


/// Easing curves for duration-based transitions
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
	Linear,
	EaseIn,
	EaseOut,
	EaseInOut,
	/// Material Design 3 Emphasized: (0.2, 0.0, 0.0, 1.0)
	Emphasized,
	/// Material Design 3 Standard Decelerate: (0.0, 0.0, 0.2, 1.0)
	Decelerate,
	/// Material Design 3 Standard Accelerate: (0.3, 0.0, 1.0, 1.0)
	Accelerate,
	/// Playful anticipation/overshoot then settle: ideal for popups, tooltips, checkmarks
	BackOut,
	/// Material 3 Emphasized Decelerate: (0.05, 0.7, 0.1, 1.0)
	EmphasizedDecelerate,
	/// Custom Cubic Bézier curve control points: (p1x, p1y, p2x, p2y)
	CubicBezier(f32, f32, f32, f32),
}

impl Easing {
	pub fn apply(&self, t: f32) -> f32 {
		let t = t.clamp(0.0, 1.0);
		match self {
			Easing::Linear => t,
			Easing::EaseIn => t * t * t,
			Easing::EaseOut => 1.0 - (1.0 - t).powi(3),
			Easing::EaseInOut => {
				if t < 0.5 {
					4.0 * t * t * t
				} else {
					1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
				}
			}
			Easing::Emphasized => sample_cubic_bezier(0.2, 0.0, 0.0, 1.0, t),
			Easing::Decelerate => sample_cubic_bezier(0.0, 0.0, 0.2, 1.0, t),
			Easing::Accelerate => sample_cubic_bezier(0.3, 0.0, 1.0, 1.0, t),
			Easing::BackOut => {
				let s = 1.4f32;
				let p = t - 1.0;
				1.0 + (s + 1.0) * p * p * p + s * p * p
			}
			Easing::EmphasizedDecelerate => sample_cubic_bezier(0.05, 0.7, 0.1, 1.0, t),
			Easing::CubicBezier(p1x, p1y, p2x, p2y) => sample_cubic_bezier(*p1x, *p1y, *p2x, *p2y, t),
		}
	}
}

/// Solves a cubic Bézier curve y given x = t using Newton-Raphson iteration
fn sample_cubic_bezier(p1x: f32, p1y: f32, p2x: f32, p2y: f32, t: f32) -> f32 {
	if t <= 0.0 {
		return 0.0;
	}
	if t >= 1.0 {
		return 1.0;
	}

	let mut s = t;
	for _ in 0..8 {
		let x = 3.0 * (1.0 - s) * (1.0 - s) * s * p1x + 3.0 * (1.0 - s) * s * s * p2x + s * s * s;
		let dx = 3.0 * (1.0 - s) * (1.0 - s) * p1x + 6.0 * (1.0 - s) * s * (p2x - p1x) + 3.0 * s * s * (1.0 - p2x);

		let err = x - t;
		if err.abs() < 1e-5 {
			break;
		}
		if dx.abs() > 1e-6 {
			s -= err / dx;
			s = s.clamp(0.0, 1.0);
		} else {
			break;
		}
	}

	3.0 * (1.0 - s) * (1.0 - s) * s * p1y + 3.0 * (1.0 - s) * s * s * p2y + s * s * s
}


/// Physics-based spring parameters (damped harmonic oscillator)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
	pub mass: f32,
	pub stiffness: f32,
	pub damping: f32,
}

impl Spring {
	/// Smooth, critically-damped feel with no overshoot. Ideal for transitions
	pub const SMOOTH: Self = Self {
		mass: 1.0,
		stiffness: 180.0,
		damping: 24.0,
	};

	/// Fast, responsive approach with slight settling. Ideal for scrolling and switches
	pub const SNAPPY: Self = Self {
		mass: 1.0,
		stiffness: 320.0,
		damping: 32.0,
	};

	/// Highly responsive spring with subtle playful overshoot (~4-5%), ideal for tabs, switches, and sliders
	pub const INTERACTIVE: Self = Self {
		mass: 1.0,
		stiffness: 280.0,
		damping: 24.0,
	};

	/// Playful bounce with controlled overshoot. Ideal for alerts and buttons
	pub const BOUNCY: Self = Self {
		mass: 1.0,
		stiffness: 220.0,
		damping: 14.0,
	};

	pub fn new(mass: f32, stiffness: f32, damping: f32) -> Self {
		Self { mass, stiffness, damping }
	}

	/// The same movement, but it takes `scale` times as long.
	pub fn scaled(self, scale: f32) -> Self {
		let scale = scale.max(0.01);
		Self {
			stiffness: self.stiffness / (scale * scale),
			damping: self.damping / scale,
			..self
		}
	}

	/// Solves the spring position at elapsed time `t`
	pub fn solve(&self, t_sec: f32) -> (f32, bool) {
		self.solve_from(t_sec, 0.0)
	}

	/// Like [`Self::solve`], with a speed at the start. 1 is the whole way in a second.
	pub fn solve_from(&self, t_sec: f32, speed: f32) -> (f32, bool) {
		if t_sec <= 0.0 {
			return (0.0, false);
		}

		let m = self.mass.max(0.001);
		let k = self.stiffness.max(0.001);
		let c = self.damping.max(0.0);

		let omega0 = (k / m).sqrt();
		let zeta = c / (2.0 * (k * m).sqrt());

		let x0 = -1.0f32; // initial displacement relative to target
		let v0 = speed; // initial velocity

		let (x, v) = if zeta < 1.0 {
			// Underdamped (oscillates / bounces)
			let omega_d = omega0 * (1.0 - zeta * zeta).sqrt();
			let decay = (-zeta * omega0 * t_sec).exp();
			let cos_val = (omega_d * t_sec).cos();
			let sin_val = (omega_d * t_sec).sin();

			let a = x0;
			let b = (v0 + zeta * omega0 * x0) / omega_d;

			let pos = decay * (a * cos_val + b * sin_val);
			let vel = -zeta * omega0 * pos + decay * (-a * omega_d * sin_val + b * omega_d * cos_val);
			(pos, vel)
		} else if (zeta - 1.0).abs() < 1e-4 {
			// Critically damped
			let decay = (-omega0 * t_sec).exp();
			let pos = decay * (x0 + (v0 + omega0 * x0) * t_sec);
			let vel = decay * (v0 - omega0 * (x0 + (v0 + omega0 * x0) * t_sec) + (v0 + omega0 * x0));
			(pos, vel)
		} else {
			// Overdamped
			let r1 = -omega0 * (zeta - (zeta * zeta - 1.0).sqrt());
			let r2 = -omega0 * (zeta + (zeta * zeta - 1.0).sqrt());

			let c2 = (v0 - r1 * x0) / (r2 - r1);
			let c1 = x0 - c2;

			let pos = c1 * (r1 * t_sec).exp() + c2 * (r2 * t_sec).exp();
			let vel = c1 * r1 * (r1 * t_sec).exp() + c2 * r2 * (r2 * t_sec).exp();
			(pos, vel)
		};

		let factor = 1.0 + x;
		let settled = x.abs() < 0.001 && v.abs() < 0.01;

		if settled { (1.0, true) } else { (factor, false) }
	}
}

impl Default for Spring {
	fn default() -> Self {
		Self::SMOOTH
	}
}


#[derive(Clone, Copy, Debug, PartialEq)]
enum AnimMode {
	Idle,
	Curve { duration: Duration, easing: Easing },
	/// With the speed at the start.
	Spring(Spring, f32),
}


#[derive(Clone, Debug, PartialEq)]
pub struct Animated<T> {
	start: T,
	target: T,
	start_time: Option<Instant>,
	mode: AnimMode,
}

impl<T: Interpolate> Animated<T> {
	pub fn new(initial: T) -> Self {
		Self {
			start: initial.clone(),
			target: initial,
			start_time: None,
			mode: AnimMode::Idle,
		}
	}

	pub fn value(&self) -> T {
		self.value_at(Instant::now())
	}

	pub fn value_at(&self, now: Instant) -> T {
		match self.mode {
			AnimMode::Idle => self.target.clone(),
			AnimMode::Curve { duration, easing } => {
				let start_time = match self.start_time {
					Some(t) => t,
					None => return self.target.clone(),
				};

				if now <= start_time {
					return self.start.clone();
				}

				let elapsed = now.duration_since(start_time);
				if elapsed >= duration {
					return self.target.clone();
				}

				let progress = elapsed.as_secs_f32() / duration.as_secs_f32().max(0.0001);
				let t = easing.apply(progress);
				self.start.interpolate(&self.target, t)
			}
			AnimMode::Spring(spring, speed) => {
				let start_time = match self.start_time {
					Some(t) => t,
					None => return self.target.clone(),
				};

				if now <= start_time {
					return self.start.clone();
				}

				let elapsed_sec = now.duration_since(start_time).as_secs_f32();
				let (factor, settled) = spring.solve_from(elapsed_sec, speed);

				if settled {
					self.target.clone()
				} else {
					self.start.interpolate(&self.target, factor)
				}
			}
		}
	}

	pub fn is_animating(&self) -> bool {
		self.is_animating_at(Instant::now())
	}

	pub fn is_animating_at(&self, now: Instant) -> bool {
		match self.mode {
			AnimMode::Idle => false,
			AnimMode::Curve { duration, .. } => match self.start_time {
				Some(start) => now < start + duration,
				None => false,
			},
			AnimMode::Spring(spring, speed) => match self.start_time {
				Some(start) => {
					let elapsed = now.saturating_duration_since(start).as_secs_f32();
					let (_, settled) = spring.solve_from(elapsed, speed);
					!settled
				}
				None => false,
			},
		}
	}

	pub fn set_target(&mut self, target: T, duration: Duration, easing: Easing) {
		self.set_target_scaled(target, duration, easing, animation_scale());
	}

	fn set_target_scaled(&mut self, target: T, duration: Duration, easing: Easing, scale: f32) {
		let duration = duration.mul_f32(scale);
		if duration.is_zero() {
			return self.snap_to(target);
		}
		let current = self.value();
		self.start = current;
		self.target = target;
		self.start_time = Some(Instant::now());
		self.mode = AnimMode::Curve { duration, easing };
	}

	pub fn set_target_spring(&mut self, target: T, spring: Spring) {
		self.start_spring(target, spring, 0.0, animation_scale());
	}

	fn start_spring(&mut self, target: T, spring: Spring, speed: f32, scale: f32) {
		if scale <= 0.0 {
			return self.snap_to(target);
		}
		let current = self.value();
		self.start = current;
		self.target = target;
		self.start_time = Some(Instant::now());
		self.mode = AnimMode::Spring(spring.scaled(scale), speed);
	}

	pub fn snap_to(&mut self, value: T) {
		self.start = value.clone();
		self.target = value;
		self.start_time = None;
		self.mode = AnimMode::Idle;
	}

	pub fn target(&self) -> &T {
		&self.target
	}
}

impl Animated<f32> {
	/// Goes on with the speed that a finger gave it, in units per second.
	pub fn set_target_spring_from(&mut self, target: f32, spring: Spring, velocity: f32) {
		self.start_spring_from(target, spring, velocity, animation_scale());
	}

	fn start_spring_from(&mut self, target: f32, spring: Spring, velocity: f32, scale: f32) {
		let way = target - self.value();
		// Without a way to go there is nothing the speed could be a part of.
		let speed = if way.abs() > 1e-4 { (velocity / way).clamp(-1000.0, 1000.0) } else { 0.0 };
		self.start_spring(target, spring, speed, scale);
	}
}

impl<T: Interpolate + Default> Default for Animated<T> {
	fn default() -> Self {
		Self::new(T::default())
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	fn at(anim: &Animated<f32>, millis: u64) -> f32 {
		anim.value_at(anim.start_time.unwrap() + Duration::from_millis(millis))
	}

	#[test]
	fn half_the_scale_is_twice_as_fast() {
		let (mut normal, mut fast) = (Animated::new(0.0f32), Animated::new(0.0f32));
		normal.set_target_scaled(1.0, Duration::from_millis(200), Easing::EaseOut, 1.0);
		fast.set_target_scaled(1.0, Duration::from_millis(200), Easing::EaseOut, 0.5);
		assert!((at(&normal, 100) - at(&fast, 50)).abs() < 1e-4);
		assert!(!fast.is_animating_at(fast.start_time.unwrap() + Duration::from_millis(101)));

		for spring in [Spring::SMOOTH, Spring::INTERACTIVE, Spring::BOUNCY] {
			normal.snap_to(0.0);
			fast.snap_to(0.0);
			normal.start_spring(1.0, spring, 0.0, 1.0);
			fast.start_spring(1.0, spring, 0.0, 0.5);
			for millis in [40, 120, 300] {
				assert!((at(&normal, millis) - at(&fast, millis / 2)).abs() < 1e-3, "{spring:?} {millis}");
			}
		}
	}

	#[test]
	fn no_animations_means_there_at_once() {
		let mut anim = Animated::new(0.0f32);
		anim.set_target_scaled(1.0, Duration::from_millis(200), Easing::EaseOut, 0.0);
		assert!(!anim.is_animating() && anim.value() == 1.0);
		anim.start_spring(2.0, Spring::SMOOTH, 0.0, 0.0);
		assert!(!anim.is_animating() && anim.value() == 2.0);
	}

	#[test]
	fn a_spring_goes_on_as_fast_as_the_finger_was() {
		for (scale, velocity) in [(1.0, 800.0), (0.5, 800.0), (1.0, -300.0)] {
			let mut anim = Animated::new(100.0f32);
			anim.start_spring_from(400.0, Spring::SMOOTH, velocity, scale);
			// So soon that the spring itself did nothing yet.
			let speed = (anim.value_at(anim.start_time.unwrap() + Duration::from_micros(100)) - 100.0) * 10_000.0;
			assert!((speed - velocity).abs() < 30.0, "{speed} and not {velocity}");
			assert!((at(&anim, 3000) - 400.0).abs() < 0.5);
		}
	}
}
