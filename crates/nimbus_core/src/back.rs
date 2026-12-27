// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::time::Duration;

use nimbus_math::Rect;

pub use nimbus_platform::back::{BackEdge, BackEvent};

use crate::anim::{Animated, Easing};


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackStep {
	Ongoing,
	Complete,
}

enum BackState {
	Idle,
	Dragging { progress: f32, edge: BackEdge },
	Cancelling { anim: Animated<f32>, edge: BackEdge },
	/// The page leaves the window from where the gesture left it at `from`.
	Committing { anim: Animated<f32>, from: f32, edge: BackEdge },
	/// A new page comes in, the way it would leave on [`BackEvent::Committed`].
	Entering { anim: Animated<f32>, waits: bool },
}

/// Reusable state machine for Material 3 predictive back transitions.
///
/// On Android 14+ (API 34+) live `Started`/`Progressed` events scrub the visual progress.
/// On Android 10-13 and desktops where only `Committed` arrives, a short synthesized
/// animation plays automatically before returning [`BackStep::Complete`].
pub struct BackAnimator {
	state: BackState,
	start_y: Option<f32>,
	current_y: f32,
}

impl Default for BackAnimator {
	fn default() -> Self {
		Self::new()
	}
}

impl BackAnimator {
	pub fn new() -> Self {
		Self {
			state: BackState::Idle,
			start_y: None,
			current_y: 0.0,
		}
	}

	pub fn is_active(&self) -> bool {
		!matches!(self.state, BackState::Idle)
	}

	pub fn is_animating(&self) -> bool {
		matches!(self.state, BackState::Cancelling { .. } | BackState::Committing { .. } | BackState::Entering { .. })
	}

	pub fn edge(&self) -> BackEdge {
		match self.state {
			BackState::Idle | BackState::Entering { .. } => BackEdge::Left,
			BackState::Dragging { edge, .. } | BackState::Cancelling { edge, .. } | BackState::Committing { edge, .. } => edge,
		}
	}

	pub fn progress(&self) -> f32 {
		match &self.state {
			BackState::Idle => 0.0,
			BackState::Dragging { progress, .. } => *progress,
			BackState::Cancelling { anim, .. } => anim.value().clamp(0.0, 1.0),
			BackState::Committing { from, .. } => from + (1.0 - from) * self.leaving(),
			BackState::Entering { .. } => self.leaving(),
		}
	}

	/// How much of the way out of the window a committed page has gone, or a new one still has to come.
	fn leaving(&self) -> f32 {
		match &self.state {
			BackState::Committing { anim, .. } | BackState::Entering { anim, .. } => anim.value().clamp(0.0, 1.0),
			_ => 0.0,
		}
	}

	/// Lets the top page slide in over the previous one. It starts with the second [`poll`](Self::poll), so that the
	/// time it takes to build the page is not missing from the animation.
	pub fn enter(&mut self) {
		*self = Self { state: BackState::Entering { anim: Animated::new(1.0), waits: true }, ..Self::new() };
	}

	pub fn feed(&mut self, event: BackEvent, reduced_motion: bool) -> BackStep {
		if matches!(self.state, BackState::Entering { .. }) && !reduced_motion {
			if event == BackEvent::Committed {
				// It turns round where it is.
				let mut anim = Animated::new(self.leaving());
				anim.set_target(1.0, Duration::from_millis(250), Easing::Decelerate);
				self.state = BackState::Committing { anim, from: 0.0, edge: BackEdge::Left };
			}
			// A gesture takes the page once it is there.
			return BackStep::Ongoing;
		}
		match event {
			BackEvent::Started { progress, y, edge } => {
				self.start_y = Some(y);
				self.current_y = y;
				self.state = BackState::Dragging {
					progress: progress.clamp(0.0, 1.0),
					edge,
				};
				BackStep::Ongoing
			}
			BackEvent::Progressed { progress, y, edge } => {
				if self.start_y.is_none() {
					self.start_y = Some(y);
				}
				self.current_y = y;
				self.state = BackState::Dragging {
					progress: progress.clamp(0.0, 1.0),
					edge,
				};
				BackStep::Ongoing
			}
			BackEvent::Cancelled => {
				let cur = self.progress();
				let edge = self.edge();
				if reduced_motion || cur <= 0.01 {
					self.state = BackState::Idle;
					self.start_y = None;
					self.current_y = 0.0;
				} else {
					let mut anim = Animated::new(cur);
					anim.set_target(0.0, Duration::from_millis(160), Easing::EaseOut);
					self.state = BackState::Cancelling { anim, edge };
				}
				BackStep::Ongoing
			}
			BackEvent::Committed => {
				let cur = self.progress();
				let edge = self.edge();
				if reduced_motion {
					self.state = BackState::Idle;
					self.start_y = None;
					self.current_y = 0.0;
					BackStep::Complete
				} else {
					let ms = if cur <= 0.01 { 300 } else { 250 };
					let mut anim = Animated::new(0.0);
					anim.set_target(1.0, Duration::from_millis(ms), Easing::Decelerate);
					self.state = BackState::Committing { anim, from: cur, edge };
					BackStep::Ongoing
				}
			}
		}
	}

	/// Advances any running cancel/commit animation. Returns [`BackStep::Complete`] once when a commit finishes.
	pub fn poll(&mut self) -> BackStep {
		match &mut self.state {
			BackState::Entering { anim, waits } => {
				if std::mem::take(waits) {
					return BackStep::Ongoing;
				}
				if *anim.target() != 0.0 {
					anim.set_target(0.0, Duration::from_millis(300), Easing::Decelerate);
				} else if !anim.is_animating() {
					self.state = BackState::Idle;
				}
				BackStep::Ongoing
			}
			BackState::Committing { anim, .. } if !anim.is_animating() => {
				self.state = BackState::Idle;
				self.start_y = None;
				self.current_y = 0.0;
				BackStep::Complete
			}
			BackState::Cancelling { anim, .. } if !anim.is_animating() => {
				self.state = BackState::Idle;
				self.start_y = None;
				self.current_y = 0.0;
				BackStep::Ongoing
			}
			_ => BackStep::Ongoing,
		}
	}

	/// Standard Material 3 predictive-back card transform `(origin, scale, offset)` for `bounds`. Once committed, the
	/// card keeps its size and goes on until it is out of `bounds`.
	pub fn card_transform(&self, bounds: Rect<f32>) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		let leaving = self.leaving();
		let p = match self.state {
			BackState::Committing { from, .. } => from,
			BackState::Entering { .. } => 0.0,
			_ => self.progress(),
		};
		if p <= 0.001 && leaving <= 0.0 {
			return None;
		}
		let scale = 1.0 - 0.12 * p;
		let (anchor_x, dir) = match self.edge() {
			BackEdge::Left => (bounds.max.x, 1.0),
			BackEdge::Right => (bounds.x(), -1.0),
		};
		let origin = [anchor_x, bounds.y() + bounds.height() * 0.5];
		let pulled = 0.12 * p;
		let offset_x = dir * bounds.width() * (pulled + (1.0 - pulled) * leaving);
		let offset_y = self
			.start_y
			.map(|sy| ((self.current_y - sy) * 0.10).clamp(-24.0, 24.0) * p)
			.unwrap_or(0.0);
		Some((origin, [scale, scale], [offset_x, offset_y]))
	}

	/// Subtle Material 3 parallax transform `(origin, scale, offset)` for the previous page revealed behind.
	pub fn underneath_transform(&self, bounds: Rect<f32>) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		let p = self.progress();
		if p <= 0.001 {
			return None;
		}
		let scale = 0.96 + 0.04 * p;
		let dir = match self.edge() {
			BackEdge::Left => 1.0,
			BackEdge::Right => -1.0,
		};
		let origin = [bounds.x() + bounds.width() * 0.5, bounds.y() + bounds.height() * 0.5];
		let offset_x = -dir * bounds.width() * 0.04 * (1.0 - p);
		Some((origin, [scale, scale], [offset_x, 0.0]))
	}

	/// The radii for the top page, so that it leaves with the corners of the screen. `screen` are those of
	/// [`UiTree::window_corners`](crate::UiTree::window_corners); a screen with square corners leaves the page square.
	pub fn card_corners(&self, screen: [f32; 4]) -> Option<[f32; 4]> {
		self.corners(screen, self.progress())
	}

	/// The radii for the page that is revealed, which become square again as it fills the screen.
	pub fn underneath_corners(&self, screen: [f32; 4]) -> Option<[f32; 4]> {
		self.corners(screen, 1.0 - self.progress())
	}

	fn corners(&self, screen: [f32; 4], away: f32) -> Option<[f32; 4]> {
		// Full early on: at the edges of the screen the difference does not show.
		let part = (away / 0.1).clamp(0.0, 1.0);
		(self.is_active() && part > 0.0 && screen != [0.0; 4]).then(|| screen.map(|r| r * part))
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn live_gesture_and_cancel() {
		let mut anim = BackAnimator::new();
		assert!(!anim.is_active());
		assert_eq!(
			anim.feed(BackEvent::Started { progress: 0.4, y: 100.0, edge: BackEdge::Left }, false),
			BackStep::Ongoing
		);
		assert!((anim.progress() - 0.4).abs() < 1e-4);
		let tf = anim.card_transform(Rect::new(0.0, 0.0, 400.0, 800.0)).unwrap();
		assert!((tf.1[0] - 0.952).abs() < 1e-4);
		assert!(tf.2[0] > 0.0);

		let under = anim.underneath_transform(Rect::new(0.0, 0.0, 400.0, 800.0)).unwrap();
		assert!((under.1[0] - 0.976).abs() < 1e-4);
		assert!(under.2[0] < 0.0);

		anim.feed(BackEvent::Cancelled, true);
		assert!(!anim.is_active());
		assert_eq!(anim.progress(), 0.0);
	}

	#[test]
	fn pages_take_the_corners_of_the_screen() {
		let screen = [30.0, 30.0, 20.0, 20.0];
		let mut anim = BackAnimator::new();
		assert_eq!(anim.card_corners(screen), None);
		assert_eq!(anim.underneath_corners(screen), None);
		let drag = |progress| BackEvent::Progressed { progress, y: 0.0, edge: BackEdge::Left };
		anim.feed(drag(0.0), false);
		assert_eq!(anim.card_corners(screen), None);
		anim.feed(drag(0.05), false);
		assert_eq!(anim.card_corners(screen), Some([15.0, 15.0, 10.0, 10.0]));
		anim.feed(drag(0.5), false);
		assert_eq!(anim.card_corners(screen), Some(screen));
		assert_eq!(anim.underneath_corners(screen), Some(screen));
		assert_eq!(anim.card_corners([0.0; 4]), None);
		anim.feed(drag(1.0), false);
		assert_eq!(anim.underneath_corners(screen), None);
	}

	#[test]
	fn discrete_commit_completes_immediately_with_reduced_motion() {
		let mut anim = BackAnimator::new();
		assert_eq!(anim.feed(BackEvent::Committed, true), BackStep::Complete);
		assert!(!anim.is_active());
	}

	#[test]
	fn a_committed_page_leaves_the_window_from_where_the_finger_left_it() {
		let bounds = Rect::new(10.0, 0.0, 400.0, 800.0);
		// The left and right side of the page on the screen.
		let sides = |anim: &BackAnimator| {
			let (origin, scale, offset) = anim.card_transform(bounds).unwrap();
			[bounds.x(), bounds.max.x].map(|x| origin[0] + (x - origin[0]) * scale[0] + offset[0])
		};
		for (edge, from) in [(BackEdge::Left, 0.4), (BackEdge::Right, 0.4), (BackEdge::Left, 1.0)] {
			let mut anim = BackAnimator::new();
			anim.feed(BackEvent::Started { progress: from, y: 0.0, edge }, false);
			let held = sides(&anim);
			assert_eq!(anim.feed(BackEvent::Committed, false), BackStep::Ongoing);
			anim.state = BackState::Committing { anim: Animated::new(0.0), from, edge };
			assert_eq!(sides(&anim), held);
			anim.state = BackState::Committing { anim: Animated::new(1.0), from, edge };
			let [left, right] = sides(&anim);
			assert!(if edge == BackEdge::Left { left >= bounds.max.x } else { right <= bounds.x() }, "{left} {right}");
			assert_eq!(anim.progress(), 1.0);
			assert_eq!(anim.poll(), BackStep::Complete);
		}
	}

	#[test]
	fn a_new_page_comes_in_the_way_it_would_leave() {
		let bounds = Rect::new(0.0, 0.0, 400.0, 800.0);
		let mut anim = BackAnimator::new();
		anim.enter();
		assert!(anim.is_active() && anim.is_animating());
		assert_eq!(anim.card_transform(bounds).unwrap().2[0], 400.0);
		anim.state = BackState::Entering { anim: Animated::new(0.5), waits: false };
		let (_, scale, offset) = anim.card_transform(bounds).unwrap();
		assert_eq!((scale[0], offset[0]), (1.0, 200.0));
		// Going back from there does not jump, and a gesture waits.
		anim.feed(BackEvent::Started { progress: 0.0, y: 0.0, edge: BackEdge::Right }, false);
		assert_eq!(anim.card_transform(bounds).unwrap().2[0], 200.0);
		assert_eq!(anim.feed(BackEvent::Committed, false), BackStep::Ongoing);
		let offset = anim.card_transform(bounds).unwrap().2[0];
		assert!((200.0..260.0).contains(&offset), "{offset}");

		anim.enter();
		anim.poll();
		assert_eq!(anim.progress(), 1.0);
		anim.poll();
		std::thread::sleep(Duration::from_millis(320));
		assert_eq!(anim.poll(), BackStep::Ongoing);
		assert!(!anim.is_active());
	}

	#[test]
	fn discrete_commit_synthesizes_animation() {
		let mut anim = BackAnimator::new();
		assert_eq!(anim.feed(BackEvent::Committed, false), BackStep::Ongoing);
		assert!(anim.is_animating());
	}
}
