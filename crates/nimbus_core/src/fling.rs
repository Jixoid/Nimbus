// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! How scrolling goes on after the finger was lifted. The curve is the one of `OverScroller` in Android, so content here moves
//! like in the other apps of a phone.

use std::collections::VecDeque;
use std::time::Duration;

use nimbus_except::Instant;
use nimbus_math::Vec2;


/// Points per second. A slower finger does not set anything in motion, a faster one counts as this.
const MIN_SPEED: f32 = 50.0;
const MAX_SPEED: f32 = 8000.0;

/// ln 0.78 / ln 0.9. The distance grows with the speed to the power of r / (r - 1) = 1.74, the time with 1 / (r - 1) = 0.74.
const RATE: f32 = 2.358_201_8;
/// Friction 0.015 on 386.09 inch/s² at 160 points per inch, times 0.84 for the feel.
const FRICTION: f32 = 0.015 * 386.0878 * 160.0 * 0.84;
/// Where the straight start of the curve would reach its end.
const INFLEXION: f32 = 0.35;

/// How far back the speed of a finger looks.
const HISTORY: Duration = Duration::from_millis(100);
/// A finger that did not move for this long has stopped.
const STOP_TIME: Duration = Duration::from_millis(40);
/// Movements that come closer together than this were read in one go, and their times say nothing.
const SAME_TIME: Duration = Duration::from_millis(3);
/// Within the history, a movement counts less by a factor of e for each of these.
const WEIGHT_TIME: f32 = 0.03;

/// A swipe adds to the one before only when the finger was down for less than this.
const CARRY_TIME: Duration = Duration::from_millis(300);


/// The speed of a finger, from where it was lately.
#[derive(Clone, Debug, Default)]
pub(crate) struct VelocityTracker {
	samples: VecDeque<(Instant, Vec2<f32>)>,
}

impl VelocityTracker {
	pub fn clear(&mut self) {
		self.samples.clear();
	}

	pub fn add(&mut self, now: Instant, pos: Vec2<f32>) {
		if let Some((time, last)) = self.samples.back_mut() {
			let since = now.duration_since(*time);
			if since < SAME_TIME {
				*last = pos;
				return;
			}
			if since > STOP_TIME {
				self.samples.clear();
			}
		}
		self.samples.push_back((now, pos));
		while self.samples.front().is_some_and(|(time, _)| now.duration_since(*time) > HISTORY) {
			self.samples.pop_front();
		}
	}

	/// The slope of a line through the samples, in points per second.
	pub fn velocity(&self, now: Instant) -> Vec2<f32> {
		let Some(&(last, origin)) = self.samples.back() else { return Vec2::ZERO };
		if now.duration_since(last) > STOP_TIME {
			return Vec2::ZERO;
		}
		let sample = |&(time, pos): &(Instant, Vec2<f32>)| {
			let t = -last.duration_since(time).as_secs_f32();
			((t / WEIGHT_TIME).exp(), t, pos - origin)
		};
		let (mut weight, mut mean_t, mut mean) = (0.0, 0.0, Vec2::ZERO);
		for (w, t, pos) in self.samples.iter().map(sample) {
			weight += w;
			mean_t += w * t;
			mean += pos * w;
		}
		mean_t /= weight;
		mean *= 1.0 / weight;
		let (mut spread, mut slope) = (0.0, Vec2::ZERO);
		for (w, t, pos) in self.samples.iter().map(sample) {
			spread += w * (t - mean_t) * (t - mean_t);
			slope += (pos - mean) * (w * (t - mean_t));
		}
		if spread > 0.0 { slope * (1.0 / spread) } else { Vec2::ZERO }
	}
}


/// One direction of a fling.
#[derive(Clone, Copy, Debug, Default)]
struct Axis {
	distance: f32,
	/// Seconds.
	duration: f32,
}

impl Axis {
	fn new(speed: f32) -> Self {
		if speed.abs() < MIN_SPEED {
			return Self::default();
		}
		let force = INFLEXION * speed.abs().min(MAX_SPEED) / FRICTION;
		Self {
			distance: FRICTION * force.powf(RATE / (RATE - 1.0)) * speed.signum(),
			duration: force.powf(1.0 / (RATE - 1.0)),
		}
	}

	/// Where it is and how fast.
	fn at(&self, seconds: f32) -> (f32, f32) {
		if seconds >= self.duration {
			return (self.distance, 0.0);
		}
		let (part, slope) = curve(seconds / self.duration);
		(self.distance * part, self.distance / self.duration * slope)
	}
}

/// How far content goes by itself after a finger let go of it with `speed`, in points and points per second.
pub fn fling_distance(speed: f32) -> f32 {
	Axis::new(speed).distance
}

/// From 0 to 1, and how steep it is there. Both the time and the way are cubics of the same parameter.
fn curve(time: f32) -> (f32, f32) {
	const START: f32 = 0.5 * INFLEXION;
	const END: f32 = INFLEXION;
	let cubic = |x: f32, from: f32, to: f32| 3.0 * x * (1.0 - x) * ((1.0 - x) * from + x * to) + x * x * x;
	let slope = |x: f32, from: f32, to: f32| {
		3.0 * ((1.0 - x) * (1.0 - x) * from + 2.0 * x * (1.0 - x) * (to - from) + x * x * (1.0 - to))
	};
	let (mut low, mut high) = (0.0, 1.0);
	for _ in 0..20 {
		let middle = (low + high) * 0.5;
		if cubic(middle, START, END) < time { low = middle } else { high = middle }
	}
	let x = (low + high) * 0.5;
	(cubic(x, 0.5, 1.0), slope(x, 0.5, 1.0) / slope(x, START, END))
}


/// Content that moves by itself.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fling {
	start: Instant,
	x: Axis,
	y: Axis,
	/// How far it was moved already.
	done: Vec2<f32>,
}

impl Fling {
	/// `before` is the fling that the finger caught, and `down` when. Swipes in quick succession add up.
	pub fn new(now: Instant, velocity: Vec2<f32>, before: Option<Fling>, down: Instant) -> Self {
		let rest = match before {
			Some(fling) if now.duration_since(down) < CARRY_TIME => fling.velocity(now),
			_ => Vec2::ZERO,
		};
		let add = |speed: f32, rest: f32| if speed.abs() >= MIN_SPEED && speed * rest > 0.0 { speed + rest } else { speed };
		Self {
			start: now,
			x: Axis::new(add(velocity.x, rest.x)),
			y: Axis::new(add(velocity.y, rest.y)),
			done: Vec2::ZERO,
		}
	}

	pub fn is_over(&self, now: Instant) -> bool {
		now.duration_since(self.start).as_secs_f32() >= self.x.duration.max(self.y.duration)
	}

	pub fn velocity(&self, now: Instant) -> Vec2<f32> {
		let seconds = now.duration_since(self.start).as_secs_f32();
		Vec2::new(self.x.at(seconds).1, self.y.at(seconds).1)
	}

	/// How far to move since the last time.
	pub fn step(&mut self, now: Instant) -> Vec2<f32> {
		let seconds = now.duration_since(self.start).as_secs_f32();
		let to = Vec2::new(self.x.at(seconds).0, self.y.at(seconds).0);
		let delta = to - self.done;
		self.done = to;
		delta
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	fn fling(now: Instant, speed: f32) -> Fling {
		Fling::new(now, Vec2::new(0.0, speed), None, now)
	}

	/// Measured with the OverScroller of an Android 16 phone.
	#[test]
	fn it_goes_as_far_as_in_android() {
		let now = Instant::now();
		for (speed, distance, seconds) in [(500.0, 58.0, 0.33), (1000.0, 194.0, 0.56), (3000.0, 1309.0, 1.25), (8000.0, 7186.0, 2.57)] {
			let mut fling = fling(now, speed);
			assert!((fling.y.duration - seconds).abs() < 0.01, "{speed}: {} s", fling.y.duration);
			let way = fling.step(now + Duration::from_secs(4)).y;
			assert!((way - distance).abs() < 1.0, "{speed}: {way}");
		}
		assert!((fling_distance(-3000.0) + 1309.0).abs() < 1.0);
		let mut fling = fling(now, 3000.0);
		for (millis, distance) in [(100, 293.0), (300, 745.0), (500, 1016.0), (1000, 1286.0)] {
			fling.done = Vec2::ZERO;
			let way = fling.step(now + Duration::from_millis(millis)).y;
			assert!((way - distance).abs() < 12.0, "{millis} ms: {way}");
		}
	}

	#[test]
	fn it_starts_with_the_speed_of_the_finger_and_only_slows_down() {
		let now = Instant::now();
		let mut fling = fling(now, -3000.0);
		let mut last = 3000.0 * 1.03;
		for frame in 1..80 {
			let speed = -fling.step(now + Duration::from_micros(16_667 * frame)).y * 60.0;
			assert!(speed <= last + 1.0, "frame {frame}: {speed} after {last}");
			assert!(frame > 3 || speed > 2850.0, "frame {frame}: {speed}");
			last = speed;
		}
		assert!(fling.is_over(now + Duration::from_millis(1300)));
	}

	#[test]
	fn quick_swipes_the_same_way_add_up() {
		let now = Instant::now();
		let before = Some(fling(now, 3000.0));
		let later = now + Duration::from_millis(200);
		let speed = |velocity: f32, down: Instant| Fling::new(later, Vec2::new(0.0, velocity), before, down).velocity(later).y;
		assert!(speed(2000.0, now + Duration::from_millis(100)) > 4000.0);
		assert!((speed(-2000.0, now + Duration::from_millis(100)) + 2000.0).abs() < 60.0);
		let held = later - Duration::from_millis(400);
		assert!((speed(2000.0, held) - 2000.0).abs() < 60.0);
	}

	#[test]
	fn the_speed_of_a_finger() {
		let start = Instant::now();
		let mut tracker = VelocityTracker::default();
		// Two movements at a time, as they come with every frame, and frames that are not even.
		for frame in 0..8u64 {
			let read = start + Duration::from_millis(frame * 16 + [0, 2, 1, 3][frame as usize % 4]);
			for half in [0.0, 8.0] {
				let y = -(frame as f32 * 16.0 + half) * 2.0;
				tracker.add(read + Duration::from_micros(half as u64 * 10), Vec2::new(0.0, y));
			}
		}
		let end = start + Duration::from_millis(7 * 16 + 5);
		let speed = tracker.velocity(end).y;
		assert!((speed + 2000.0).abs() < 200.0, "{speed}");
		assert_eq!(tracker.velocity(end + STOP_TIME), Vec2::ZERO);
	}
}
