// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use crate::id::ObjectID;
use crate::task::{IntoTask, Task};


/// Keyboard modifier state tracked by [`crate::UiTree`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
	pub ctrl: bool,
	pub shift: bool,
	pub alt: bool,
	pub super_key: bool,
}

impl Modifiers {
	/// The key of commands such as copy: Command on macOS, Ctrl elsewhere.
	pub fn command(self) -> bool {
		if nimbus_platform::uses_command_key() {
			self.super_key
		} else {
			self.ctrl
		}
	}

	/// Only the key of commands is held.
	pub fn only_command() -> Self {
		let super_key = nimbus_platform::uses_command_key();
		Self {
			ctrl: !super_key,
			super_key,
			..Self::default()
		}
	}

	/// Whether a key makes a command instead of typing its text. Ctrl and Alt together are AltGr.
	pub fn blocks_text(self) -> bool {
		self.super_key || self.ctrl != self.alt
	}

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
			"super" | "meta" | "cmd" | "lsuper" | "rsuper" => {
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
	pub fn new(modifiers: Modifiers, key: impl AsRef<str>) -> Self {
		Self {
			modifiers,
			key: normalize_key_name(key.as_ref()),
		}
	}

	/// `Ctrl+Shift+S`, `F5`, `Ctrl++`.
	pub fn parse(spec: &str) -> Option<Self> {
		let spec = spec.trim();
		let (prefix, key) = match spec.strip_suffix('+') {
			Some(rest) => (rest, "+"),
			None => spec.rsplit_once('+').unwrap_or(("", spec)),
		};
		let mut modifiers = Modifiers::default();
		for part in prefix.split('+').map(str::trim).filter(|part| !part.is_empty()) {
			if !modifiers.update_from_key_name(part, true) {
				return None;
			}
		}
		let key = key.trim();
		(!key.is_empty() && !Modifiers::default().update_from_key_name(key, true)).then(|| Self::new(modifiers, key))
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

	/// Whether `pressed` triggers this shortcut. Shift only counts for a sign (`Ctrl++`, `?`) when the shortcut names it,
	/// since a keyboard layout may need Shift to type the sign.
	pub fn matches(&self, pressed: &Self) -> bool {
		let mut modifiers = pressed.modifiers;
		let mut chars = self.key.chars();
		let is_sign = matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphanumeric());
		if is_sign && !self.modifiers.shift {
			modifiers.shift = false;
		}
		self.modifiers == modifiers && self.key == pressed.key
	}
}

fn normalize_key_name(key: &str) -> String {
	let trimmed = if key == " " { "space" } else { key.trim() };
	let name = match trimmed.to_ascii_lowercase().as_str() {
		"del" | "delete" => "Delete",
		"ins" | "insert" => "Insert",
		"esc" | "escape" => "Escape",
		"ret" | "enter" | "return" => "Enter",
		"space" => "Space",
		"backspace" => "Backspace",
		"tab" => "Tab",
		"home" => "Home",
		"end" => "End",
		"up" | "arrowup" => "ArrowUp",
		"down" | "arrowdown" => "ArrowDown",
		"left" | "arrowleft" => "ArrowLeft",
		"right" | "arrowright" => "ArrowRight",
		"pgup" | "pageup" => "PageUp",
		"pgdn" | "pagedown" => "PageDown",
		"plus" => "+",
		"minus" => "-",
		// The dotted and the dotless i of a Turkish keyboard are the same shortcut.
		"ı" | "İ" | "i" => "I",
		_ => return trimmed.to_uppercase(),
	};
	name.to_string()
}

type ShortcutHandler = Arc<dyn Fn() -> Task + Send + Sync>;

struct Entry {
	owner: Option<ObjectID>,
	shortcut: Shortcut,
	handler: ShortcutHandler,
}

#[derive(Default)]
pub struct ShortcutRegistry {
	entries: Vec<Entry>,
}

impl ShortcutRegistry {
	pub fn new() -> Self {
		Self::default()
	}

	/// Runs `task` when `shortcut` is pressed. With an `owner`, only while the focus is in that node.
	pub fn register<M, F>(&mut self, owner: Option<ObjectID>, shortcut: Shortcut, task: F)
	where
		F: IntoTask<M> + Clone + Send + Sync + 'static,
	{
		self.entries.retain(|e| e.owner != owner || e.shortcut != shortcut);
		self.entries.push(Entry {
			owner,
			shortcut,
			handler: Arc::new(move || task.clone().into_task()),
		});
	}

	pub fn unregister(&mut self, owner: Option<ObjectID>, shortcut: &Shortcut) -> bool {
		let before = self.entries.len();
		self.entries.retain(|e| e.owner != owner || e.shortcut != *shortcut);
		self.entries.len() != before
	}

	pub fn remove_owner(&mut self, owner: ObjectID) {
		self.entries.retain(|e| e.owner != Some(owner));
	}

	pub fn clear(&mut self) {
		self.entries.clear();
	}

	/// The task of the innermost node of `focus_path`, which goes from the focused node to its root.
	pub fn find(&self, pressed: &Shortcut, focus_path: &[ObjectID]) -> Option<Task> {
		let of_owner = |owner| self.entries.iter().find(|e| e.owner == owner && e.shortcut.matches(pressed));
		focus_path
			.iter()
			.find_map(|&id| of_owner(Some(id)))
			.or_else(|| of_owner(None))
			.map(|e| (e.handler)())
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	fn parse(spec: &str) -> Shortcut {
		Shortcut::parse(spec).unwrap()
	}

	#[test]
	fn parses_what_menus_show() {
		for spec in ["Ctrl+Shift+S", "F5", "Ctrl++", "Alt+ArrowUp", "Delete"] {
			assert_eq!(parse(spec).format(), spec);
		}
		assert_eq!(parse("ctrl + pgup").format(), "Ctrl+PageUp");
		assert!(Shortcut::parse("Ctrl").is_none());
		assert!(Shortcut::parse("").is_none());
		assert!(Shortcut::parse("Strg+S").is_none());
	}

	#[test]
	fn shift_types_signs_but_changes_letters() {
		assert!(parse("Ctrl++").matches(&parse("Ctrl+Shift++")));
		assert!(!parse("Ctrl+S").matches(&parse("Ctrl+Shift+S")));
		assert!(!parse("Ctrl+Shift+S").matches(&parse("Ctrl+S")));
	}

	#[test]
	fn turkish_i() {
		assert!(parse("Ctrl+I").matches(&parse("Ctrl+ı")));
		assert!(parse("Ctrl+Shift+I").matches(&parse("Ctrl+Shift+İ")));
	}
}
