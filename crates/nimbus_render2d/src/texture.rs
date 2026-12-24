// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, Device, Format, Image2, Image2Builder, ImageTiling, ImageUsage, MsaaSamples, RhiResult,
	Sampler2, Sampler2Builder, SamplerAddressMode, SamplerFilter, TextureSlot, TransferTime, UploadImage2Builder, Uploader, View2,
	View2Builder,
};


/// An RGBA8 texture that the program fills with its own pixels. Draw it with `RectShape::texture` or a `Viewport`.
///
/// It starts transparent. Dropping it waits for the GPU and gives its id back, so stop drawing the id first:
/// a later texture may get the same one.
pub struct DynamicTexture {
	// Dropped first: it waits for the GPU, which may still draw the image.
	slot: Box<dyn TextureSlot>,
	view: Box<dyn View2>,
	image: Box<dyn Image2>,
	sampler: Box<dyn Sampler2>,
	width: u32,
	height: u32,
	pixels: Vec<u8>,
	dirty: bool,
}

impl DynamicTexture {
	const FORMAT: Format = Format::RGBA8_UNORM;

	/// Fails when the GPU has no room for the texture or does not support its size. A size of 0 becomes 1.
	pub fn new(
		device: &dyn Device,
		allocator: &dyn Allocator,
		uploader: &dyn Uploader,
		width: u32,
		height: u32,
		filter: SamplerFilter,
	) -> RhiResult<Self> {
		let (width, height) = (width.max(1), height.max(1));
		let (image, view, pixels) = Self::allocate(allocator, uploader, width, height)?;
		let sampler = allocator.try_alloc_sampler2(Sampler2Builder::new([SamplerAddressMode::ClampToEdge; 3], filter, filter))?;
		let slot = device.create_texture_slot(view.as_ref(), sampler.as_ref())?;

		Ok(Self {
			slot,
			view,
			image,
			sampler,
			width,
			height,
			pixels,
			dirty: false,
		})
	}

	/// Keeps pixels sharp when the texture is drawn larger.
	pub fn new_nearest(device: &dyn Device, allocator: &dyn Allocator, uploader: &dyn Uploader, width: u32, height: u32) -> RhiResult<Self> {
		Self::new(device, allocator, uploader, width, height, SamplerFilter::Nearest)
	}

	/// Blends neighbouring pixels when the texture is drawn at another size.
	pub fn new_linear(device: &dyn Device, allocator: &dyn Allocator, uploader: &dyn Uploader, width: u32, height: u32) -> RhiResult<Self> {
		Self::new(device, allocator, uploader, width, height, SamplerFilter::Linear)
	}

	/// A transparent image that is ready to be drawn, with its pixels.
	#[allow(clippy::type_complexity)]
	fn allocate(
		allocator: &dyn Allocator,
		uploader: &dyn Uploader,
		width: u32,
		height: u32,
	) -> RhiResult<(Box<dyn Image2>, Box<dyn View2>, Vec<u8>)> {
		let mut image = allocator.try_alloc_image2(
			Image2Builder::new(width, height, Self::FORMAT)
				.usage(ImageUsage::Sampled | ImageUsage::TransferDst)
				.tiling(ImageTiling::Optimal)
				.create(AllocationCreate::empty())
				.location(AllocationLocation::PreferDevice)
				.samples(MsaaSamples::Off),
		)?;
		let view = allocator.try_alloc_view2(View2Builder::new(image.as_ref(), Self::FORMAT))?;
		let pixels = vec![0; width as usize * height as usize * 4];
		Self::upload(image.as_mut(), &pixels, uploader)?;
		Ok((image, view, pixels))
	}

	fn upload(image: &mut dyn Image2, pixels: &[u8], uploader: &dyn Uploader) -> RhiResult<()> {
		UploadImage2Builder::new(image, pixels).time(TransferTime::Now).try_upload(uploader)
	}

	/// Stays the same after a [`resize`](Self::resize).
	pub fn texture_id(&self) -> u32 {
		self.slot.id()
	}

	pub fn width(&self) -> u32 {
		self.width
	}

	pub fn height(&self) -> u32 {
		self.height
	}

	/// Whether [`update_gpu`](Self::update_gpu) has something to upload.
	pub fn is_dirty(&self) -> bool {
		self.dirty
	}

	/// Takes `width * height * 4` bytes; returns `false` and changes nothing for any other length.
	#[must_use]
	pub fn set_rgba_bytes(&mut self, bytes: &[u8]) -> bool {
		if bytes.len() != self.pixels.len() {
			return false;
		}
		if self.pixels != bytes {
			self.pixels.copy_from_slice(bytes);
			self.dirty = true;
		}
		true
	}

	/// Clears the texture to transparent when the size changes. Waits for the GPU, which may still draw the old image.
	/// After an error the texture is as it was.
	pub fn resize(
		&mut self,
		device: &dyn Device,
		allocator: &dyn Allocator,
		uploader: &dyn Uploader,
		width: u32,
		height: u32,
	) -> RhiResult<()> {
		let (width, height) = (width.max(1), height.max(1));
		if (width, height) == (self.width, self.height) {
			return Ok(());
		}
		let (image, view, pixels) = Self::allocate(allocator, uploader, width, height)?;
		device.wait_idle();
		self.slot.update(view.as_ref(), self.sampler.as_ref());
		self.view = view;
		self.image = image;
		self.width = width;
		self.height = height;
		self.pixels = pixels;
		self.dirty = false;
		Ok(())
	}

	/// Uploads the pixels if they changed. Waits until the GPU has them.
	pub fn update_gpu(&mut self, uploader: &dyn Uploader) -> RhiResult<()> {
		if self.dirty {
			Self::upload(self.image.as_mut(), &self.pixels, uploader)?;
			self.dirty = false;
		}
		Ok(())
	}
}
