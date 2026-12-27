// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;
use raw_window_handle::{DisplayHandle, WindowHandle};

use nimbus_except::*;
use nimbus_rhi::{
	Allocator, Buffer, Device, ExternalMemoryHandle, Format, ImportedTexture, Queue, QueueGroup, RenderTarget, RenderTargetBuilder, RhiError,
	RhiResult, Sampler2, Surface, Swapchain, TextureSlot, View2,
};

use crate::command::PushPool;
use crate::texture::TextureHeap;
use crate::{
	WgpuAllocator, WgpuCommandManager, WgpuPipelineManager, WgpuRenderTarget, WgpuSurface, WgpuSwapchain, WgpuTextureSlot, WgpuUploader,
};


pub struct DeviceInner {
	pub(crate) instance: wgpu::Instance,
	pub(crate) adapter: wgpu::Adapter,
	pub(crate) device: wgpu::Device,
	pub(crate) queue: wgpu::Queue,
	pub(crate) textures: TextureHeap,
	pub(crate) push: PushPool,
	pub(crate) pipeline_layout: wgpu::PipelineLayout,
	main_q: Queue,
	all_q: QueueGroup,
}

#[derive(Clone)]
pub struct WgpuDevice {
	inner: Arc<DeviceInner>,
}

impl WgpuDevice {
	/// A browser gives the device only after the caller has returned to it.
	pub async fn new() -> RhiResult<Self> {
		let failed = |what: &str, e: &dyn std::fmt::Display| RhiError::InitializationFailed(format!("{what}: {e}"));
		let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
		let adapter = instance
			.request_adapter(&wgpu::RequestAdapterOptions::default())
			.await
			.map_err(|e| failed("WebGPU is not available", &e))?;
		let (device, queue) = adapter
			.request_device(&wgpu::DeviceDescriptor {
				label: Some("Nimbus"),
				// The canvas may be larger than the default limits allow.
				required_limits: wgpu::Limits {
					max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
					..Default::default()
				},
				..Default::default()
			})
			.await
			.map_err(|e| failed("the GPU device cannot be opened", &e))?;
		device.on_uncaptured_error(Arc::new(|e: wgpu::Error| nimbus_error!("WebGPU: {e}")));

		let info = adapter.get_info();
		nimbus_log!("Device initialized: {} ({:?}, {:?})", info.name, info.device_type, info.backend);

		let textures = TextureHeap::new(&device);
		let push = PushPool::new(&device);
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
			label: Some("Nimbus"),
			bind_group_layouts: &[Some(&textures.layout), None, None, Some(&push.layout)],
			immediate_size: 0,
		});
		let mut all_q = QueueGroup::new();
		all_q.add_primary(Queue::new(0));
		Ok(Self {
			inner: Arc::new(DeviceInner {
				instance,
				adapter,
				device,
				queue,
				textures,
				push,
				pipeline_layout,
				main_q: Queue::new(0),
				all_q,
			}),
		})
	}

	pub(crate) fn inner(&self) -> &DeviceInner {
		&self.inner
	}

	pub fn device(&self) -> &wgpu::Device {
		&self.inner.device
	}

	pub fn queue(&self) -> &wgpu::Queue {
		&self.inner.queue
	}

	pub fn create_allocator(&self) -> WgpuAllocator {
		WgpuAllocator { device: self.clone() }
	}

	pub fn create_command_manager(&self) -> WgpuCommandManager {
		WgpuCommandManager { device: self.clone() }
	}

	pub fn create_pipeline_manager(&self) -> WgpuPipelineManager {
		WgpuPipelineManager { device: self.clone() }
	}

	pub fn create_uploader(&self) -> WgpuUploader {
		WgpuUploader { device: self.clone() }
	}
}

impl Device for WgpuDevice {
	fn wait_idle(&self) {
		#[cfg(not(target_arch = "wasm32"))]
		if let Err(e) = self.inner.device.poll(wgpu::PollType::wait_indefinitely()) {
			nimbus_error!("Waiting for the GPU failed: {e}");
		}
	}

	fn main_q(&self) -> &Queue {
		&self.inner.main_q
	}

	fn graphic_q(&self) -> &QueueGroup {
		&self.inner.all_q
	}

	fn compute_q(&self) -> &QueueGroup {
		&self.inner.all_q
	}

	fn transfer_q(&self) -> &QueueGroup {
		&self.inner.all_q
	}

	fn descriptor_heap(&self) -> Option<&dyn Buffer> {
		None
	}

	fn init_descriptor_heap(&mut self, _alloc: &dyn Allocator) {}

	fn fini_descriptor_heap(&mut self) {}

	fn create_render_target(&self, desc: RenderTargetBuilder) -> Box<dyn RenderTarget> {
		Box::new(WgpuRenderTarget::from_builder(&desc))
	}

	fn create_surface(&self, window: WindowHandle<'_>, display: DisplayHandle<'_>) -> RhiResult<Box<dyn Surface>> {
		let target = wgpu::SurfaceTargetUnsafe::RawHandle {
			raw_display_handle: Some(display.as_raw()),
			raw_window_handle: window.as_raw(),
		};
		// SAFETY: as with every backend, the window has to outlive its surface.
		let surface = unsafe { self.inner.instance.create_surface_unsafe(target) };
		let surface = surface.map_err(|e| RhiError::SurfaceCreation(e.to_string()))?;
		Ok(Box::new(WgpuSurface {
			surface: Arc::new(surface),
		}))
	}

	fn create_swapchain(&self, surface: &dyn Surface, width: u32, height: u32, vsync: bool) -> RhiResult<Box<dyn Swapchain>> {
		let surface = surface
			.as_any()
			.downcast_ref::<WgpuSurface>()
			.ok_or_else(|| RhiError::SurfaceCreation("Invalid Surface backend type".into()))?;
		Ok(Box::new(WgpuSwapchain::new(self, surface, width, height, vsync)?))
	}

	fn texture_array(&self) -> bool {
		false
	}

	fn create_texture_slot(&self, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<Box<dyn TextureSlot>> {
		let id = self.inner.textures.insert(&self.inner.device, view, sampler)?;
		Ok(Box::new(WgpuTextureSlot { device: self.clone(), id }))
	}

	fn write_texture_descriptor(&self, view: &dyn View2, sampler: &dyn Sampler2) -> u32 {
		let id = self.inner.textures.insert(&self.inner.device, view, sampler);
		id.expect("RHI: failed to write texture descriptor")
	}

	fn update_texture_descriptor(&self, id: u32, view: &dyn View2, sampler: &dyn Sampler2) {
		let updated = self.inner.textures.update(&self.inner.device, id, view, sampler);
		updated.expect("RHI: failed to update texture descriptor");
	}

	fn import_external_texture(
		&self,
		_handle: ExternalMemoryHandle,
		_allocation_size: u64,
		_width: u32,
		_height: u32,
		_format: Format,
		_existing_texture_id: Option<u32>,
	) -> RhiResult<Box<dyn ImportedTexture>> {
		Err(RhiError::Unsupported("WebGPU cannot import textures of other programs".into()))
	}
}
