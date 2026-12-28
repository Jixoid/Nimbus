// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use raw_window_handle::{DisplayHandle, WindowHandle};

use crate::{
	Allocator, AsAny, ExternalMemoryHandle, Format, ImportedTexture, RenderTarget, RenderTargetBuilder, RhiResult, Sampler2, Surface,
	Swapchain, View2,
};
use crate::Buffer;


#[derive(Clone, Debug)]
pub struct Queue {
	family: u32,
}

impl Queue {
	pub fn new(family: u32) -> Self {
		Self { family }
	}

	pub fn family(&self) -> u32 {
		self.family
	}
}

#[derive(Clone, Debug, Default)]
pub struct QueueGroup {
	primary: Vec<Queue>,
	secondary: Vec<Queue>,
}

impl QueueGroup {
	pub fn new() -> Self {
		Self {
			primary: Vec::new(),
			secondary: Vec::new(),
		}
	}

	pub fn add_primary(&mut self, q: Queue) {
		self.primary.push(q);
	}

	pub fn add_secondary(&mut self, q: Queue) {
		self.secondary.push(q);
	}

	pub fn available(&self) -> bool {
		!self.primary.is_empty() || !self.secondary.is_empty()
	}

	pub fn best(&self) -> &Queue {
		if !self.primary.is_empty() {
			self.primary.first().unwrap()
		} else {
			self.secondary.first().unwrap()
		}
	}

	pub fn bests(&self) -> &[Queue] {
		if !self.primary.is_empty() { &self.primary } else { &self.secondary }
	}
}


/// A place in the bindless texture array. Dropping it waits for the GPU and lets another texture take the id,
/// so drop it before the view and the sampler, and stop drawing the id first.
pub trait TextureSlot: Send + Sync {
	fn id(&self) -> u32;

	/// The GPU must not be using the slot.
	fn update(&self, view: &dyn View2, sampler: &dyn Sampler2);
}


/// Device
pub trait Device: AsAny + Send + Sync {
	fn wait_idle(&self);

	/// Whether the GPU was reset or taken away. Nothing works with this device any more, and another one has to be opened.
	fn is_lost(&self) -> bool {
		false
	}

	fn main_q(&self) -> &Queue;
	fn graphic_q(&self) -> &QueueGroup;
	fn compute_q(&self) -> &QueueGroup;
	fn transfer_q(&self) -> &QueueGroup;

	fn descriptor_heap(&self) -> Option<&dyn Buffer>;
	fn init_descriptor_heap(&mut self, alloc: &dyn Allocator);
	fn fini_descriptor_heap(&mut self);

	fn create_render_target(&self, desc: RenderTargetBuilder) -> Box<dyn RenderTarget>;

	fn create_surface(&self, window: WindowHandle<'_>, display: DisplayHandle<'_>) -> RhiResult<Box<dyn Surface>>;
	fn create_swapchain(&self, surface: &dyn Surface, width: u32, height: u32, vsync: bool) -> RhiResult<Box<dyn Swapchain>>;

	/// Whether shaders see all textures as one array. Without it they see one at a time, and the array holds only that one.
	fn texture_array(&self) -> bool;

	fn create_texture_slot(&self, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<Box<dyn TextureSlot>>;

	/// Takes an id that is never given back; see [`create_texture_slot`](Self::create_texture_slot) for one that is.
	fn write_texture_descriptor(&self, view: &dyn View2, sampler: &dyn Sampler2) -> u32;
	fn update_texture_descriptor(&self, id: u32, view: &dyn View2, sampler: &dyn Sampler2);

	fn import_external_texture(
		&self,
		handle: ExternalMemoryHandle,
		allocation_size: u64,
		width: u32,
		height: u32,
		format: Format,
		existing_texture_id: Option<u32>,
	) -> RhiResult<Box<dyn ImportedTexture>>;

	fn adapter_luid(&self) -> Option<[u8; 8]> {
		None
	}

	/// Names the GPU and driver that saved pipeline data fits, without path separators; None where nothing can be saved.
	fn pipeline_cache_key(&self) -> Option<String> {
		None
	}

	fn pipeline_cache_data(&self) -> Option<Vec<u8>> {
		None
	}

	/// Returns false when the data does not fit this GPU and driver.
	fn load_pipeline_cache(&self, data: &[u8]) -> bool {
		let _ = data;
		false
	}
}
