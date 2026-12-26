// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_rhi::{Format, VertexAttribute, VertexBufferLayout};


mod curve;
mod rect;
mod text;
mod triangle;

pub use curve::*;
pub use rect::*;
pub use text::*;
pub use triangle::*;


/// `attributes` are (location, format, offset in `T`).
fn instance_layout<T>(attributes: &[(u32, Format, u32)]) -> VertexBufferLayout {
	VertexBufferLayout {
		stride: std::mem::size_of::<T>() as u32,
		per_instance: true,
		attributes: attributes
			.iter()
			.map(|&(location, format, offset)| VertexAttribute { location, format, offset })
			.collect(),
	}
}
