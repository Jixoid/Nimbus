// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::any;
use std::ops::Range;

use nimbus_core::{Role, Semantics};
use nimbus_core::{BoxConstraints, DrawCtx, LayoutCtx, Widget};
use nimbus_math::Vec2;
use nimbus_render2d::{Canvas2D, Font, FontId, TextShape};
use nimbus_theme::{DColor, MonetRole};


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
	#[default]
	Left,
	Center,
	Right,
}

/// A text of one line for each line break. What does not fit ends with an ellipsis, or goes on in the next line with
/// [`wrap`](Self::wrap).
pub struct Text {
	pub text: String,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub color: Option<DColor>,
	pub wrap: bool,
	/// How many lines there are at most.
	pub max_lines: Option<usize>,
	pub align: TextAlign,
}

impl Default for Text {
	fn default() -> Self {
		Self {
			text: any::type_name::<Self>().to_string(),
			font: None,
			font_size: 15.0,
			color: None,
			wrap: false,
			max_lines: None,
			align: TextAlign::Left,
		}
	}
}


impl Widget for Text {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Text, &self.text))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let lines = self.lines(constraints.max_width);
		let (mut width, mut height) = (0.0_f32, 0.0);
		for line in &lines {
			let (w, h) = ctx.measure_text_with_font(self.text[line.clone()].trim_end(), self.font, self.font_size);
			width = width.max(w);
			height += h;
		}
		constraints.constrain(Vec2::new(width.ceil(), height.ceil()))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		if ctx.bounds.width() <= 0.0 || ctx.bounds.height() <= 0.0 || self.text.is_empty() {
			return;
		}
		let color = self
			.color
			.map(|c| c.get(&ctx.theme.monet))
			.unwrap_or_else(|| ctx.theme.monet[MonetRole::OnSurface]);
		let font = Font::of(self.font, self.font_size);
		let (bounds, line_height) = (ctx.bounds, font.measure_text("").1);
		// Of a height that is less than the text needs, only whole lines show, but always one. The layout may have lost a little.
		let room = ((bounds.height() + 1.0) / line_height).max(1.0) as usize;
		// The layout rounded the width up, but a parent may have rounded it down.
		let lines = self.lines(bounds.width() + 0.5);
		let shown = lines.len().min(room);
		for (i, line) in lines.iter().take(shown).enumerate() {
			// The rest goes into the last line, for `fit` to cut it off.
			let is_cut = i + 1 == shown && line.end < self.text.len();
			let text = if is_cut {
				self.text[line.start..].replace('\n', " ")
			} else {
				let line = self.text[line.clone()].trim_end_matches('\n');
				// A space may hang over the end of a line, and is no reason to cut off the word before it.
				if self.wrap { line.trim_end() } else { line }.to_string()
			};
			let mut text = font.fit(&text, bounds.width());
			if self.wrap || self.align != TextAlign::Left {
				text = text.trim_end().to_string().into();
			}
			let free = match self.align {
				TextAlign::Left => 0.0,
				TextAlign::Center => (bounds.width() - font.measure_text(&text).0) * 0.5,
				TextAlign::Right => bounds.width() - font.measure_text(&text).0,
			};
			let pos = Vec2::new(bounds.x() + free.max(0.0), bounds.y() + i as f32 * line_height);
			canvas.draw(TextShape::new(&text, font, self.font_size, pos, color));
		}
	}

	fn set_property(
		&mut self,
		key: &str,
		value: &nimbus_core::PropertyValue,
		_ctx: &nimbus_core::PropertyCtx,
	) -> Result<(), nimbus_core::PropertyError> {
		match key {
			"text" => self.text = value.expect_str()?.to_string(),
			"font_size" => self.font_size = value.expect_f32()?,
			"wrap" => self.wrap = value.expect_bool()?,
			"max_lines" => self.max_lines = Some(value.expect_f64()?.max(1.0) as usize),
			"align" => {
				self.align = match value.expect_str()? {
					"left" => TextAlign::Left,
					"center" => TextAlign::Center,
					"right" => TextAlign::Right,
					_ => {
						return Err(nimbus_core::PropertyError::InvalidValue {
							expected: "left | center | right",
						});
					}
				};
			}
			"color" => self.color = Some(value.expect_dcolor()?),
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}
}

impl Text {
	pub fn builder() -> TextBuilder {
		TextBuilder::new()
	}

	fn lines(&self, width: f32) -> Vec<Range<usize>> {
		let width = if self.wrap { width } else { f32::INFINITY };
		let mut lines = Font::of(self.font, self.font_size).wrap(&self.text, width);
		lines.truncate(self.max_lines.unwrap_or(usize::MAX).max(1));
		lines
	}
}


#[derive(Default)]
pub struct TextBuilder {
	inner: Text,
}

impl TextBuilder {
	pub fn new() -> Self {
		Self { inner: Text::default() }
	}

	pub fn text(mut self, text: impl Into<String>) -> Self {
		self.inner.text = text.into();
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.color = Some(color.into());
		self
	}

	pub fn wrap(mut self, wrap: bool) -> Self {
		self.inner.wrap = wrap;
		self
	}

	pub fn max_lines(mut self, lines: usize) -> Self {
		self.inner.max_lines = Some(lines);
		self
	}

	pub fn align(mut self, align: TextAlign) -> Self {
		self.inner.align = align;
		self
	}

	pub fn build(self) -> Text {
		self.inner
	}
}

impl From<TextBuilder> for Text {
	fn from(builder: TextBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use nimbus_core::UiTree;
	use nimbus_math::Rect;

	use super::*;

	fn size(text: Text, width: f32) -> Vec2<f32> {
		let mut tree = UiTree::new();
		let id = tree.insert_root(text);
		tree.layout_node(id, BoxConstraints::loose(Vec2::new(width, 1000.0)));
		let bounds: Rect<f32> = tree.bounds(id);
		Vec2::new(bounds.width(), bounds.height())
	}

	#[test]
	fn a_text_is_as_high_as_its_lines() {
		let font = Font::of(None, 15.0);
		let (word, line) = font.measure_text("word");
		let text = || Text::builder().text("word word word").font_size(15.0);
		assert_eq!(size(text().build(), word * 1.5).y, line.ceil());
		assert_eq!(size(text().wrap(true).build(), word * 1.5), Vec2::new(word.ceil(), (line * 3.0).ceil()));
		assert_eq!(size(text().wrap(true).max_lines(2).build(), word * 1.5).y, (line * 2.0).ceil());
		assert_eq!(size(text().text("a\nb").build(), 100.0).y, (line * 2.0).ceil());
	}
}
