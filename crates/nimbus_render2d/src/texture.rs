// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, Device, Format, Image2, Image2Builder, ImageTiling, ImageUsage, MsaaSamples, Sampler2,
	Sampler2Builder, SamplerAddressMode, SamplerFilter, TransferTime, UploadImage2Builder, Uploader, View2, View2Builder,
};


/// An RGBA8 texture that the program fills with its own pixels. Draw it with `RectShape::texture` or a `Viewport`.
pub struct DynamicTexture {
	image: Box<dyn Image2>,
	view: Box<dyn View2>,
	sampler: Box<dyn Sampler2>,
	texture_id: u32,
	width: u32,
	height: u32,
	pixels: Vec<u8>,
	dirty: bool,
}

impl DynamicTexture {
	const FORMAT: Format = Format::RGBA8_UNORM;

	pub fn new(device: &dyn Device, allocator: &dyn Allocator, width: u32, height: u32, filter: SamplerFilter) -> Self {
		let (width, height) = (width.max(1), height.max(1));
		let (image, view) = Self::allocate(allocator, width, height);
		let sampler = Sampler2Builder::new([SamplerAddressMode::ClampToEdge; 3], filter, filter).build(allocator);
		let texture_id = device.write_texture_descriptor(view.as_ref(), sampler.as_ref());

		Self {
			image,
			view,
			sampler,
			texture_id,
			width,
			height,
			pixels: Self::blank(width, height),
			dirty: true,
		}
	}

	/// Keeps pixels sharp when the texture is drawn larger.
	pub fn new_nearest(device: &dyn Device, allocator: &dyn Allocator, width: u32, height: u32) -> Self {
		Self::new(device, allocator, width, height, SamplerFilter::Nearest)
	}

	pub fn new_linear(device: &dyn Device, allocator: &dyn Allocator, width: u32, height: u32) -> Self {
		Self::new(device, allocator, width, height, SamplerFilter::Linear)
	}

	fn allocate(allocator: &dyn Allocator, width: u32, height: u32) -> (Box<dyn Image2>, Box<dyn View2>) {
		let image = Image2Builder::new(width, height, Self::FORMAT)
			.usage(ImageUsage::Sampled | ImageUsage::TransferDst)
			.tiling(ImageTiling::Optimal)
			.create(AllocationCreate::empty())
			.location(AllocationLocation::PreferDevice)
			.samples(MsaaSamples::Off)
			.build(allocator);
		let view = View2Builder::new(image.as_ref(), Self::FORMAT).build(allocator);
		(image, view)
	}

	fn blank(width: u32, height: u32) -> Vec<u8> {
		vec![0; width as usize * height as usize * 4]
	}

	/// Stays the same after a [`resize`](Self::resize).
	pub fn texture_id(&self) -> u32 {
		self.texture_id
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
	pub fn resize(&mut self, device: &dyn Device, allocator: &dyn Allocator, width: u32, height: u32) {
		let (width, height) = (width.max(1), height.max(1));
		if (width, height) == (self.width, self.height) {
			return;
		}
		let (image, view) = Self::allocate(allocator, width, height);
		device.wait_idle();
		device.update_texture_descriptor(self.texture_id, view.as_ref(), self.sampler.as_ref());
		self.view = view;
		self.image = image;
		self.width = width;
		self.height = height;
		self.pixels = Self::blank(width, height);
		self.dirty = true;
	}

	pub fn update_gpu(&mut self, uploader: &dyn Uploader) {
		if self.dirty {
			UploadImage2Builder::new(self.image.as_mut(), &self.pixels)
				.time(TransferTime::Now)
				.upload(uploader);
			self.dirty = false;
		}
	}
}
