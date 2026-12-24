// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use crate::{Allocator, AsAny, Format, Image2};


/// Image2 View Object
pub trait View2: AsAny + Send + Sync {
	#[allow(clippy::new_ret_no_self)]
	fn new(image: &dyn Image2, format: Format) -> View2Builder<'_>
	where
		Self: Sized,
	{
		View2Builder::new(image, format)
	}
}


/// Image2 View Builder
pub struct View2Builder<'a> {
	pub image: &'a dyn Image2,
	pub format: Format,
}

impl<'a> View2Builder<'a> {
	pub fn new(image: &'a dyn Image2, format: Format) -> Self {
		Self { image, format }
	}

	pub fn build(self, alloca: &dyn Allocator) -> Box<dyn View2> {
		alloca.alloc_view2(self)
	}
}
