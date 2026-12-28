// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Reads the gamepads of the system in a thread of its own, as they do not wake up the event loop.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use gilrs::{Axis, Button, EventType, Gilrs, GilrsBuilder};
use nimbus_except::{Instant, nimbus_warn};
use nimbus_math::Vec2;

use crate::nav::{Direction, GamepadInput};


/// How far a stick goes before it counts, and how far back until it no longer does.
const PRESS: f32 = 0.6;
const RELEASE: f32 = 0.4;
const DEAD_ZONE: f32 = 0.2;
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_INTERVAL: Duration = Duration::from_millis(110);
const SCROLL_INTERVAL: Duration = Duration::from_millis(16);
/// Points per second with the stick all the way.
const SCROLL_SPEED: f32 = 1400.0;

pub(crate) struct Gamepads {
	inputs: Receiver<GamepadInput>,
}

impl Gamepads {
	/// `wake` runs after each input.
	pub fn open(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
		let (sender, inputs) = channel();
		let thread = std::thread::Builder::new().name("nimbus gamepads".into());
		if let Err(e) = thread.spawn(move || read(&sender, wake.as_ref())) {
			nimbus_warn!("Gamepads are not read: {}", e);
		}
		Self { inputs }
	}

	pub fn take(&self) -> Vec<GamepadInput> {
		self.inputs.try_iter().collect()
	}
}

/// Ends when [`Gamepads`] is gone.
fn read(sender: &Sender<GamepadInput>, wake: &dyn Fn()) {
	let mut gilrs = match GilrsBuilder::new().build() {
		Ok(gilrs) | Err(gilrs::Error::NotImplemented(gilrs)) => gilrs,
		Err(e) => return nimbus_warn!("Gamepads are not read: {}", e),
	};
	let mut pad = Pad::default();
	loop {
		let wait = pad.next_at().map(|at| at.saturating_duration_since(Instant::now()));
		let mut inputs = Vec::new();
		if wait.is_none_or(|wait| !wait.is_zero())
			&& let Some(event) = gilrs.next_event_blocking(wait)
		{
			inputs.extend(pad.take(event.event, Instant::now()));
		}
		drain(&mut gilrs, &mut pad, &mut inputs);
		inputs.extend(pad.repeat(Instant::now()));
		if inputs.is_empty() {
			continue;
		}
		for input in inputs {
			if sender.send(input).is_err() {
				return;
			}
		}
		wake();
	}
}

fn drain(gilrs: &mut Gilrs, pad: &mut Pad, inputs: &mut Vec<GamepadInput>) {
	while let Some(event) = gilrs.next_event() {
		inputs.extend(pad.take(event.event, Instant::now()));
	}
}

/// What is held, of all gamepads together.
#[derive(Default)]
struct Pad {
	stick: Vec2<f32>,
	scroll: Vec2<f32>,
	/// The direction that the stick is held in.
	leaning: Option<Direction>,
	/// The direction that repeats, and when it does so next.
	held: Option<(Direction, Instant)>,
	scrolled_at: Option<Instant>,
}

impl Pad {
	fn take(&mut self, event: EventType, now: Instant) -> Option<GamepadInput> {
		match event {
			EventType::ButtonPressed(button, _) => match button {
				Button::South => Some(GamepadInput::Activate),
				Button::East => Some(GamepadInput::Back),
				Button::LeftTrigger => Some(GamepadInput::Next { forward: false }),
				Button::RightTrigger => Some(GamepadInput::Next { forward: true }),
				_ => Some(self.hold(arrow(button)?, now)),
			},
			EventType::ButtonReleased(button, _) => {
				if self.held.is_some_and(|(direction, _)| arrow(button) == Some(direction)) {
					self.held = None;
				}
				None
			}
			EventType::AxisChanged(axis, value, _) => {
				match axis {
					Axis::LeftStickX => self.stick.x = value,
					Axis::LeftStickY => self.stick.y = value,
					Axis::RightStickX => self.scroll.x = value,
					Axis::RightStickY => self.scroll.y = value,
					_ => return None,
				}
				if !matches!(axis, Axis::LeftStickX | Axis::LeftStickY) {
					if !self.is_scrolling() {
						self.scrolled_at = None;
					} else if self.scrolled_at.is_none() {
						self.scrolled_at = Some(now);
					}
					return None;
				}
				self.lean(now)
			}
			EventType::Disconnected => {
				*self = Self::default();
				None
			}
			_ => None,
		}
	}

	fn hold(&mut self, direction: Direction, now: Instant) -> GamepadInput {
		self.held = Some((direction, now + REPEAT_DELAY));
		GamepadInput::Move(direction)
	}

	fn lean(&mut self, now: Instant) -> Option<GamepadInput> {
		let Vec2 { x, y } = self.stick;
		let far = x.abs().max(y.abs());
		if far < if self.leaning.is_some() { RELEASE } else { PRESS } {
			if self.leaning.take().is_some() {
				self.held = None;
			}
			return None;
		}
		// The y axis of a stick goes up.
		let direction = match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
			(true, true, _) => Direction::Right,
			(true, false, _) => Direction::Left,
			(false, _, true) => Direction::Up,
			(false, _, false) => Direction::Down,
		};
		if self.leaning == Some(direction) {
			return None;
		}
		self.leaning = Some(direction);
		Some(self.hold(direction, now))
	}

	fn is_scrolling(&self) -> bool {
		self.scroll.x.abs().max(self.scroll.y.abs()) > DEAD_ZONE
	}

	/// When [`repeat`](Self::repeat) has something to do.
	fn next_at(&self) -> Option<Instant> {
		let scroll = self.scrolled_at.map(|at| at + SCROLL_INTERVAL);
		self.held.map(|(_, at)| at).into_iter().chain(scroll).min()
	}

	fn repeat(&mut self, now: Instant) -> Vec<GamepadInput> {
		let mut inputs = Vec::new();
		if let Some((direction, at)) = &mut self.held
			&& now >= *at
		{
			*at = now + REPEAT_INTERVAL;
			inputs.push(GamepadInput::Move(*direction));
		}
		if let Some(at) = self.scrolled_at.filter(|&at| now >= at + SCROLL_INTERVAL) {
			self.scrolled_at = Some(now);
			let seconds = (now - at).as_secs_f32().min(0.1);
			// Stick up shows what is above, as a wheel does.
			let speed = |value: f32| value.signum() * ((value.abs() - DEAD_ZONE) / (1.0 - DEAD_ZONE)).max(0.0) * SCROLL_SPEED;
			inputs.push(GamepadInput::Scroll(Vec2::new(-speed(self.scroll.x), speed(self.scroll.y)) * seconds));
		}
		inputs
	}
}

fn arrow(button: Button) -> Option<Direction> {
	Some(match button {
		Button::DPadLeft => Direction::Left,
		Button::DPadRight => Direction::Right,
		Button::DPadUp => Direction::Up,
		Button::DPadDown => Direction::Down,
		_ => return None,
	})
}


#[cfg(test)]
mod tests {
	use super::*;

	/// Lets the pad take a stick at `(x, y)`; the codes of the hardware do not matter to it.
	fn lean(pad: &mut Pad, x: f32, y: f32, now: Instant) -> Option<GamepadInput> {
		pad.stick = Vec2::new(x, y);
		pad.lean(now)
	}

	#[test]
	fn a_stick_moves_once_and_then_repeats() {
		let (mut pad, start) = (Pad::default(), Instant::now());
		assert_eq!(lean(&mut pad, 0.5, 0.0, start), None);
		assert_eq!(lean(&mut pad, 0.7, 0.1, start), Some(GamepadInput::Move(Direction::Right)));
		assert_eq!(lean(&mut pad, 0.5, 0.1, start), None);
		assert_eq!(pad.repeat(start + REPEAT_DELAY / 2), []);
		assert_eq!(pad.repeat(start + REPEAT_DELAY), [GamepadInput::Move(Direction::Right)]);
		assert_eq!(pad.next_at(), Some(start + REPEAT_DELAY + REPEAT_INTERVAL));
		assert_eq!(lean(&mut pad, 0.1, 0.9, start), Some(GamepadInput::Move(Direction::Up)));
		assert_eq!(lean(&mut pad, 0.1, 0.1, start), None);
		assert_eq!(pad.next_at(), None);
	}

	#[test]
	fn the_right_stick_scrolls_while_it_is_held() {
		let (mut pad, start) = (Pad::default(), Instant::now());
		pad.scroll.y = -1.0;
		pad.scrolled_at = Some(start);
		let Some(GamepadInput::Scroll(delta)) = pad.repeat(start + Duration::from_millis(50)).pop() else {
			panic!("nothing scrolls");
		};
		assert_eq!(delta.x, 0.0);
		assert!((delta.y + SCROLL_SPEED * 0.05).abs() < 0.1);
	}
}
