// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use crate::{Rect, Vec2};


/// Distances from the edges of a rectangle to its inside.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Insets {
	pub left: f32,
	pub top: f32,
	pub right: f32,
	pub bottom: f32,
}

impl Insets {
	pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

	pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
		Self { left, top, right, bottom }
	}

	pub fn horizontal(&self) -> f32 {
		self.left + self.right
	}

	pub fn vertical(&self) -> f32 {
		self.top + self.bottom
	}

	pub fn scaled(self, factor: f32) -> Self {
		Self::new(self.left * factor, self.top * factor, self.right * factor, self.bottom * factor)
	}

	/// What is left of `rect`; never smaller than one unit.
	pub fn shrink(&self, rect: Rect<f32>) -> Rect<f32> {
		let size = Vec2::new((rect.width() - self.horizontal()).max(1.0), (rect.height() - self.vertical()).max(1.0));
		Rect::new(rect.x() + self.left, rect.y() + self.top, size.x, size.y)
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn shrinking_moves_every_edge_by_its_own_distance() {
		let inner = Insets::new(1.0, 2.0, 3.0, 4.0).shrink(Rect::new(10.0, 10.0, 100.0, 50.0));
		assert_eq!(inner, Rect::new(11.0, 12.0, 96.0, 44.0));
	}

	#[test]
	fn insets_larger_than_the_rectangle_leave_a_valid_one() {
		let inner = Insets::new(0.0, 80.0, 0.0, 80.0).shrink(Rect::new(0.0, 0.0, 100.0, 50.0));
		assert_eq!((inner.width(), inner.height()), (100.0, 1.0));
	}
}
