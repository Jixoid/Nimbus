// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


/// The commands that a phone offers beside selected text.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextAction {
	Cut,
	Copy,
	Paste,
	SelectAll,
}

/// The panel of the system with the commands for text. Android names the items and leaves "Paste" out of it while there is
/// nothing to paste.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TextPanel {
	/// What the panel must not cover, in pixels: left, top, right, bottom.
	pub area: [i32; 4],
	pub can_cut: bool,
	pub can_copy: bool,
	pub can_paste: bool,
	pub can_select_all: bool,
}

/// Shows the panel, moves it, or takes it away. What is chosen arrives as [`crate::ime::ImeEvent::TextPanel`].
pub fn set_text_panel(panel: Option<TextPanel>) {
	#[cfg(target_os = "android")]
	crate::dialog::android::set_text_panel(panel);
	#[cfg(not(target_os = "android"))]
	let _ = panel;
}

/// The short buzz that tells a finger that it was held long enough.
pub fn vibrate_for_hold() {
	#[cfg(target_os = "android")]
	crate::haptics::play_haptic(crate::haptics::Haptic::Hold);
}
