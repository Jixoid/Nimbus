// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::ops::Range;

use nimbus_rhi::{
	Allocator, AllocatorStatisticsHelper, Buffer, BufferBuilder, Format, Image2, Image2Builder, ImageUsage, MsaaSamples, RhiError, RhiResult,
	Sampler2, Sampler2Builder, UploadBufferBuilder, UploadImage2Builder, Uploader, View2, View2Builder,
};

use crate::{WgpuDevice, convert};


/// Buffers are copied to in steps of this many bytes.
const STEP: u64 = wgpu::COPY_BUFFER_ALIGNMENT;

pub struct WgpuBuffer {
	queue: wgpu::Queue,
	buffer: wgpu::Buffer,
	size: u64,
	/// What was written through `map`.
	mapped: Vec<u8>,
}

impl WgpuBuffer {
	pub fn buffer(&self) -> &wgpu::Buffer {
		&self.buffer
	}
}

impl Buffer for WgpuBuffer {
	fn size(&self) -> u64 {
		self.size
	}

	fn flush(&mut self, rng: Range<u64>) {
		let start = rng.start / STEP * STEP;
		let end = rng.end.next_multiple_of(STEP).min(self.mapped.len() as u64);
		if start < end {
			self
				.queue
				.write_buffer(&self.buffer, start, &self.mapped[start as usize..end as usize]);
		}
	}

	fn map(&mut self) -> RhiResult<*mut u8> {
		self.mapped.resize(self.buffer.size() as usize, 0);
		Ok(self.mapped.as_mut_ptr())
	}

	fn unmap(&mut self) {
		self.flush(0..self.mapped.len() as u64);
	}

	fn write_bytes(&mut self, offset: usize, data: &[u8]) -> RhiResult<()> {
		if offset as u64 + data.len() as u64 > self.size {
			return Err(RhiError::BackendError("the data does not fit into the buffer".into()));
		}
		if let Some(mapped) = self.mapped.get_mut(offset..offset + data.len()) {
			mapped.copy_from_slice(data);
		} else if !(offset as u64).is_multiple_of(STEP) || !(data.len() as u64).is_multiple_of(STEP) {
			self.map()?;
			self.mapped[offset..offset + data.len()].copy_from_slice(data);
		} else {
			self.queue.write_buffer(&self.buffer, offset as u64, data);
			return Ok(());
		}
		self.flush(offset as u64..(offset + data.len()) as u64);
		Ok(())
	}
}


pub struct WgpuImage2 {
	texture: wgpu::Texture,
	format: Format,
}

impl WgpuImage2 {
	pub fn texture(&self) -> &wgpu::Texture {
		&self.texture
	}
}

impl Image2 for WgpuImage2 {
	fn extent(&self) -> (u32, u32) {
		(self.texture.width(), self.texture.height())
	}

	fn format(&self) -> Format {
		self.format
	}
}


pub struct WgpuView2 {
	view: wgpu::TextureView,
	filterable: bool,
}

impl WgpuView2 {
	pub fn view(&self) -> &wgpu::TextureView {
		&self.view
	}

	pub(crate) fn filterable(&self) -> bool {
		self.filterable
	}
}

impl View2 for WgpuView2 {}


pub struct WgpuSampler2 {
	sampler: wgpu::Sampler,
}

impl WgpuSampler2 {
	pub fn sampler(&self) -> &wgpu::Sampler {
		&self.sampler
	}
}

impl Sampler2 for WgpuSampler2 {}


#[derive(Clone)]
pub struct WgpuAllocator {
	pub(crate) device: WgpuDevice,
}

impl Allocator for WgpuAllocator {
	fn try_alloc_buffer(&self, desc: BufferBuilder) -> RhiResult<Box<dyn Buffer>> {
		let inner = self.device.inner();
		let limit = inner.device.limits().max_buffer_size;
		if desc.size > limit {
			return Err(RhiError::ResourceCreation(format!("a buffer has at most {limit} bytes")));
		}
		let buffer = inner.device.create_buffer(&wgpu::BufferDescriptor {
			label: None,
			size: desc.size.next_multiple_of(STEP).max(STEP),
			usage: desc.usage.map_or(wgpu::BufferUsages::COPY_DST, convert::buffer_usages),
			mapped_at_creation: false,
		});
		Ok(Box::new(WgpuBuffer {
			queue: inner.queue.clone(),
			buffer,
			size: desc.size,
			mapped: Vec::new(),
		}))
	}

	fn try_alloc_image2(&self, desc: Image2Builder) -> RhiResult<Box<dyn Image2>> {
		let inner = self.device.inner();
		let limit = inner.device.limits().max_texture_dimension_2d;
		if desc.width == 0 || desc.height == 0 || desc.width.max(desc.height) > limit {
			return Err(RhiError::ResourceCreation(format!(
				"an image of {}x{} cannot be made: the sides are 1 to {limit}",
				desc.width, desc.height
			)));
		}
		let texture = inner.device.create_texture(&wgpu::TextureDescriptor {
			label: None,
			size: wgpu::Extent3d {
				width: desc.width,
				height: desc.height,
				depth_or_array_layers: 1,
			},
			mip_level_count: 1,
			sample_count: desc.samples.unwrap_or(MsaaSamples::Off).count(),
			dimension: wgpu::TextureDimension::D2,
			format: convert::texture_format(desc.format)?,
			usage: convert::texture_usages(desc.usage.unwrap_or(ImageUsage::Sampled | ImageUsage::TransferDst)),
			view_formats: &[],
			texture_binding_view_dimension: None,
		});
		Ok(Box::new(WgpuImage2 {
			texture,
			format: desc.format,
		}))
	}

	fn try_alloc_sampler2(&self, desc: Sampler2Builder) -> RhiResult<Box<dyn Sampler2>> {
		let [u, v, w] = desc.address_mode.map(convert::address_mode);
		let sampler = self.device.inner().device.create_sampler(&wgpu::SamplerDescriptor {
			address_mode_u: u,
			address_mode_v: v,
			address_mode_w: w,
			mag_filter: convert::filter_mode(desc.mag_filter),
			min_filter: convert::filter_mode(desc.min_filter),
			..Default::default()
		});
		Ok(Box::new(WgpuSampler2 { sampler }))
	}

	fn try_alloc_view2(&self, desc: View2Builder) -> RhiResult<Box<dyn View2>> {
		let image = desc
			.image
			.as_any()
			.downcast_ref::<WgpuImage2>()
			.ok_or_else(|| RhiError::ResourceCreation("Invalid Image2 backend type".into()))?;
		let format = convert::texture_format(desc.format)?;
		let view = image.texture.create_view(&wgpu::TextureViewDescriptor {
			format: Some(format),
			..Default::default()
		});
		let features = self.device.inner().device.features();
		let sample_type = format.sample_type(None, Some(features));
		Ok(Box::new(WgpuView2 {
			view,
			filterable: image.texture.sample_count() == 1 && matches!(sample_type, Some(wgpu::TextureSampleType::Float { filterable: true })),
		}))
	}

	fn get_statistics(&self) -> Option<AllocatorStatisticsHelper> {
		None
	}
}


#[derive(Clone)]
pub struct WgpuUploader {
	pub(crate) device: WgpuDevice,
}

impl Uploader for WgpuUploader {
	fn upload_buffer(&self, desc: UploadBufferBuilder) {
		desc.dest.write_bytes(0, desc.src).expect("RHI: failed to upload buffer");
	}

	fn try_upload_image2(&self, desc: UploadImage2Builder) -> RhiResult<()> {
		let image = (*desc.dest)
			.as_any()
			.downcast_ref::<WgpuImage2>()
			.ok_or_else(|| RhiError::BackendError("Invalid Image2 backend type".into()))?;
		if desc.src.is_empty() {
			return Ok(());
		}
		let (width, height) = image.extent();
		let rows = desc.rows.unwrap_or(0..height);
		let texel = image.texture.format().block_copy_size(None).unwrap_or(0);
		let pixels = u64::from(width) * u64::from(rows.end.saturating_sub(rows.start));
		if rows.end > height || desc.src.len() as u64 != u64::from(texel) * pixels {
			return Err(RhiError::BackendError(format!(
				"{} bytes are not the pixels of the rows {rows:?} of a {width}x{height} image",
				desc.src.len()
			)));
		}
		self.device.inner().queue.write_texture(
			wgpu::TexelCopyTextureInfo {
				origin: wgpu::Origin3d { x: 0, y: rows.start, z: 0 },
				..image.texture.as_image_copy()
			},
			desc.src,
			wgpu::TexelCopyBufferLayout {
				offset: 0,
				bytes_per_row: Some(texel * width),
				rows_per_image: None,
			},
			wgpu::Extent3d {
				width,
				height: rows.end - rows.start,
				depth_or_array_layers: 1,
			},
		);
		Ok(())
	}
}
