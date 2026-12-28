// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex};
use ash::vk;

use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, BufferBuilder, BufferUsage, Command, CommandManager, RhiError, RhiResult, UploadBufferBuilder,
	UploadImage2Builder, Uploader,
};

use crate::command::{VkCommand, cmd_barriers};
use crate::manager::DeviceCompat;
use crate::object::{VkBuffer, VkImage2};


#[derive(Clone)]
pub struct VkUploader {
	device: ash::Device,
	compat: Arc<DeviceCompat>,
	allocator: Arc<dyn Allocator>,
	command_manager: Arc<dyn CommandManager>,
	/// Every upload waits for the GPU, so one command buffer serves them all.
	command: Arc<Mutex<Option<Box<dyn Command>>>>,
}

unsafe impl Send for VkUploader {}
unsafe impl Sync for VkUploader {}

impl VkUploader {
	pub fn new(
		device: &ash::Device,
		compat: Arc<DeviceCompat>,
		allocator: Arc<dyn Allocator>,
		command_manager: Arc<dyn CommandManager>,
	) -> Self {
		Self {
			device: device.clone(),
			compat,
			allocator,
			command_manager,
			command: Arc::new(Mutex::new(None)),
		}
	}

	fn submit(&self, record: impl FnOnce(vk::CommandBuffer)) -> RhiResult<()> {
		let mut slot = self.command.lock().unwrap();
		let cmd = match &mut *slot {
			Some(cmd) => cmd,
			empty => empty.insert(self.command_manager.allocate_graphics_command()?),
		};
		let handle = (**cmd)
			.as_any()
			.downcast_ref::<VkCommand>()
			.expect("Invalid Command backend type")
			.handle();

		cmd.begin();
		record(handle);
		cmd.end();
		self.command_manager.submit_sync(cmd.as_ref());
		Ok(())
	}
}

impl Uploader for VkUploader {
	fn upload_buffer(&self, desc: UploadBufferBuilder) {
		if desc.src.is_empty() {
			return;
		}

		if desc.dest.write_bytes(0, desc.src).is_ok() {
			desc.dest.flush(0..desc.src.len() as u64);
			return;
		}

		let dst_buf = (*desc.dest)
			.as_any()
			.downcast_ref::<VkBuffer>()
			.expect("Invalid Buffer backend type");

		let mut staging = self.allocator.alloc_buffer(
			BufferBuilder::new(desc.src.len() as u64)
				.usage(BufferUsage::TransferSrc)
				.create(AllocationCreate::HostSequentialWrite)
				.location(AllocationLocation::PreferHost),
		);
		staging.write_bytes(0, desc.src).expect("Failed to write staging buffer");

		let staging_vk = (*staging)
			.as_any()
			.downcast_ref::<VkBuffer>()
			.expect("Invalid staging Buffer backend type");

		self
			.submit(|cmd_handle| {
				let region = vk::BufferCopy::default().src_offset(0).dst_offset(0).size(desc.src.len() as u64);
				unsafe {
					self
						.device
						.cmd_copy_buffer(cmd_handle, staging_vk.handle(), dst_buf.handle(), &[region]);
				}
			})
			.expect("Failed to allocate upload command buffer");
	}

	fn try_upload_image2(&self, desc: UploadImage2Builder) -> RhiResult<()> {
		if desc.src.is_empty() {
			return Ok(());
		}

		let (width, height) = desc.dest.extent();
		// What is in the image only stays if the old layout is told.
		let (rows, old_layout) = match desc.rows {
			Some(rows) => (rows, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
			None => (0..height, vk::ImageLayout::UNDEFINED),
		};
		if rows.is_empty() || rows.end > height {
			return Err(RhiError::BackendError(format!("The rows {rows:?} are not in a {width}x{height} image")));
		}
		let dst_img = (*desc.dest)
			.as_any()
			.downcast_ref::<VkImage2>()
			.expect("Invalid Image2 backend type");

		let mut staging = self.allocator.try_alloc_buffer(
			BufferBuilder::new(desc.src.len() as u64)
				.usage(BufferUsage::TransferSrc)
				.create(AllocationCreate::HostSequentialWrite)
				.location(AllocationLocation::PreferHost),
		)?;
		staging.write_bytes(0, desc.src)?;

		let staging_vk = (*staging)
			.as_any()
			.downcast_ref::<VkBuffer>()
			.expect("Invalid staging Buffer backend type");

		self.submit(|cmd_handle| {
			let barrier_to_dst = vk::ImageMemoryBarrier2::default()
				// An earlier frame may still be sampling the image.
				.src_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::VERTEX_SHADER)
				.src_access_mask(vk::AccessFlags2::NONE)
				.dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
				.dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
				.old_layout(old_layout)
				.new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
				.image(dst_img.handle())
				.subresource_range(vk::ImageSubresourceRange {
					aspect_mask: vk::ImageAspectFlags::COLOR,
					base_mip_level: 0,
					level_count: 1,
					base_array_layer: 0,
					layer_count: 1,
				});

			cmd_barriers(
				&self.device,
				cmd_handle,
				&self.compat,
				&[],
				&[barrier_to_dst],
				vk::DependencyFlags::empty(),
			);

			let region = vk::BufferImageCopy::default()
				.buffer_offset(0)
				.buffer_row_length(0)
				.buffer_image_height(0)
				.image_subresource(vk::ImageSubresourceLayers {
					aspect_mask: vk::ImageAspectFlags::COLOR,
					mip_level: 0,
					base_array_layer: 0,
					layer_count: 1,
				})
				.image_offset(vk::Offset3D { x: 0, y: rows.start as i32, z: 0 })
				.image_extent(vk::Extent3D { width, height: rows.end - rows.start, depth: 1 });

			unsafe {
				self.device.cmd_copy_buffer_to_image(
					cmd_handle,
					staging_vk.handle(),
					dst_img.handle(),
					vk::ImageLayout::TRANSFER_DST_OPTIMAL,
					&[region],
				);
			}

			let barrier_to_shader = vk::ImageMemoryBarrier2::default()
				.src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
				.src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
				.dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::VERTEX_SHADER)
				.dst_access_mask(vk::AccessFlags2::SHADER_READ)
				.old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
				.new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
				.image(dst_img.handle())
				.subresource_range(vk::ImageSubresourceRange {
					aspect_mask: vk::ImageAspectFlags::COLOR,
					base_mip_level: 0,
					level_count: 1,
					base_array_layer: 0,
					layer_count: 1,
				});

			cmd_barriers(
				&self.device,
				cmd_handle,
				&self.compat,
				&[],
				&[barrier_to_shader],
				vk::DependencyFlags::empty(),
			);
		})
	}
}
