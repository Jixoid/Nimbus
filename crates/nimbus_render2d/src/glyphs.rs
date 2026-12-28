// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! From a text to glyphs. A character that the font has is a glyph beside the last one. The others come from a font of the
//! system, and scripts whose letters depend on each other, such as Devanagari and Thai, are shaped. All of it goes from
//! left to right.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use nimbus_except::nimbus_verb;
use swash::scale::{Render, ScaleContext, Source as Outlines};
use swash::shape::{Direction, ShapeContext};
use swash::text::{Codepoint, Script};
use swash::zeno::Format;
use swash::{CacheKey, FontRef};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::FontFace;


/// Variable fonts may start out thin.
const WEIGHT: (&str, f32) = ("wght", 400.0);

static FALLBACKS: RwLock<Fallbacks> = RwLock::new(Fallbacks { faces: Vec::new(), found: None });

struct Fallbacks {
	faces: Vec<OutlineFace>,
	/// The face of each character that was looked up, or `None` if there is none.
	found: Option<HashMap<char, Option<u16>>>,
}

/// The bytes of a font, read as they are needed.
#[derive(Copy, Clone)]
pub(crate) struct OutlineFace {
	data: &'static [u8],
	offset: u32,
	key: CacheKey,
}

/// What draws a glyph.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Origin {
	/// A character of the font.
	Char(char),
	/// A glyph of the font by its number.
	Own(u16),
	/// A glyph of a fallback font.
	Fallback(u16, u16),
}

/// A glyph and where it is, from the start of the text on the base line. `y` goes up.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Glyph {
	pub origin: Origin,
	pub x: f32,
	pub y: f32,
}

/// The pixels of a glyph, from the top left; `x` and `y` are the bottom left corner. `y` goes up.
pub(crate) struct Bitmap {
	pub width: u32,
	pub height: u32,
	pub x: i32,
	pub y: i32,
	pub pixels: Vec<u8>,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum FaceOf {
	Own,
	Fallback(u16),
}

impl OutlineFace {
	/// `data` has to live as long as the program.
	pub fn new(data: &'static [u8], index: usize) -> Option<Self> {
		let font = FontRef::from_index(data, index)?;
		Some(Self {
			data,
			offset: font.offset,
			key: font.key,
		})
	}

	fn font(&self) -> FontRef<'static> {
		FontRef {
			data: self.data,
			offset: self.offset,
			key: self.key,
		}
	}

	fn has(&self, ch: char) -> bool {
		self.font().charmap().map(ch) != 0
	}

	/// Whether it has the character as an outline. The bitmaps of colorful emojis cannot be drawn.
	#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
	fn draws(&self, ch: char) -> bool {
		let id = self.font().charmap().map(ch);
		id != 0 && self.rasterize(id, 32.0).is_some_and(|bitmap| bitmap.width > 0)
	}

	fn rasterize(&self, id: u16, size: f32) -> Option<Bitmap> {
		thread_local!(static CONTEXT: RefCell<ScaleContext> = RefCell::default());
		CONTEXT.with_borrow_mut(|context| {
			let mut scaler = context.builder(self.font()).size(size).hint(false).variations([WEIGHT]).build();
			let image = Render::new(&[Outlines::Outline]).format(Format::Alpha).render(&mut scaler, id)?;
			let place = image.placement;
			Some(Bitmap {
				width: place.width,
				height: place.height,
				x: place.left,
				y: place.top - place.height as i32,
				pixels: image.data,
			})
		})
	}

	/// Gives each glyph with its place, and returns how wide the text is.
	fn shape(&self, text: &str, script: Script, size: f32, mut each: impl FnMut(u16, f32, f32)) -> f32 {
		thread_local!(static CONTEXT: RefCell<ShapeContext> = RefCell::default());
		CONTEXT.with_borrow_mut(|context| {
			let mut shaper = context
				.builder(self.font())
				.script(script)
				.direction(Direction::LeftToRight)
				.size(size)
				.variations([WEIGHT])
				.build();
			shaper.add_str(text);
			let mut pen = 0.0;
			shaper.shape_with(|cluster| {
				for glyph in cluster.glyphs {
					each(glyph.id, pen + glyph.x, glyph.y);
					pen += glyph.advance;
				}
			});
			pen
		})
	}
}

/// Gives each glyph of one line, and returns how wide it is.
pub(crate) fn glyphs(face: &FontFace, text: &str, size: f32, mut each: impl FnMut(Glyph)) -> f32 {
	let mut pen = 0.0;
	if is_plain(face, text) {
		for ch in text.chars() {
			each(Glyph { origin: Origin::Char(ch), x: pen, y: 0.0 });
			pen += face.inner.metrics(ch, size).advance_width;
		}
		return pen;
	}

	let mut run: Option<(FaceOf, Script, usize)> = None;
	let flush = |run: Option<(FaceOf, Script, usize)>, end: usize, pen: &mut f32, each: &mut dyn FnMut(Glyph)| {
		let Some((of, script, start)) = run else { return };
		let outlines = match of {
			FaceOf::Own => face.outlines,
			FaceOf::Fallback(index) => fallback(index),
		};
		let Some(outlines) = outlines else { return };
		let from = *pen;
		*pen += outlines.shape(&text[start..end], script, size, |id, x, y| {
			let origin = match of {
				FaceOf::Own => Origin::Own(id),
				FaceOf::Fallback(index) => Origin::Fallback(index, id),
			};
			each(Glyph { origin, x: from + x, y });
		});
	};
	for (at, unit) in text.grapheme_indices(true) {
		let Some((of, script)) = shaped_by(face, unit) else {
			flush(run.take(), at, &mut pen, &mut each);
			for ch in unit.chars() {
				each(Glyph { origin: Origin::Char(ch), x: pen, y: 0.0 });
				pen += face.inner.metrics(ch, size).advance_width;
			}
			continue;
		};
		if run.is_none_or(|(o, s, _)| (o, s) != (of, script)) {
			flush(run.take(), at, &mut pen, &mut each);
			run = Some((of, script, at));
		}
	}
	flush(run, text.len(), &mut pen, &mut each);
	pen
}

/// Whether every character is a glyph of the font beside the last one, so that widths can be added up.
pub(crate) fn is_plain(face: &FontFace, text: &str) -> bool {
	text.chars().all(|ch| ch < '\u{300}') || text.graphemes(true).all(|unit| shaped_by(face, unit).is_none())
}

/// The face and the script to shape a character and its marks with, or `None` if they are drawn one by one.
fn shaped_by(face: &FontFace, unit: &str) -> Option<(FaceOf, Script)> {
	let first = unit.chars().next()?;
	if first < '\u{300}' && first.len_utf8() == unit.len() {
		return None;
	}
	let mut visible = unit.chars().filter(|&ch| !is_invisible(ch));
	let is_covered = visible.clone().all(|ch| face.inner.lookup_glyph_index(ch) != 0);
	let script = first.script();
	// From right to left, joined letters would be in the wrong order.
	let is_joined = script.is_joined();
	let is_complex = !is_joined && (script.is_complex() || visible.clone().count() > 1);
	let script = if is_joined { Script::Latin } else { script };
	match (is_covered, is_complex) {
		(true, true) => face.outlines.map(|_| (FaceOf::Own, script)),
		(true, false) => None,
		(false, _) => visible.find_map(find_fallback).map(|index| (FaceOf::Fallback(index), script)),
	}
}

fn is_invisible(ch: char) -> bool {
	ch.is_control() || ch.is_whitespace() || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}')
}

pub(crate) fn rasterize(face: &FontFace, origin: Origin, size: f32) -> Option<Bitmap> {
	match origin {
		Origin::Char(ch) => {
			let (metrics, pixels) = face.inner.rasterize(ch, size);
			Some(Bitmap {
				width: metrics.width as u32,
				height: metrics.height as u32,
				x: metrics.xmin,
				y: metrics.ymin,
				pixels,
			})
		}
		Origin::Own(id) => face.outlines?.rasterize(id, size),
		Origin::Fallback(index, id) => fallback(index)?.rasterize(id, size),
	}
}

fn fallback(index: u16) -> Option<OutlineFace> {
	FALLBACKS.read().unwrap_or_else(PoisonError::into_inner).faces.get(index as usize).copied()
}

pub(crate) fn add_fallback(face: OutlineFace) {
	let mut all = FALLBACKS.write().unwrap_or_else(PoisonError::into_inner);
	all.faces.push(face);
	// What had no font may have one now.
	all.found = None;
}

fn find_fallback(ch: char) -> Option<u16> {
	let known = FALLBACKS.read().unwrap_or_else(PoisonError::into_inner);
	if let Some(&found) = known.found.as_ref().and_then(|found| found.get(&ch)) {
		return found;
	}
	drop(known);
	let mut all = FALLBACKS.write().unwrap_or_else(PoisonError::into_inner);
	let mut found = all.faces.iter().position(|face| face.has(ch));
	if found.is_none()
		&& let Some(face) = system::find(ch)
	{
		found = Some(all.faces.len());
		all.faces.push(face);
	}
	if found.is_none() {
		nimbus_verb!("No font has the character U+{:04X}", ch as u32);
	}
	let found = found.map(|index| index as u16);
	all.found.get_or_insert_default().insert(ch, found);
	found
}

/// The end of the character and its marks that start at `position`.
pub fn next_boundary(text: &str, position: usize) -> usize {
	let mut cursor = GraphemeCursor::new(position, text.len(), true);
	cursor.next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
}

/// The start of the character and its marks that end at `position`.
pub fn previous_boundary(text: &str, position: usize) -> usize {
	let mut cursor = GraphemeCursor::new(position, text.len(), true);
	cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
}


/// The fonts of the system.
mod system {
	use super::OutlineFace;

	#[cfg(target_os = "linux")]
	pub fn find(ch: char) -> Option<OutlineFace> {
		let wanted = format!("sans-serif:weight=80:slant=0:color=false:charset={:x}", ch as u32);
		let output = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", &wanted]).output().ok()?;
		let answer = String::from_utf8(output.stdout).ok()?;
		let (path, index) = answer.split_once('\n')?;
		// The upper half is an instance of a variable font.
		let index = index.trim().parse::<u32>().ok()? & 0xFFFF;
		load(path.as_ref(), index as usize).filter(|face| face.draws(ch))
	}

	#[cfg(any(target_os = "android", target_os = "windows"))]
	pub fn find(ch: char) -> Option<OutlineFace> {
		files().iter().filter_map(|path| load(path, 0)).find(|face| face.draws(ch))
	}

	#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "windows")))]
	pub fn find(_ch: char) -> Option<OutlineFace> {
		None
	}

	#[cfg(target_os = "windows")]
	fn files() -> &'static [std::path::PathBuf] {
		const NAMES: [&str; 14] = [
			"segoeui.ttf", "YuGothR.ttc", "meiryo.ttc", "msyh.ttc", "msjh.ttc", "malgun.ttf", "Nirmala.ttc", "Nirmala.ttf", "LeelawUI.ttf",
			"mmrtext.ttf", "ebrima.ttf", "gadugi.ttf", "himalaya.ttf", "seguisym.ttf",
		];
		static FILES: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
		FILES.get_or_init(|| {
			let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
			let folder = std::path::Path::new(&windows).join("Fonts");
			NAMES.iter().map(|name| folder.join(name)).filter(|path| path.exists()).collect()
		})
	}

	#[cfg(target_os = "android")]
	fn files() -> &'static [std::path::PathBuf] {
		static FILES: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
		FILES.get_or_init(|| {
			let mut files: Vec<_> = std::fs::read_dir("/system/fonts")
				.map(|folder| folder.flatten().map(|entry| entry.path()).collect())
				.unwrap_or_default();
			// Those for reading on screens first, and in their usual weight.
			files.sort_by_cached_key(|path| {
				let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
				let is_other = ["Bold", "Medium", "Light", "Thin", "Black", "Italic", "Serif", "Mono"].iter().any(|word| name.contains(word));
				(is_other, !name.starts_with("NotoSans"), name)
			});
			files
		})
	}

	#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
	fn load(path: &std::path::Path, index: usize) -> Option<OutlineFace> {
		use std::collections::HashMap;
		use std::path::PathBuf;
		use std::sync::{LazyLock, Mutex};

		type Faces = HashMap<(PathBuf, usize), Option<OutlineFace>>;
		/// Mapped files stay for as long as the program, so each is only mapped once.
		static LOADED: LazyLock<Mutex<Faces>> = LazyLock::new(Mutex::default);
		*LOADED.lock().unwrap().entry((path.to_path_buf(), index)).or_insert_with(|| {
			let file = std::fs::File::open(path).ok()?;
			// SAFETY: the fonts of the system are replaced by new files, and not written over.
			let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
			OutlineFace::new(Box::leak(Box::new(map)), index)
		})
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use crate::FontManager;

	fn origins(text: &str) -> Vec<Origin> {
		let mut all = Vec::new();
		glyphs(FontManager::default_font(), text, 20.0, |glyph| all.push(glyph.origin));
		all
	}

	#[test]
	fn the_letters_of_the_font_are_drawn_one_by_one() {
		let text = "Ağaç, Straße 😀";
		assert_eq!(origins(text), text.chars().map(Origin::Char).collect::<Vec<_>>());
	}

	#[test]
	fn a_mark_moves_over_its_letter() {
		let face = FontManager::default_font();
		// No single character has a q with an acute.
		let mut places = Vec::new();
		let width = glyphs(face, "q\u{301}", 20.0, |glyph| places.push(glyph));
		assert!(places.iter().all(|glyph| matches!(glyph.origin, Origin::Own(_))), "{places:?}");
		assert_eq!(width, glyphs(face, "q", 20.0, |_| {}));
		assert!(places.last().unwrap().x < width);
	}

	#[test]
	fn boundaries_keep_marks_with_their_letter() {
		let text = "aq\u{301}b";
		assert_eq!(next_boundary(text, 1), 4);
		assert_eq!(previous_boundary(text, 4), 1);
		assert_eq!(next_boundary(text, 5), 5);
		assert_eq!(previous_boundary(text, 0), 0);
	}

	/// Only where the system has fonts for them.
	#[test]
	fn other_scripts_come_from_the_system() {
		for text in ["漢字", "नमस्ते", "ภาษา"] {
			if find_fallback(text.chars().next().unwrap()).is_none() {
				eprintln!("skipped, no font for {text}");
				continue;
			}
			let all = origins(text);
			assert!(all.iter().all(|origin| matches!(origin, Origin::Fallback(_, id) if *id != 0)), "{text}: {all:?}");
			let bitmap = rasterize(FontManager::default_font(), all[0], 20.0).unwrap();
			assert!(bitmap.pixels.iter().any(|&p| p > 128), "{text}");
		}
	}
}
