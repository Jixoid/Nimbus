// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::time::Duration;

use nimbus_math::{Rect, Vec2};
use nimbus_platform::ime::PenGestureKind;


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PenTool {
	#[default]
	Pen,
	/// The other end of some pens.
	Eraser,
}

/// The buttons at the side of the pen that are held.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PenButtons {
	/// Also acts as the right mouse button.
	pub primary: bool,
	pub secondary: bool,
}

/// A pen on or near the screen.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Pen {
	pub tool: PenTool,
	/// Whether the tip is on the screen. With the button held this is no press of the left mouse button.
	pub is_touching: bool,
	/// From 0 to 1.
	pub pressure: f32,
	/// Where the pen leans to, away from its tip. The length is the angle in radians: 0 is upright, Pi/2 is flat.
	pub tilt: Vec2<f32>,
	/// How far the tip is from the screen, in units of the device. 0 is touching.
	pub distance: f32,
	pub buttons: PenButtons,
}

/// The pen did something to written text, instead of writing. Areas of a single place are empty.
#[derive(Clone, Debug, PartialEq)]
pub struct PenGesture {
	pub kind: PenGestureKind,
	/// Where the text starts.
	pub from: Rect<f32>,
	/// Where it ends; the same as `from` for one area.
	pub to: Rect<f32>,
	pub by_word: bool,
	/// The text to insert. For the others, what the lines mean when there is no text under them.
	pub text: String,
}

impl PenGesture {
	/// The points where the text starts and ends.
	pub fn ends(&self) -> [Vec2<f32>; 2] {
		[Vec2::new(self.from.min.x, self.from.center().y), Vec2::new(self.to.max.x, self.to.center().y)]
	}
}

/// Where a pen was at one moment.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PenSample {
	pub position: Vec2<f32>,
	pub pressure: f32,
	pub tilt: Vec2<f32>,
	/// Only useful for differences.
	pub time: Duration,
}

impl PenSample {
	pub(crate) fn new(sample: &winit::event::PenSample, scale: f32) -> Self {
		let (sin, cos) = sample.orientation.sin_cos();
		Self {
			position: Vec2::new(sample.location.x as f32 / scale, sample.location.y as f32 / scale),
			pressure: sample.pressure.clamp(0.0, 1.0),
			tilt: Vec2::new(-sin, cos) * sample.tilt,
			time: sample.time,
		}
	}
}
