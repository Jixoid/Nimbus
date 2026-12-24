// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;

use crate::FontId;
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
	pub advance: f32,      // advance width in pixels
}

pub struct GlyphAtlas {
	// Dropped first: it waits for the GPU.
	slot: Box<dyn TextureSlot>,
	image: Box<dyn Image2>,
	#[allow(dead_code)]
	view: Box<dyn View2>,
	#[allow(dead_code)]
	sampler: Box<dyn Sampler2>,
	width: u32,
	height: u32,
	cursor_x: u32,
	cursor_y: u32,
	row_height: u32,
	cpu_buffer: Vec<u8>,
	cache: HashMap<(FontId, char, u32), CachedGlyph>,
	dirty: bool,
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

		let cpu_buffer = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];

		Self {
			slot,
			image,
			view,
			sampler,
			width: ATLAS_SIZE,
			height: ATLAS_SIZE,
			cursor_x: 1,
			cursor_y: 1,
			row_height: 0,
			cpu_buffer,
			cache: HashMap::new(),
			dirty: true,
		}
	}

	pub fn texture_id(&self) -> u32 {
		self.slot.id()
	}

	pub fn get_or_cache(&mut self, font_id: FontId, ch: char, size_px: u32, font: &fontdue::Font) -> Option<CachedGlyph> {
		if let Some(glyph) = self.cache.get(&(font_id, ch, size_px)) {
			return Some(*glyph);
		}

		let (metrics, bitmap) = font.rasterize(ch, size_px as f32);
		let w = metrics.width as u32;
		let h = metrics.height as u32;

		if w == 0 || h == 0 {
			let cached = CachedGlyph {
				uv_rect: [0.0; 4],
				size: [0.0, 0.0],
				offset: [metrics.xmin as f32, metrics.ymin as f32],
				advance: metrics.advance_width,
			};
			self.cache.insert((font_id, ch, size_px), cached);
			return Some(cached);
		}

		// Shelf packing
		if self.cursor_x + w + 1 >= self.width {
			self.cursor_x = 1;
			self.cursor_y += self.row_height + 1;
			self.row_height = 0;
		}

		if self.cursor_y + h + 1 >= self.height {
			nimbus_warn!("GlyphAtlas is full! Cannot cache glyph '{}'", ch);
			return None;
		}

		// Copy into CPU buffer
		for row in 0..h {
			let src_idx = (row * w) as usize;
			let dst_idx = ((self.cursor_y + row) * self.width + self.cursor_x) as usize;
			self.cpu_buffer[dst_idx..dst_idx + w as usize].copy_from_slice(&bitmap[src_idx..src_idx + w as usize]);
		}

		let uv_rect = [
			self.cursor_x as f32 / self.width as f32,
			self.cursor_y as f32 / self.height as f32,
			(self.cursor_x + w) as f32 / self.width as f32,
			(self.cursor_y + h) as f32 / self.height as f32,
		];

		let cached = CachedGlyph {
			uv_rect,
			size: [w as f32, h as f32],
			offset: [metrics.xmin as f32, metrics.ymin as f32],
			advance: metrics.advance_width,
		};

		self.cursor_x += w + 1;
		self.row_height = self.row_height.max(h);
		self.dirty = true;

		self.cache.insert((font_id, ch, size_px), cached);
		Some(cached)
	}

	pub fn update_gpu(&mut self, uploader: &dyn Uploader) {
		if self.dirty {
			UploadImage2Builder::new(self.image.as_mut(), &self.cpu_buffer)
				.time(TransferTime::Now)
				.upload(uploader);
			self.dirty = false;
		}
	}
}
