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
	Committing { anim: Animated<f32>, edge: BackEdge },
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
		matches!(self.state, BackState::Cancelling { .. } | BackState::Committing { .. })
	}

	pub fn edge(&self) -> BackEdge {
		match self.state {
			BackState::Idle => BackEdge::Left,
			BackState::Dragging { edge, .. } | BackState::Cancelling { edge, .. } | BackState::Committing { edge, .. } => edge,
		}
	}

	pub fn progress(&self) -> f32 {
		match &self.state {
			BackState::Idle => 0.0,
			BackState::Dragging { progress, .. } => *progress,
			BackState::Cancelling { anim, .. } | BackState::Committing { anim, .. } => anim.value().clamp(0.0, 1.0),
		}
	}

	pub fn feed(&mut self, event: BackEvent, reduced_motion: bool) -> BackStep {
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
				if reduced_motion || cur >= 0.98 {
					self.state = BackState::Idle;
					self.start_y = None;
					self.current_y = 0.0;
					BackStep::Complete
				} else {
					let ms = if cur <= 0.01 { 180 } else { 140 };
					let mut anim = Animated::new(cur);
					anim.set_target(1.0, Duration::from_millis(ms), Easing::EaseOut);
					self.state = BackState::Committing { anim, edge };
					BackStep::Ongoing
				}
			}
		}
	}

	/// Advances any running cancel/commit animation. Returns [`BackStep::Complete`] once when a commit finishes.
	pub fn poll(&mut self) -> BackStep {
		match &self.state {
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

	/// Standard Material 3 predictive-back card transform `(origin, scale, offset)` for `bounds`.
	pub fn card_transform(&self, bounds: Rect<f32>) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		let p = self.progress();
		if p <= 0.001 {
			return None;
		}
		let scale = 1.0 - 0.12 * p;
		let (anchor_x, dir) = match self.edge() {
			BackEdge::Left => (bounds.max.x, 1.0),
			BackEdge::Right => (bounds.x(), -1.0),
		};
		let origin = [anchor_x, bounds.y() + bounds.height() * 0.5];
		let offset_x = dir * bounds.width() * 0.12 * p;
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
	fn discrete_commit_completes_immediately_with_reduced_motion() {
		let mut anim = BackAnimator::new();
		assert_eq!(anim.feed(BackEvent::Committed, true), BackStep::Complete);
		assert!(!anim.is_active());
	}

	#[test]
	fn discrete_commit_synthesizes_animation() {
		let mut anim = BackAnimator::new();
		assert_eq!(anim.feed(BackEvent::Committed, false), BackStep::Ongoing);
		assert!(anim.is_animating());
	}
}
