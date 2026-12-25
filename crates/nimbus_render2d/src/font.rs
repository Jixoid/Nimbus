// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

use std::borrow::Cow;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

pub static DEFAULT_FONT_BYTES: &[u8] = include_bytes!("../res/DejaVuSans.ttf");
static MONO_FONT_BYTES: &[u8] = include_bytes!("../res/JetBrainsMono-Regular.ttf");
static DEFAULT_FONT: OnceLock<FontFace> = OnceLock::new();
static MONO_FONT: OnceLock<FontId> = OnceLock::new();
static FONTS: RwLock<Vec<(String, &'static FontFace)>> = RwLock::new(Vec::new());


#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u32);

impl FontId {
	pub const DEFAULT: Self = Self(0);
}


#[derive(Clone)]
pub struct FontFace {
	pub(crate) inner: Arc<fontdue::Font>,
}

impl FontFace {
	pub fn new(font: fontdue::Font) -> Self {
		Self { inner: Arc::new(font) }
	}

	pub fn from_bytes(bytes: &[u8]) -> Result<Self, &'static str> {
		let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())?;
		Ok(Self { inner: Arc::new(font) })
	}

	pub fn measure_text(&self, text: &str, size_px: f32) -> (f32, f32) {
		let mut width = 0.0f32;
		let line_height = self
			.inner
			.horizontal_line_metrics(size_px)
			.map(|m| m.new_line_size)
			.unwrap_or(size_px * 1.2);

		for ch in text.chars() {
			if ch == '\n' {
				continue;
			}

			let metrics = self.inner.metrics(ch, size_px);
			width += metrics.advance_width;
		}

		(width, line_height)
	}

	pub fn raw(&self) -> &fontdue::Font {
		&self.inner
	}
}


/// The fonts of the program. A [`FontId`] names the same one in every window.
pub struct FontManager;

impl FontManager {
	pub fn default_font() -> &'static FontFace {
		DEFAULT_FONT.get_or_init(|| FontFace::from_bytes(DEFAULT_FONT_BYTES).expect("Failed to parse embedded default font"))
	}

	/// The embedded font for code, where every character is as wide as the others (JetBrains Mono).
	pub fn mono() -> FontId {
		*MONO_FONT.get_or_init(|| Self::load_from_bytes("mono", MONO_FONT_BYTES).expect("Failed to parse embedded mono font"))
	}

	/// Registered fonts live as long as the program.
	pub fn register(name: impl Into<String>, face: FontFace) -> FontId {
		let mut fonts = FONTS.write().unwrap_or_else(PoisonError::into_inner);
		fonts.push((name.into(), Box::leak(Box::new(face))));
		FontId(fonts.len() as u32)
	}

	pub fn load_from_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<FontId, &'static str> {
		Ok(Self::register(name, FontFace::from_bytes(bytes)?))
	}

	/// The font registered last under `name`.
	pub fn find(name: &str) -> Option<FontId> {
		let fonts = FONTS.read().unwrap_or_else(PoisonError::into_inner);
		fonts.iter().rposition(|(n, _)| n == name).map(|i| FontId(i as u32 + 1))
	}

	pub fn face(id: FontId) -> Option<&'static FontFace> {
		let index = (id.0 as usize).checked_sub(1);
		let Some(index) = index else {
			return Some(Self::default_font());
		};
		let fonts = FONTS.read().unwrap_or_else(PoisonError::into_inner);
		fonts.get(index).map(|&(_, face)| face)
	}
}


#[derive(Clone, Copy)]
pub struct Font<'a> {
	id: FontId,
	fface: &'a FontFace,
	size: f32,
}

impl Font<'static> {
	/// The font `id`, or the default one.
	pub fn of(id: Option<FontId>, size: f32) -> Self {
		id.and_then(|id| Some(Self::with_id(id, FontManager::face(id)?, size)))
			.unwrap_or_else(|| Self::new(FontManager::default_font(), size))
	}
}

impl<'a> Font<'a> {
	pub fn new(fface: &'a FontFace, size: f32) -> Font<'a> {
		Self {
			id: FontId::DEFAULT,
			fface,
			size,
		}
	}

	pub fn with_id(id: FontId, fface: &'a FontFace, size: f32) -> Font<'a> {
		Self { id, fface, size }
	}

	pub fn id(&self) -> FontId {
		self.id
	}

	pub fn face(&self) -> &'a FontFace {
		self.fface
	}

	pub fn size(&self) -> f32 {
		self.size
	}

	pub fn measure_text(&self, text: &str) -> (f32, f32) {
		self.fface.measure_text(text, self.size)
	}

	/// `text`, or as much of its start as fits into `width` with an ellipsis after it.
	pub fn fit<'t>(&self, text: &'t str, width: f32) -> Cow<'t, str> {
		// A width that went through a layout may have lost a little.
		if self.measure_text(text).0 <= width + 0.5 {
			return Cow::Borrowed(text);
		}
		let ellipsis = if self.fface.inner.lookup_glyph_index('…') == 0 {
			"..."
		} else {
			"…"
		};
		let mut left = width - self.measure_text(ellipsis).0;
		let end = text.char_indices().find(|&(_, ch)| {
			left -= self.fface.inner.metrics(ch, self.size).advance_width;
			left < 0.0
		});
		let kept = &text[..end.map_or(text.len(), |(at, _)| at)];
		Cow::Owned(format!("{}{ellipsis}", kept.trim_end()))
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_registered_font_measures_and_is_found() {
		let id = FontManager::load_from_bytes("test", DEFAULT_FONT_BYTES).unwrap();
		assert_ne!(id, FontId::DEFAULT);
		assert_eq!(FontManager::find("test"), Some(id));
		assert_eq!(FontManager::find("none"), None);
		assert_eq!(Font::of(Some(id), 14.0).id(), id);
		assert_eq!(Font::of(Some(FontId(999)), 14.0).id(), FontId::DEFAULT);
	}

	#[test]
	fn every_character_of_the_mono_font_is_as_wide() {
		let font = Font::of(Some(FontManager::mono()), 14.0);
		let width = font.measure_text("i").0;
		assert!("mW0ğşİ{→".chars().all(|c| (font.measure_text(&c.to_string()).0 - width).abs() < 0.01));
	}

	#[test]
	fn long_texts_end_with_an_ellipsis() {
		let font = Font::of(None, 14.0);
		let text = "a long name of a file.png";
		let (full, _) = font.measure_text(text);
		assert_eq!(font.fit(text, full), text);
		let half = font.fit(text, full * 0.5);
		assert!(half.ends_with('…') && text.starts_with(half.trim_end_matches('…')), "{half}");
		assert!(font.measure_text(&half).0 <= full * 0.5);
		assert_eq!(font.fit(text, 0.0), "…");
	}
}
