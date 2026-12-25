// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use crate::{Buffer, IndexType, PipelineGraphics, ShaderStage};


pub trait RecordGraphics {
	// Viewport & Scissor
	fn set_viewport(&mut self, x: f32, y: f32, width: f32, height: f32, min_depth: f32, max_depth: f32);
	fn set_scissor(&mut self, x: i32, y: i32, width: u32, height: u32);

	fn set_viewport_and_scissor(&mut self, width: u32, height: u32) {
		self.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
		self.set_scissor(0, 0, width, height);
	}

	// Pipeline
	fn bind_pipeline(&mut self, pipeline: &dyn PipelineGraphics);

	// Descriptor Heap
	fn bind_descriptor_heap(
		&mut self,
		resource_heap: Option<&dyn Buffer>,
		sampler_heap: Option<&dyn Buffer>,
		resource_size: u64,
		sampler_size: u64,
	);

	/// Makes a texture the one that shaders sample where the device has no [`texture_array`](crate::Device::texture_array).
	/// Call it after `bind_pipeline`; it does nothing on other devices.
	fn bind_texture(&mut self, id: u32);

	// Push Constant
	fn push_constant_bytes(&mut self, stage: ShaderStage, offset: u32, bytes: &[u8]);

	// Vertex & Index Buffer
	fn bind_vertex_buffer(&mut self, slot: u32, buffer: &dyn Buffer, offset: u64);
	fn bind_index_buffer(&mut self, buffer: &dyn Buffer, offset: u64, index_type: IndexType);

	// Draw
	fn draw(&mut self, vertex_count: u32, instance_count: u32, first_vertex: u32, first_instance: u32);
	fn draw_indexed(&mut self, index_count: u32, instance_count: u32, first_index: u32, vertex_offset: i32, first_instance: u32);
}

impl dyn RecordGraphics + '_ {
	pub fn push_constant<T: Copy>(&mut self, stage: ShaderStage, offset: u32, value: &T) {
		let size = std::mem::size_of::<T>();
		let ptr = value as *const T as *const u8;
		let slice = unsafe { std::slice::from_raw_parts(ptr, size) };
		self.push_constant_bytes(stage, offset, slice);
	}
}
