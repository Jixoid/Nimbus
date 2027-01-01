// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod animation;
pub mod awake;
pub mod back;
pub mod clipboard;
pub mod dialog;
pub mod display;
pub mod haptics;
pub mod ime;
pub mod insets;
pub mod location;
pub mod media;
pub mod notification;
pub mod permissions;
pub mod text_panel;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use animation::*;
pub use awake::*;
pub use back::*;
pub use clipboard::*;
pub use dialog::*;
pub use display::*;
pub use haptics::*;
pub use ime::*;
pub use insets::*;
pub use location::*;
pub use media::*;
pub use notification::*;
pub use permissions::*;
pub use text_panel::*;


/// Whether commands such as copy use the Command key: on macOS, and in browsers on devices from Apple.
pub fn uses_command_key() -> bool {
	#[cfg(target_arch = "wasm32")]
	return web::is_apple();
	#[cfg(not(target_arch = "wasm32"))]
	cfg!(target_os = "macos")
}

/// Shows a web page in the browser of the user. `false` if there is none.
pub fn open_url(url: &str) -> bool {
	// Anything else could start a program.
	if !(url.starts_with("https://") || url.starts_with("http://")) {
		return false;
	}
	#[cfg(target_os = "android")]
	return dialog::android::open_url(url);
	#[cfg(target_arch = "wasm32")]
	return web::open_url(url);
	#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
	{
		let program = if cfg!(target_os = "macos") {
			"open"
		} else if cfg!(target_os = "windows") {
			"explorer"
		} else {
			"xdg-open"
		};
		std::process::Command::new(program).arg(url).spawn().is_ok_and(|mut child| {
			// Nobody else would wait for it to end.
			std::thread::spawn(move || child.wait());
			true
		})
	}
}

/// Runs this after some time, on a thread of its own where there are threads. A browser has none and would freeze while it
/// sleeps.
pub fn run_later(delay: std::time::Duration, f: impl FnOnce() + Send + 'static) {
	#[cfg(target_arch = "wasm32")]
	web::run_later(delay, f);
	#[cfg(not(target_arch = "wasm32"))]
	std::thread::spawn(move || {
		std::thread::sleep(delay);
		f();
	});
}
