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
/// What every pipeline gets with a batch. `shaders/round_clip.glsl` reads the last two.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct CanvasPushConstants {
	pub screen_size: [f32; 2],
	pub texture_id: u32,
	pub _pad: u32,
	/// Left, top, right and bottom, in pixels of the target.
	pub round_clip: [f32; 4],
	pub round_clip_radii: [f32; 4],
}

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
