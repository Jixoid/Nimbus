// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_rhi::{Allocator, CommandManager, Device, PipelineManager, Uploader};

use crate::app::PreRenderRhi;


/// What the windows of an application draw with. The device goes last: the others use it.
pub(crate) struct Gpu {
	pub uploader: Arc<dyn Uploader>,
	pub cmd_manager: Arc<dyn CommandManager>,
	pub pipeline_manager: Arc<dyn PipelineManager>,
	pub allocator: Arc<dyn Allocator>,
	pub device: Arc<dyn Device>,
}

impl Gpu {
	pub fn pre_render(&self) -> PreRenderRhi<'_> {
		PreRenderRhi {
			device: self.device.as_ref(),
			allocator: self.allocator.as_ref(),
			pipeline_manager: self.pipeline_manager.as_ref(),
			cmd_manager: self.cmd_manager.as_ref(),
			uploader: self.uploader.as_ref(),
		}
	}

	/// Draws with Vulkan: the one behind this function, or else the one of the system.
	#[cfg(not(target_arch = "wasm32"))]
	pub fn open(vulkan: Option<ash::vk::PFN_vkGetInstanceProcAddr>) -> Result<Self, String> {
		let entry = match vulkan {
			Some(get_instance_proc_addr) => unsafe { ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr }) },
			None => unsafe { ash::Entry::load() }.map_err(|e| format!("Failed to open Vulkan: {e}"))?,
		};
		let mut device = nimbus_rhi_vk::VkDevice::new_with_entry(entry, "Nimbus Application", 0, 1, 0, 0, cfg!(debug_assertions))
			.map_err(|e| format!("Failed to initialize RHI device: {e}"))?;
		let allocator: Arc<dyn Allocator> = Arc::new(device.create_allocator());
		let pipeline_manager = Arc::new(device.create_pipeline_manager());
		let cmd_manager: Arc<dyn CommandManager> = Arc::new(
			device
				.create_command_manager()
				.map_err(|e| format!("Failed to create RHI command manager: {e}"))?,
		);
		let uploader = Arc::new(device.create_uploader(allocator.clone(), cmd_manager.clone()));
		device.init_descriptor_heap(allocator.as_ref());
		Ok(Self {
			uploader,
			cmd_manager,
			pipeline_manager,
			allocator,
			device: Arc::new(device),
		})
	}

	/// Draws with the WebGPU of the browser.
	#[cfg(target_arch = "wasm32")]
	pub async fn open() -> Result<Self, String> {
		let device = nimbus_rhi_wgpu::WgpuDevice::new().await.map_err(|e| {
			nimbus_except::nimbus_error!("{e}");
			"This browser cannot draw the application: it needs WebGPU.".to_string()
		})?;
		Ok(Self {
			uploader: Arc::new(device.create_uploader()),
			cmd_manager: Arc::new(device.create_command_manager()),
			pipeline_manager: Arc::new(device.create_pipeline_manager()),
			allocator: Arc::new(device.create_allocator()),
			device: Arc::new(device),
		})
	}
}
