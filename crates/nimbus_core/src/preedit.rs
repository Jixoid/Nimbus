// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, RectShape, TextShape};
use nimbus_theme::{MonetRole, Theme};

use crate::tree::UiTree;


/// The text that an input method, such as one for Chinese or Japanese, is still putting together. It shows over the text
/// field at its caret, and only gets into the text when it is done.
#[derive(Default)]
pub(crate) struct Preedit {
	text: String,
	/// The bytes that the input method marks, or its caret if there are none.
	marked: Option<(usize, usize)>,
}

impl Preedit {
	/// Whether something changed.
	pub fn set(&mut self, text: &str, marked: Option<(usize, usize)>) -> bool {
		let marked = marked.filter(|&(from, to)| from <= to && text.is_char_boundary(from) && text.is_char_boundary(to));
		let is_new = self.text != text || self.marked != marked;
		(self.text, self.marked) = (text.to_string(), marked);
		is_new
	}

	pub fn draw(&self, tree: &UiTree, canvas: &mut Canvas2D, theme: &Theme) {
		if self.text.is_empty() {
			return;
		}
		let Some((caret, area)) = caret(tree) else { return };
		let size = caret.height() / 1.4;
		let font = Font::of(None, size);
		let (width, height) = font.measure_text(&self.text);
		// A text longer than the room behind the caret moves to the left, and shows its end if the field is too narrow.
		let x = caret.x().min((area.max.x - width).max(area.x())).min(area.max.x - width.min(area.width()));
		let shift = (width - area.width()).max(0.0);
		let text_x = x - shift;
		let shown = Rect::new(x, caret.y(), width.min(area.width()), caret.height());
		let x_of = |at: usize| text_x + font.measure_text(&self.text[..at]).0;

		canvas.push_clip(shown);
		canvas.draw(RectShape::new(shown, theme.monet[MonetRole::SurfaceContainerHighest]));
		if let Some((from, to)) = self.marked.filter(|(from, to)| from < to) {
			let mark = Rect::new(x_of(from), shown.y(), x_of(to) - x_of(from), shown.height());
			canvas.draw(RectShape::new(mark, theme.monet[MonetRole::PrimaryContainer]));
		}
		let position = Vec2::new(text_x, shown.center().y - height * 0.5);
		canvas.draw(TextShape::new(&self.text, font, size, position, theme.monet[MonetRole::OnSurface]));
		let line = Rect::new(shown.x(), shown.max.y - 1.5, shown.width(), 1.5);
		canvas.draw(RectShape::new(line, theme.monet[MonetRole::Primary]));
		if let Some((from, _)) = self.marked.filter(|(from, to)| from == to) {
			let bar = Rect::new(x_of(from).min(shown.max.x - 1.5), shown.y(), 1.5, shown.height());
			canvas.draw(RectShape::new(bar, theme.monet[MonetRole::Primary]));
		}
		canvas.pop_clip();
	}
}

/// The caret of the focused text field, and where its text shows. The list of an input method opens beside the caret.
pub(crate) fn caret(tree: &UiTree) -> Option<(Rect<f32>, Rect<f32>)> {
	tree.text_selection().map(|s| (s.end, s.area))
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn marks_inside_a_character_are_left_out() {
		let mut preedit = Preedit::default();
		assert!(preedit.set("にほ", Some((0, 3))));
		assert_eq!(preedit.marked, Some((0, 3)));
		assert!(!preedit.set("にほ", Some((0, 3))));
		assert!(preedit.set("にほ", Some((1, 3))));
		assert_eq!(preedit.marked, None);
		assert!(preedit.set("", None));
	}
}
