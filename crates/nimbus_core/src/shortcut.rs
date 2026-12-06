// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;


/// Keyboard modifier state tracked by [`crate::UiTree`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
	pub ctrl: bool,
	pub shift: bool,
	pub alt: bool,
	pub super_key: bool,
}

impl Modifiers {
	pub fn update_from_key_name(&mut self, key_name: &str, pressed: bool) -> bool {
		match key_name.to_ascii_lowercase().as_str() {
			"control" | "ctrl" | "lcontrol" | "rcontrol" => {
				self.ctrl = pressed;
				true
			}
			"shift" | "lshift" | "rshift" => {
				self.shift = pressed;
				true
			}
			"alt" | "lalt" | "ralt" => {
				self.alt = pressed;
				true
			}
			"super" | "meta" | "lsuper" | "rsuper" => {
				self.super_key = pressed;
				true
			}
			_ => false,
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
	pub modifiers: Modifiers,
	pub key: String,
}

impl Shortcut {
	pub fn new(modifiers: Modifiers, key: impl Into<String>) -> Self {
		Self {
			modifiers,
			key: normalize_key_name(&key.into()),
		}
	}

	pub fn parse(spec: &str) -> Option<Self> {
		let mut mods = Modifiers::default();
		let mut key: Option<String> = None;

		for raw in spec.split('+') {
			let part = raw.trim();
			if part.is_empty() {
				continue;
			}
			match part.to_ascii_lowercase().as_str() {
				"ctrl" | "control" => mods.ctrl = true,
				"shift" => mods.shift = true,
				"alt" => mods.alt = true,
				"super" | "meta" | "cmd" => mods.super_key = true,
				_ => key = Some(normalize_key_name(part)),
			}
		}

		key.map(|k| Self { modifiers: mods, key: k })
	}

	pub fn format(&self) -> String {
		let mut parts: Vec<&str> = Vec::new();
		if self.modifiers.ctrl {
			parts.push("Ctrl");
		}
		if self.modifiers.shift {
			parts.push("Shift");
		}
		if self.modifiers.alt {
			parts.push("Alt");
		}
		if self.modifiers.super_key {
			parts.push("Super");
		}
		parts.push(&self.key);
		parts.join("+")
	}
}

fn normalize_key_name(key: &str) -> String {
	let trimmed = key.trim();
	match trimmed.to_ascii_lowercase().as_str() {
		"del" | "delete" => "Delete".to_string(),
		"esc" | "escape" => "Escape".to_string(),
		"ret" | "enter" | "return" => "Enter".to_string(),
		"space" | " " => "Space".to_string(),
		"backspace" => "Backspace".to_string(),
		"tab" => "Tab".to_string(),
		_ if trimmed.len() == 1 => trimmed.to_ascii_uppercase(),
		_ => trimmed.to_string(),
	}
}

type ShortcutHandler = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct ShortcutRegistry {
	entries: Vec<(Shortcut, ShortcutHandler)>,
}

impl ShortcutRegistry {
	pub fn new() -> Self {
		Self { entries: Vec::new() }
	}

	pub fn register(&mut self, shortcut: Shortcut, handler: impl Fn() + Send + Sync + 'static) {
		let cb: ShortcutHandler = Arc::new(handler);
		if let Some(existing) = self.entries.iter_mut().find(|(s, _)| *s == shortcut) {
			existing.1 = cb;
		} else {
			self.entries.push((shortcut, cb));
		}
	}

	pub fn register_str(&mut self, spec: &str, handler: impl Fn() + Send + Sync + 'static) -> bool {
		if let Some(sc) = Shortcut::parse(spec) {
			self.register(sc, handler);
			true
		} else {
			false
		}
	}

	pub fn unregister(&mut self, shortcut: &Shortcut) -> bool {
		let before = self.entries.len();
		self.entries.retain(|(s, _)| s != shortcut);
		self.entries.len() != before
	}

	pub fn clear(&mut self) {
		self.entries.clear();
	}

	pub fn match_handler(&self, modifiers: Modifiers, key_name: &str) -> Option<ShortcutHandler> {
		let norm = normalize_key_name(key_name);
		self.entries
			.iter()
			.find(|(s, _)| s.modifiers == modifiers && s.key.eq_ignore_ascii_case(&norm))
			.map(|(_, h)| Arc::clone(h))
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::atomic::{AtomicUsize, Ordering};

	#[test]
	fn parses_and_dispatches_shortcuts() {
		let hits = Arc::new(AtomicUsize::new(0));
		let mut reg = ShortcutRegistry::new();
		let h = Arc::clone(&hits);
		assert!(reg.register_str("Ctrl+Shift+S", move || {
			h.fetch_add(1, Ordering::SeqCst);
		}));

		let mods = Modifiers {
			ctrl: true,
			shift: true,
			..Default::default()
		};
		let cb = reg.match_handler(mods, "s").expect("should match");
		cb();
		assert_eq!(hits.load(Ordering::SeqCst), 1);
		assert!(reg.match_handler(Modifiers::default(), "s").is_none());
	}
}
