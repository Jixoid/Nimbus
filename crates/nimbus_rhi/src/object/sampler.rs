// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use crate::{Allocator, AsAny, SamplerAddressMode, SamplerFilter};


/// Image2 Sampler Object
pub trait Sampler2: AsAny + Send + Sync {
	fn builder(address_mode: [SamplerAddressMode; 3], mag_filter: SamplerFilter, min_filter: SamplerFilter) -> Sampler2Builder
	where
		Self: Sized,
	{
		Sampler2Builder::new(address_mode, mag_filter, min_filter)
	}
}


/// Image2 Sampler Builder
pub struct Sampler2Builder {
	pub address_mode: [SamplerAddressMode; 3],
	pub mag_filter: SamplerFilter,
	pub min_filter: SamplerFilter,
}

impl Sampler2Builder {
	pub fn new(address_mode: [SamplerAddressMode; 3], mag_filter: SamplerFilter, min_filter: SamplerFilter) -> Self {
		Self {
			address_mode,
			mag_filter,
			min_filter,
		}
	}

	pub fn build(self, alloca: &dyn Allocator) -> Box<dyn Sampler2> {
		alloca.alloc_sampler2(self)
	}
}
