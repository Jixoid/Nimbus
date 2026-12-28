// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;
use std::ops::Range;

use crate::glyphs::{self, Origin};
use crate::{Font, FontId};
use nimbus_except::*;
use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, Device, Format, Image2, Image2Builder, ImageTiling, ImageUsage, MsaaSamples, Sampler2,
	Sampler2Builder, SamplerAddressMode, SamplerFilter, TextureSlot, TransferTime, UploadImage2Builder, Uploader, View2, View2Builder,
};


const ATLAS_SIZE: u32 = 2048;

#[derive(Copy, Clone, Debug)]
pub struct CachedGlyph {
	pub uv_rect: [f32; 4], // [min_u, min_v, max_u, max_v]
	pub size: [f32; 2],    // [width, height] in pixels
	pub offset: [f32; 2],  // [xmin, ymin] in pixels
}

/// Where the glyphs are in the image, and their pixels.
struct Packer {
	cursor_x: u32,
	cursor_y: u32,
	row_height: u32,
	pixels: Vec<u8>,
	cache: HashMap<(FontId, Origin, u32), CachedGlyph>,
	/// The rows that the GPU does not have yet.
	dirty: Range<u32>,
	/// Whether a glyph found no room.
	is_full: bool,
}

pub struct GlyphAtlas {
	// Dropped first: it waits for the GPU.
	slot: Box<dyn TextureSlot>,
	image: Box<dyn Image2>,
	#[allow(dead_code)]
	view: Box<dyn View2>,
	#[allow(dead_code)]
	sampler: Box<dyn Sampler2>,
	packer: Packer,
	/// Whether the image was uploaded, and has a layout.
	is_uploaded: bool,
	/// Whether this frame started with an empty atlas, as the last one filled it.
	is_fresh: bool,
}

impl GlyphAtlas {
	pub fn new(device: &dyn Device, allocator: &dyn Allocator) -> Self {
		let image = Image2Builder::new(ATLAS_SIZE, ATLAS_SIZE, Format::Norm8U)
			.usage(ImageUsage::Sampled | ImageUsage::TransferDst)
			.tiling(ImageTiling::Optimal)
			.create(AllocationCreate::empty())
			.location(AllocationLocation::PreferDevice)
			.samples(MsaaSamples::Off)
			.build(allocator);

		let view = View2Builder::new(image.as_ref(), Format::Norm8U).build(allocator);

		let sampler = Sampler2Builder::new([SamplerAddressMode::ClampToEdge; 3], SamplerFilter::Linear, SamplerFilter::Linear).build(allocator);

		let slot = device
			.create_texture_slot(view.as_ref(), sampler.as_ref())
			.expect("RHI: failed to create the glyph atlas slot");
		nimbus_verb!("GlyphAtlas created ({}x{}) with texture_id={}", ATLAS_SIZE, ATLAS_SIZE, slot.id());

		Self {
			slot,
			image,
			view,
			sampler,
			packer: Packer::new(),
			is_uploaded: false,
			is_fresh: false,
		}
	}

	/// Empties the atlas if it was full: it then only gets the glyphs that are still drawn.
	pub(crate) fn begin_frame(&mut self) {
		self.is_fresh = self.packer.is_full;
		if self.packer.is_full {
			self.packer = Packer::new();
		}
	}

	/// Whether glyphs are missing that the next frame will have.
	pub(crate) fn wants_frame(&self) -> bool {
		self.packer.is_full && !self.is_fresh
	}

	pub fn texture_id(&self) -> u32 {
		self.slot.id()
	}

	/// A glyph that finds no room has no size.
	pub(crate) fn get_or_cache(&mut self, font: Font, origin: Origin, size_px: u32) -> CachedGlyph {
		self.packer.get(font, origin, size_px)
	}

	pub fn update_gpu(&mut self, uploader: &dyn Uploader) {
		let rows = std::mem::take(&mut self.packer.dirty);
		if !self.is_uploaded {
			UploadImage2Builder::new(self.image.as_mut(), &self.packer.pixels)
				.time(TransferTime::Now)
				.upload(uploader);
			self.is_uploaded = true;
		} else if !rows.is_empty() {
			let pixels = &self.packer.pixels[(rows.start * ATLAS_SIZE) as usize..(rows.end * ATLAS_SIZE) as usize];
			UploadImage2Builder::new(self.image.as_mut(), pixels)
				.rows(rows)
				.time(TransferTime::Now)
				.upload(uploader);
		}
	}
}

impl Packer {
	fn new() -> Self {
		Self {
			cursor_x: 1,
			cursor_y: 1,
			row_height: 0,
			pixels: vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize],
			cache: HashMap::new(),
			dirty: 0..ATLAS_SIZE,
			is_full: false,
		}
	}

	fn get(&mut self, font: Font, origin: Origin, size_px: u32) -> CachedGlyph {
		let key = (font.id(), origin, size_px);
		if let Some(glyph) = self.cache.get(&key) {
			return *glyph;
		}

		let mut glyph = CachedGlyph {
			uv_rect: [0.0; 4],
			size: [0.0; 2],
			offset: [0.0; 2],
		};
		if self.is_full {
			// Not worth drawing the pixels of, as there may be no room.
			return glyph;
		}
		let Some(bitmap) = glyphs::rasterize(font.face(), origin, size_px as f32) else {
			self.cache.insert(key, glyph);
			return glyph;
		};
		let (w, h) = (bitmap.width, bitmap.height);
		glyph.offset = [bitmap.x as f32, bitmap.y as f32];
		if w + 2 >= ATLAS_SIZE || h + 2 >= ATLAS_SIZE {
			nimbus_warn!("The glyph {:?} is too large to draw at {} pixels", origin, size_px);
		} else if w > 0 && h > 0 {
			let Some((x, y)) = self.place(w, h) else {
				return glyph;
			};
			for (row, line) in bitmap.pixels.chunks_exact(w as usize).enumerate() {
				let start = (y as usize + row) * ATLAS_SIZE as usize + x as usize;
				self.pixels[start..start + line.len()].copy_from_slice(line);
			}
			self.dirty = match self.dirty.is_empty() {
				true => y..y + h,
				false => self.dirty.start.min(y)..self.dirty.end.max(y + h),
			};
			glyph.uv_rect = [x, y, x + w, y + h].map(|v| v as f32 / ATLAS_SIZE as f32);
			glyph.size = [w as f32, h as f32];
		}
		self.cache.insert(key, glyph);
		glyph
	}

	/// Shelf packing.
	fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
		if self.cursor_x + w + 1 >= ATLAS_SIZE {
			self.cursor_x = 1;
			self.cursor_y += self.row_height + 1;
			self.row_height = 0;
		}
		if self.cursor_y + h + 1 >= ATLAS_SIZE {
			self.is_full = true;
			return None;
		}
		let at = (self.cursor_x, self.cursor_y);
		self.cursor_x += w + 1;
		self.row_height = self.row_height.max(h);
		Some(at)
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use crate::glyphs::Origin::Char;

	#[test]
	fn only_the_rows_of_new_glyphs_are_dirty() {
		let font = Font::of(None, 40.0);
		let mut packer = Packer::new();
		packer.dirty = 0..0;
		let a = packer.get(font, Char('a'), 40);
		assert_eq!(packer.dirty, 1..1 + a.size[1] as u32);
		packer.dirty = 0..0;
		packer.get(font, Char('a'), 40);
		packer.get(font, Char(' '), 40);
		assert!(packer.dirty.is_empty());
	}

	#[test]
	fn a_glyph_without_room_is_empty() {
		let font = Font::of(None, 40.0);
		let mut packer = Packer::new();
		let sizes = 200..400;
		for size in sizes {
			let glyph = packer.get(font, Char('M'), size);
			if packer.is_full {
				assert_eq!(glyph.size, [0.0; 2]);
				return;
			}
		}
		panic!("the atlas never fills");
	}
}
