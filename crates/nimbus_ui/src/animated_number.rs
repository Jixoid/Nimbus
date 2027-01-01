// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::time::Duration;

use nimbus_core::{Animated, BoxConstraints, DrawCtx, Easing, LayoutCtx, PropertyCtx, PropertyError, PropertyValue, Role, Semantics, Widget};
use nimbus_math::{Color, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, TextShape};
use nimbus_theme::{DColor, MonetRole};


struct Cell {
	now: char,
	before: Option<char>,
	progress: Animated<f32>,
}

/// A number whose digits roll when they change. All digits are equally wide, so that what is beside them stays where it is.
pub struct AnimatedNumber {
	pub font: Option<FontId>,
	pub font_size: f32,
	pub color: Option<DColor>,
	/// For what changes many times a second. The digits then only keep their places.
	pub is_still: bool,
	cells: Vec<Cell>,
}

impl Default for AnimatedNumber {
	fn default() -> Self {
		Self {
			font: None,
			font_size: 24.0,
			color: None,
			is_still: false,
			cells: Vec::new(),
		}
	}
}

impl AnimatedNumber {
	pub fn new(text: &str, font_size: f32) -> Self {
		let mut number = Self { font_size, ..Self::default() };
		number.set_text(text);
		number
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn is_still(mut self, is_still: bool) -> Self {
		self.is_still = is_still;
		self
	}

	pub fn text(&self) -> String {
		self.cells.iter().map(|cell| cell.now).collect()
	}

	/// Anything may be in it, such as the colon of a time; only digits roll. Tells whether its width may have changed, so that
	/// it needs a layout.
	pub fn set_text(&mut self, text: &str) -> bool {
		let chars: Vec<char> = text.chars().collect();
		// A number grows at its front, so what is at the end stays what it was.
		let shift = self.cells.len() as isize - chars.len() as isize;
		let mut has_new_shape = shift != 0;
		let mut old: Vec<Option<Cell>> = std::mem::take(&mut self.cells).into_iter().map(Some).collect();
		for (i, now) in chars.into_iter().enumerate() {
			let before = usize::try_from(i as isize + shift).ok().and_then(|i| old.get_mut(i)?.take());
			self.cells.push(match before {
				Some(cell) if cell.now == now => cell,
				Some(cell) if cell.now.is_ascii_digit() && now.is_ascii_digit() => {
					let mut progress = Animated::new(1.0);
					if !self.is_still {
						progress.snap_to(0.0);
						progress.set_target(1.0, Duration::from_millis(260), Easing::EmphasizedDecelerate);
					}
					Cell { now, before: Some(cell.now), progress }
				}
				_ => {
					has_new_shape = true;
					Cell { now, before: None, progress: Animated::new(1.0) }
				}
			});
		}
		has_new_shape
	}

	fn widths(&self) -> impl Iterator<Item = f32> + '_ {
		let font = Font::of(self.font, self.font_size);
		let width = move |c: char| font.measure_text(c.encode_utf8(&mut [0; 4])).0;
		let digit = ('0'..='9').map(width).fold(0.0, f32::max);
		self.cells.iter().map(move |cell| if cell.now.is_ascii_digit() { digit } else { width(cell.now) })
	}
}

impl Widget for AnimatedNumber {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Text, self.text()))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let (_, height) = Font::of(self.font, self.font_size).measure_text("0");
		constraints.constrain(Vec2::new(self.widths().sum::<f32>().ceil(), height.ceil()))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds, font) = (&ctx.theme.monet, ctx.bounds, Font::of(self.font, self.font_size));
		let color = self.color.map_or(monet[MonetRole::OnSurface], |color| color.get(monet));
		let (_, height) = font.measure_text("0");
		let top = bounds.center().y - height * 0.5;
		let widths: Vec<f32> = self.widths().collect();
		let mut x = bounds.center().x - widths.iter().sum::<f32>() * 0.5;
		for (cell, width) in self.cells.iter().zip(widths) {
			if cell.progress.is_animating() {
				ctx.request_redraw();
			}
			let t = cell.progress.value().clamp(0.0, 1.0);
			let mut draw = |c: char, shift: f32, alpha: f32| {
				let mut buffer = [0; 4];
				let text = c.encode_utf8(&mut buffer);
				let at = Vec2::new(x + (width - font.measure_text(text).0) * 0.5, top + shift * height * 0.5);
				canvas.draw(TextShape::new(text, font, self.font_size, at, Color { a: color.a * alpha, ..color }));
			};
			if let Some(before) = cell.before.filter(|_| t < 1.0) {
				draw(before, -t, (1.0 - t * 2.0).max(0.0));
			}
			draw(cell.now, 1.0 - t, t);
			x += width;
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"text" => {
				self.set_text(value.expect_str()?);
			}
			"font_size" => self.font_size = value.expect_f32()?,
			"color" => self.color = Some(value.expect_dcolor()?),
			"is_still" => self.is_still = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_digits_that_change_roll() {
		let mut number = AnimatedNumber::new("09:59", 20.0);
		let rolling = |number: &AnimatedNumber| number.cells.iter().map(|cell| cell.progress.is_animating()).collect::<Vec<_>>();
		assert!(!rolling(&number).contains(&true));
		assert!(!number.set_text("09:58"));
		assert_eq!(rolling(&number), [false, false, false, false, true]);
		assert!(number.set_text("109:58"), "it became wider");
		assert_eq!(number.text(), "109:58");
		assert!(!rolling(&number)[1..5].contains(&true), "the end stays what it was");
	}

	#[test]
	fn a_number_is_as_wide_whatever_its_digits_are() {
		let width = |text| AnimatedNumber::new(text, 30.0).widths().sum::<f32>();
		assert_eq!(width("11:11"), width("08:48"));
	}
}
