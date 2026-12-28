// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Texts in the language of the user. See `docs/i18n.md`.

#[cfg(feature = "fluent")]
mod texts;

#[cfg(feature = "fluent")]
pub use global::*;


/// What a translation shows for `{ $name }`.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
	Text(String),
	/// It also picks the plural form.
	Number(f64),
}

impl From<&str> for Value {
	fn from(text: &str) -> Self {
		Self::Text(text.into())
	}
}

impl From<String> for Value {
	fn from(text: String) -> Self {
		Self::Text(text)
	}
}

impl From<&String> for Value {
	fn from(text: &String) -> Self {
		Self::Text(text.clone())
	}
}

macro_rules! numbers {
	($($kind:ty),*) => {$(
		impl From<$kind> for Value {
			fn from(number: $kind) -> Self {
				Self::Number(number as f64)
			}
		}
	)*};
}

numbers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64);

/// The text with this key, such as `tr!("save")` or `tr!("files", count = 3)`.
#[macro_export]
macro_rules! tr {
	($key:expr $(, $name:ident = $value:expr)* $(,)?) => {
		$crate::tr_with($key, &[$((stringify!($name), $crate::Value::from($value))),*])
	};
}

/// The text with this key in the language of the user, or else in the first language that was added. A key that has no text
/// is its own. `key.name` is the attribute `name` of a message.
pub fn tr(key: &str) -> String {
	tr_with(key, &[])
}

/// Like [`tr`](fn@tr), with what the text shows. The macro [`tr!`](macro@tr) is shorter.
pub fn tr_with(key: &str, values: &[(&str, Value)]) -> String {
	#[cfg(feature = "fluent")]
	return global::read(|texts| texts.get(key, values)).unwrap_or_else(|| {
		global::warn_once(key);
		key.to_string()
	});
	#[cfg(not(feature = "fluent"))]
	{
		let _ = values;
		static WARNED: std::sync::Once = std::sync::Once::new();
		WARNED.call_once(|| nimbus_except::nimbus_warn!("Texts are only translated with the cargo feature `i18n`"));
		key.to_string()
	}
}

/// A text of the widgets themselves. An application changes it with a text of its own for `key`.
pub fn own(key: &str, english: &str) -> String {
	#[cfg(feature = "fluent")]
	return global::read(|texts| texts.own(key)).unwrap_or_else(|| english.to_string());
	#[cfg(not(feature = "fluent"))]
	{
		let _ = key;
		english.to_string()
	}
}

/// Changes whenever texts do.
pub fn revision() -> u64 {
	#[cfg(feature = "fluent")]
	return global::read(|texts| texts.revision());
	#[cfg(not(feature = "fluent"))]
	0
}


/// The texts of the application.
#[cfg(feature = "fluent")]
mod global {
	use std::collections::HashSet;
	use std::sync::{LazyLock, Mutex, PoisonError, RwLock};

	use nimbus_except::nimbus_warn;

	use crate::texts::Texts;

	type Waker = Box<dyn Fn() + Send + Sync>;

	static TEXTS: LazyLock<RwLock<Texts>> = LazyLock::new(RwLock::default);
	static WAKER: Mutex<Option<Waker>> = Mutex::new(None);
	static MISSING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

	#[derive(Clone, Debug, Default, PartialEq, Eq)]
	pub enum Language {
		/// What the user chose in the system.
		#[default]
		System,
		/// Such as `tr` or `pt-BR`.
		Tag(String),
	}

	impl From<&str> for Language {
		fn from(tag: &str) -> Self {
			Self::Tag(tag.into())
		}
	}

	impl From<String> for Language {
		fn from(tag: String) -> Self {
			Self::Tag(tag)
		}
	}

	pub(crate) fn read<R>(f: impl FnOnce(&Texts) -> R) -> R {
		f(&TEXTS.read().unwrap_or_else(PoisonError::into_inner))
	}

	fn write<R>(f: impl FnOnce(&mut Texts) -> R) -> R {
		let result = f(&mut TEXTS.write().unwrap_or_else(PoisonError::into_inner));
		if let Some(wake) = &*WAKER.lock().unwrap_or_else(PoisonError::into_inner) {
			wake();
		}
		result
	}

	pub(crate) fn warn_once(key: &str) {
		if MISSING.lock().unwrap_or_else(PoisonError::into_inner).insert(key.to_string()) {
			nimbus_warn!("There is no text for '{key}'");
		}
	}

	/// Adds the texts of a language, in the format of Fluent. The first language is the one for keys that another does not
	/// have. A language can be added in several parts, and a later text wins.
	pub fn add_language(tag: &str, source: &str) -> Result<(), String> {
		write(|texts| texts.add(tag, source))
	}

	/// From any thread and at any time: windows that are open change with the next frame.
	pub fn set_language(language: impl Into<Language>) -> Result<(), String> {
		let language = language.into();
		write(|texts| texts.set(language))
	}

	/// The language that is shown, such as `tr`.
	pub fn language() -> String {
		read(Texts::language)
	}

	/// The languages that were added, for a list to choose from.
	pub fn languages() -> Vec<String> {
		read(Texts::languages)
	}

	/// Looks for the language of the system again, which may have changed.
	#[doc(hidden)]
	pub fn check_system() {
		if read(Texts::is_outdated) {
			write(Texts::choose);
		}
	}

	#[doc(hidden)]
	pub fn set_waker(waker: impl Fn() + Send + Sync + 'static) {
		*WAKER.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(waker));
	}
}
