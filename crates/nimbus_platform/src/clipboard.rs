// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


/// The text clipboard. A `system` clipboard falls back to text kept in the process where the platform has none.
/// A browser shows what others copied only once the user pastes it.
#[derive(Default)]
pub struct Clipboard {
	system: bool,
	text: Option<String>,
	#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
	handle: Option<arboard::Clipboard>,
}

impl Clipboard {
	pub fn local() -> Self {
		Self::default()
	}

	pub fn system() -> Self {
		Self {
			system: true,
			..Self::default()
		}
	}

	pub fn text(&mut self) -> Option<String> {
		#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
		if let Some(handle) = self.handle() {
			match handle.get_text() {
				Ok(text) => return Some(text),
				Err(arboard::Error::ContentNotAvailable) => return None,
				Err(_) => {}
			}
		}
		#[cfg(target_os = "android")]
		if self.system {
			return crate::dialog::android::clipboard_text();
		}
		#[cfg(target_arch = "wasm32")]
		if self.system {
			return crate::web::clipboard_text();
		}
		self.text.clone()
	}

	pub fn set_text(&mut self, text: impl Into<String>) {
		let text = text.into();
		#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
		if let Some(handle) = self.handle() {
			let _ = handle.set_text(text.clone());
		}
		#[cfg(target_os = "android")]
		if self.system {
			return crate::dialog::android::set_clipboard_text(&text);
		}
		#[cfg(target_arch = "wasm32")]
		if self.system {
			return crate::web::set_clipboard_text(text);
		}
		self.text = Some(text);
	}

	#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
	fn handle(&mut self) -> Option<&mut arboard::Clipboard> {
		if self.system && self.handle.is_none() {
			self.handle = arboard::Clipboard::new().ok();
			self.system = self.handle.is_some();
		}
		self.handle.as_mut()
	}
}
