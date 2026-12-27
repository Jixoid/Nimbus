// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Mutex;

use nimbus_math::Insets;


/// What the system draws over the window, in physical pixels. Always zero on desktops.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SystemInsets {
	/// System bars and the cutout of the camera.
	pub bars: Insets,
	/// Height of the soft keyboard, from the bottom of the window.
	pub keyboard: f32,
	/// Radii of the screen's round corners: top left, top right, bottom right and bottom left. Zero for those that the
	/// screen does not have or that lie outside the window.
	pub corners: [f32; 4],
}

impl SystemInsets {
	pub fn total(&self) -> Insets {
		Insets {
			bottom: self.bars.bottom.max(self.keyboard),
			..self.bars
		}
	}
}

static CURRENT: Mutex<SystemInsets> = Mutex::new(SystemInsets {
	bars: Insets::ZERO,
	keyboard: 0.0,
	corners: [0.0; 4],
});

pub fn system_insets() -> SystemInsets {
	*CURRENT.lock().unwrap()
}

#[cfg(target_os = "android")]
pub(crate) fn set_system_insets(insets: SystemInsets) {
	*CURRENT.lock().unwrap() = insets;
	crate::ime::wake_event_loop();
}

/// Whether the icons in the system bars are dark, for a light window.
pub fn set_dark_bar_icons(dark: bool) {
	#[cfg(target_os = "android")]
	crate::dialog::android::set_dark_bar_icons(dark);
	#[cfg(not(target_os = "android"))]
	let _ = dark;
}
