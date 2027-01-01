// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


/// What a short vibration is for. The system chooses how it feels, and whether the user wants any.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Haptic {
	/// A value passes by, such as in a wheel.
	Tick,
	/// Something snaps into place or is turned on.
	Click,
	/// A finger was held down long enough.
	Hold,
}

/// Vibrates shortly. Does nothing where there is no such thing.
pub fn play_haptic(haptic: Haptic) {
	#[cfg(target_os = "android")]
	crate::dialog::android::play_haptic(haptic as i32);
	#[cfg(not(target_os = "android"))]
	let _ = haptic;
}
