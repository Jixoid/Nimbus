// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#[cfg(unix)]
use std::os::unix::io::RawFd;
use std::sync::Arc;

use ash::vk;
pub use nimbus_rhi::ExternalMemoryHandle;
use nimbus_rhi::{CommandManager, Format, ImportedTexture, MsaaSamples, RhiError, RhiResult};

use crate::command::VkCommand;
#[cfg(any(unix, windows))]
use crate::convert::to_vk_format;
#[cfg(any(unix, windows))]
use crate::manager::VkDevice;
use crate::manager::DeviceCompat;
use crate::render_target::VkRenderTarget;


pub const EXTERNAL_SHARED_IMAGE_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
	vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw() | vk::ImageUsageFlags::SAMPLED.as_raw() | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

#[cfg(any(unix, windows))]
const fn platform_handle_type() -> vk::ExternalMemoryHandleTypeFlags {
	#[cfg(unix)]
	{
		vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD
	}
	#[cfg(windows)]
	{
		vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32
	}
}


pub struct ImportedExternalTexture {
	device: ash::Device,
	image: vk::Image,
	memory: vk::DeviceMemory,
	view: vk::ImageView,
	sampler: vk::Sampler,
	texture_id: u32,
	width: u32,
	height: u32,
	format: Format,
}

unsafe impl Send for ImportedExternalTexture {}
unsafe impl Sync for ImportedExternalTexture {}

impl ImportedExternalTexture {
	#[cfg(any(unix, windows))]
	pub fn import(
		vk_device: &VkDevice,
		handle: ExternalMemoryHandle,
		allocation_size: u64,
		width: u32,
		height: u32,
		format: Format,
		existing_texture_id: Option<u32>,
	) -> RhiResult<Self> {
		let vk_dev = vk_device.device();
		let vk_format = to_vk_format(format);
		let handle_type = import_handle_type(handle);

		let mut ext_image_info = vk::ExternalMemoryImageCreateInfo::default().handle_types(handle_type);

		let image_info = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.format(vk_format)
			.extent(vk::Extent3D {
				width: width.max(1),
				height: height.max(1),
				depth: 1,
			})
			.mip_levels(1)
			.array_layers(1)
			.samples(vk::SampleCountFlags::TYPE_1)
			.tiling(vk::ImageTiling::OPTIMAL)
			.usage(EXTERNAL_SHARED_IMAGE_USAGE)
			.sharing_mode(vk::SharingMode::EXCLUSIVE)
			.initial_layout(vk::ImageLayout::UNDEFINED)
			.push_next(&mut ext_image_info);

		let image = unsafe {
			vk_dev
				.create_image(&image_info, None)
				.map_err(|e| RhiError::ResourceCreation(format!("Failed to create imported image: {e}")))?
		};

		let mem_reqs = unsafe { vk_dev.get_image_memory_requirements(image) };
		let mem_props = unsafe {
			vk_device
				.instance()
				.get_physical_device_memory_properties(vk_device.physical_device())
		};

		#[cfg(unix)]
		let handle_type_bits = u32::MAX;
		#[cfg(windows)]
		let handle_type_bits = match handle {
			ExternalMemoryHandle::OpaqueWin32(_) => u32::MAX,
			ExternalMemoryHandle::D3D12Resource(h) => {
				let ext_win32 = ash::khr::external_memory_win32::Device::new(vk_device.instance(), vk_dev);
				let mut props = vk::MemoryWin32HandlePropertiesKHR::default();
				let res = unsafe { ext_win32.get_memory_win32_handle_properties(handle_type, h as vk::HANDLE, &mut props) };
				if let Err(e) = res {
					unsafe { vk_dev.destroy_image(image, None) };
					return Err(RhiError::ResourceCreation(format!(
						"D3D12 shared handle is not importable on this Vulkan device (different GPU?): {e}"
					)));
				}
				props.memory_type_bits
			}
		};

		let mem_type_index = find_memory_type(
			&mem_props,
			mem_reqs.memory_type_bits & handle_type_bits,
			vk::MemoryPropertyFlags::DEVICE_LOCAL,
		)
		.ok_or_else(|| {
			unsafe { vk_dev.destroy_image(image, None) };
			RhiError::ResourceCreation("No compatible DEVICE_LOCAL memory type for imported image".into())
		})?;

		let mut dedicated_info = vk::MemoryDedicatedAllocateInfo::default().image(image);

		#[cfg(unix)]
		let mut import_fd_info = match handle {
			ExternalMemoryHandle::OpaqueFd(fd) => vk::ImportMemoryFdInfoKHR::default()
				.handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD)
				.fd(fd),
		};

		#[cfg(windows)]
		let mut import_win32_info = match handle {
			ExternalMemoryHandle::OpaqueWin32(h) | ExternalMemoryHandle::D3D12Resource(h) => vk::ImportMemoryWin32HandleInfoKHR::default()
				.handle_type(handle_type)
				.handle(h as vk::HANDLE),
		};

		// D3D12 resources are sized by the driver; the exporter's allocation info may not match Vulkan's requirements.
		#[cfg(windows)]
		let allocation_size = match handle {
			ExternalMemoryHandle::D3D12Resource(_) => mem_reqs.size,
			ExternalMemoryHandle::OpaqueWin32(_) => allocation_size.max(mem_reqs.size),
		};
		#[cfg(unix)]
		let allocation_size = allocation_size.max(mem_reqs.size);

		let alloc_info = vk::MemoryAllocateInfo::default()
			.allocation_size(allocation_size)
			.memory_type_index(mem_type_index)
			.push_next(&mut dedicated_info);

		#[cfg(unix)]
		let alloc_info = alloc_info.push_next(&mut import_fd_info);
		#[cfg(windows)]
		let alloc_info = alloc_info.push_next(&mut import_win32_info);

		let memory = unsafe {
			vk_dev.allocate_memory(&alloc_info, None).map_err(|e| {
				vk_dev.destroy_image(image, None);
				RhiError::ResourceCreation(format!("Failed to import external memory handle: {e}"))
			})?
		};

		if let Err(e) = unsafe { vk_dev.bind_image_memory(image, memory, 0) } {
			unsafe {
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
			}
			return Err(RhiError::ResourceCreation(format!("Failed to bind imported image memory: {e}")));
		}

		let view_info = vk::ImageViewCreateInfo::default()
			.image(image)
			.view_type(vk::ImageViewType::TYPE_2D)
			.format(vk_format)
			.subresource_range(vk::ImageSubresourceRange {
				aspect_mask: vk::ImageAspectFlags::COLOR,
				base_mip_level: 0,
				level_count: 1,
				base_array_layer: 0,
				layer_count: 1,
			});

		let view = unsafe {
			vk_dev.create_image_view(&view_info, None).map_err(|e| {
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
				RhiError::ResourceCreation(format!("Failed to create imported image view: {e}"))
			})?
		};

		let sampler_info = vk::SamplerCreateInfo::default()
			.mag_filter(vk::Filter::LINEAR)
			.min_filter(vk::Filter::LINEAR)
			.mipmap_mode(vk::SamplerMipmapMode::LINEAR)
			.address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
			.max_lod(1.0);

		let sampler = unsafe {
			vk_dev.create_sampler(&sampler_info, None).map_err(|e| {
				vk_dev.destroy_image_view(view, None);
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
				RhiError::ResourceCreation(format!("Failed to create imported sampler: {e}"))
			})?
		};

		let texture_id = match existing_texture_id {
			Some(id) => {
				vk_device.update_raw_texture_descriptor(id, view, sampler);
				id
			}
			None => vk_device.write_raw_texture_descriptor(view, sampler).inspect_err(|_| unsafe {
				vk_dev.destroy_sampler(sampler, None);
				vk_dev.destroy_image_view(view, None);
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
			})?,
		};

		Ok(Self {
			device: vk_dev.clone(),
			image,
			memory,
			view,
			sampler,
			texture_id,
			width,
			height,
			format,
		})
	}

	#[cfg(unix)]
	pub fn import_opaque_fd(
		vk_device: &VkDevice,
		fd: RawFd,
		allocation_size: u64,
		width: u32,
		height: u32,
		format: Format,
		existing_texture_id: Option<u32>,
	) -> RhiResult<Self> {
		Self::import(
			vk_device,
			ExternalMemoryHandle::OpaqueFd(fd),
			allocation_size,
			width,
			height,
			format,
			existing_texture_id,
		)
	}

	#[cfg(windows)]
	pub fn import_opaque_win32(
		vk_device: &VkDevice,
		handle: isize,
		allocation_size: u64,
		width: u32,
		height: u32,
		format: Format,
		existing_texture_id: Option<u32>,
	) -> RhiResult<Self> {
		Self::import(
			vk_device,
			ExternalMemoryHandle::OpaqueWin32(handle),
			allocation_size,
			width,
			height,
			format,
			existing_texture_id,
		)
	}

	pub fn texture_id(&self) -> u32 {
		self.texture_id
	}

	pub fn image(&self) -> vk::Image {
		self.image
	}

	pub fn width(&self) -> u32 {
		self.width
	}

	pub fn height(&self) -> u32 {
		self.height
	}

	pub fn format(&self) -> Format {
		self.format
	}

	pub fn transition_to_shader_read(&self, cmd_manager: &dyn CommandManager) -> RhiResult<()> {
		let cmd = cmd_manager.allocate_graphics_command()?;
		let cmd_handle = (*cmd)
			.as_any()
			.downcast_ref::<VkCommand>()
			.ok_or_else(|| RhiError::BackendError("Invalid Command backend type".into()))?
			.handle();
		let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

		unsafe {
			self
				.device
				.begin_command_buffer(cmd_handle, &begin_info)
				.map_err(|e| RhiError::BackendError(format!("begin_command_buffer failed: {e}")))?;

			let barrier = vk::ImageMemoryBarrier::default()
				.src_access_mask(vk::AccessFlags::empty())
				.dst_access_mask(vk::AccessFlags::SHADER_READ)
				.old_layout(vk::ImageLayout::UNDEFINED)
				.new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
				.src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
				.image(self.image)
				.subresource_range(vk::ImageSubresourceRange {
					aspect_mask: vk::ImageAspectFlags::COLOR,
					base_mip_level: 0,
					level_count: 1,
					base_array_layer: 0,
					layer_count: 1,
				});

			self.device.cmd_pipeline_barrier(
				cmd_handle,
				vk::PipelineStageFlags::TOP_OF_PIPE,
				vk::PipelineStageFlags::FRAGMENT_SHADER,
				vk::DependencyFlags::empty(),
				&[],
				&[],
				&[barrier],
			);

			self
				.device
				.end_command_buffer(cmd_handle)
				.map_err(|e| RhiError::BackendError(format!("end_command_buffer failed: {e}")))?;
		}

		cmd_manager.submit_sync(cmd.as_ref());
		Ok(())
	}
}

impl ImportedTexture for ImportedExternalTexture {
	fn texture_id(&self) -> u32 {
		self.texture_id
	}

	fn width(&self) -> u32 {
		self.width
	}

	fn height(&self) -> u32 {
		self.height
	}

	fn format(&self) -> Format {
		self.format
	}

	fn transition_to_shader_read(&self, cmd_manager: &dyn CommandManager) -> RhiResult<()> {
		ImportedExternalTexture::transition_to_shader_read(self, cmd_manager)
	}
}

impl Drop for ImportedExternalTexture {
	fn drop(&mut self) {
		unsafe {
			let _ = self.device.device_wait_idle();
			self.device.destroy_sampler(self.sampler, None);
			self.device.destroy_image_view(self.view, None);
			self.device.destroy_image(self.image, None);
			self.device.free_memory(self.memory, None);
		}
	}
}


pub struct ExportableImage {
	device: ash::Device,
	compat: Arc<DeviceCompat>,
	image: vk::Image,
	memory: vk::DeviceMemory,
	view: vk::ImageView,
	allocation_size: u64,
	width: u32,
	height: u32,
	format: Format,
}

unsafe impl Send for ExportableImage {}
unsafe impl Sync for ExportableImage {}

impl ExportableImage {
	#[cfg(any(unix, windows))]
	pub fn new(vk_device: &VkDevice, width: u32, height: u32, format: Format) -> RhiResult<Self> {
		let vk_dev = vk_device.device();
		let vk_format = to_vk_format(format);
		let width = width.max(1);
		let height = height.max(1);
		let handle_type = platform_handle_type();

		let mut ext_image_info = vk::ExternalMemoryImageCreateInfo::default().handle_types(handle_type);

		let image_info = vk::ImageCreateInfo::default()
			.image_type(vk::ImageType::TYPE_2D)
			.format(vk_format)
			.extent(vk::Extent3D { width, height, depth: 1 })
			.mip_levels(1)
			.array_layers(1)
			.samples(vk::SampleCountFlags::TYPE_1)
			.tiling(vk::ImageTiling::OPTIMAL)
			.usage(EXTERNAL_SHARED_IMAGE_USAGE)
			.sharing_mode(vk::SharingMode::EXCLUSIVE)
			.initial_layout(vk::ImageLayout::UNDEFINED)
			.push_next(&mut ext_image_info);

		let image = unsafe {
			vk_dev
				.create_image(&image_info, None)
				.map_err(|e| RhiError::ResourceCreation(format!("Failed to create exportable image: {e}")))?
		};

		let mem_reqs = unsafe { vk_dev.get_image_memory_requirements(image) };
		let mem_props = unsafe {
			vk_device
				.instance()
				.get_physical_device_memory_properties(vk_device.physical_device())
		};

		let mem_type_index =
			find_memory_type(&mem_props, mem_reqs.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL).ok_or_else(|| {
				unsafe { vk_dev.destroy_image(image, None) };
				RhiError::ResourceCreation("No compatible DEVICE_LOCAL memory type for exportable image".into())
			})?;

		let mut export_info = vk::ExportMemoryAllocateInfo::default().handle_types(handle_type);
		let mut dedicated_info = vk::MemoryDedicatedAllocateInfo::default().image(image);

		let alloc_info = vk::MemoryAllocateInfo::default()
			.allocation_size(mem_reqs.size)
			.memory_type_index(mem_type_index)
			.push_next(&mut export_info)
			.push_next(&mut dedicated_info);

		let memory = unsafe {
			vk_dev.allocate_memory(&alloc_info, None).map_err(|e| {
				vk_dev.destroy_image(image, None);
				RhiError::ResourceCreation(format!("Failed to allocate exportable memory: {e}"))
			})?
		};

		if let Err(e) = unsafe { vk_dev.bind_image_memory(image, memory, 0) } {
			unsafe {
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
			}
			return Err(RhiError::ResourceCreation(format!("Failed to bind exportable image memory: {e}")));
		}

		let view_info = vk::ImageViewCreateInfo::default()
			.image(image)
			.view_type(vk::ImageViewType::TYPE_2D)
			.format(vk_format)
			.subresource_range(vk::ImageSubresourceRange {
				aspect_mask: vk::ImageAspectFlags::COLOR,
				base_mip_level: 0,
				level_count: 1,
				base_array_layer: 0,
				layer_count: 1,
			});

		let view = unsafe {
			vk_dev.create_image_view(&view_info, None).map_err(|e| {
				vk_dev.destroy_image(image, None);
				vk_dev.free_memory(memory, None);
				RhiError::ResourceCreation(format!("Failed to create exportable image view: {e}"))
			})?
		};

		Ok(Self {
			device: vk_dev.clone(),
			compat: vk_device.compat().clone(),
			image,
			memory,
			view,
			allocation_size: mem_reqs.size,
			width,
			height,
			format,
		})
	}

	#[cfg(any(unix, windows))]
	pub fn export_handle(&self, vk_device: &VkDevice) -> RhiResult<ExternalMemoryHandle> {
		#[cfg(unix)]
		{
			let ext_fd = ash::khr::external_memory_fd::Device::new(vk_device.instance(), vk_device.device());
			let get_fd_info = vk::MemoryGetFdInfoKHR::default()
				.memory(self.memory)
				.handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);

			let fd = unsafe {
				ext_fd
					.get_memory_fd(&get_fd_info)
					.map_err(|e| RhiError::BackendError(format!("Failed to export memory fd: {e}")))?
			};
			Ok(ExternalMemoryHandle::OpaqueFd(fd))
		}

		#[cfg(windows)]
		{
			let ext_win32 = ash::khr::external_memory_win32::Device::new(vk_device.instance(), vk_device.device());
			let get_info = vk::MemoryGetWin32HandleInfoKHR::default()
				.memory(self.memory)
				.handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32);

			let handle = unsafe {
				ext_win32
					.get_memory_win32_handle(&get_info)
					.map_err(|e| RhiError::BackendError(format!("Failed to export win32 handle: {e}")))?
			};
			Ok(ExternalMemoryHandle::OpaqueWin32(handle))
		}
	}

	#[cfg(unix)]
	pub fn export_fd(&self, vk_device: &VkDevice) -> RhiResult<RawFd> {
		match self.export_handle(vk_device)? {
			ExternalMemoryHandle::OpaqueFd(fd) => Ok(fd),
		}
	}

	#[cfg(windows)]
	pub fn export_win32_handle(&self, vk_device: &VkDevice) -> RhiResult<isize> {
		match self.export_handle(vk_device)? {
			ExternalMemoryHandle::OpaqueWin32(handle) => Ok(handle),
			ExternalMemoryHandle::D3D12Resource(_) => Err(RhiError::BackendError("Unexpected D3D12 handle from Vulkan export".into())),
		}
	}

	pub fn as_render_target(&self, depth_image: vk::Image, depth_view: vk::ImageView, depth_format: Format) -> VkRenderTarget {
		VkRenderTarget {
			color_image: self.image,
			color_view: self.view,
			resolve_image: vk::Image::null(),
			resolve_view: vk::ImageView::null(),
			color_format: self.format,
			depth_image,
			depth_view,
			resolve_depth_image: vk::Image::null(),
			resolve_depth_view: vk::ImageView::null(),
			depth_format,
			extent: vk::Extent2D {
				width: self.width,
				height: self.height,
			},
			final_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
			samples: MsaaSamples::Off,
		}
	}

	pub fn allocation_size(&self) -> u64 {
		self.allocation_size
	}

	pub fn width(&self) -> u32 {
		self.width
	}

	pub fn height(&self) -> u32 {
		self.height
	}

	pub fn format(&self) -> Format {
		self.format
	}

	pub fn image(&self) -> vk::Image {
		self.image
	}

	pub fn view(&self) -> vk::ImageView {
		self.view
	}
}

impl Drop for ExportableImage {
	fn drop(&mut self) {
		unsafe {
			let _ = self.device.device_wait_idle();
			self.compat.render_pass_cache.forget_view(&self.device, self.view);
			self.device.destroy_image_view(self.view, None);
			self.device.destroy_image(self.image, None);
			self.device.free_memory(self.memory, None);
		}
	}
}


#[cfg(any(unix, windows))]
fn import_handle_type(handle: ExternalMemoryHandle) -> vk::ExternalMemoryHandleTypeFlags {
	match handle {
		#[cfg(unix)]
		ExternalMemoryHandle::OpaqueFd(_) => vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD,
		#[cfg(windows)]
		ExternalMemoryHandle::OpaqueWin32(_) => vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32,
		#[cfg(windows)]
		ExternalMemoryHandle::D3D12Resource(_) => vk::ExternalMemoryHandleTypeFlags::D3D12_RESOURCE,
	}
}

#[cfg(any(unix, windows))]
fn find_memory_type(mem_props: &vk::PhysicalDeviceMemoryProperties, type_filter: u32, required: vk::MemoryPropertyFlags) -> Option<u32> {
	(0..mem_props.memory_type_count)
		.find(|&i| (type_filter & (1 << i)) != 0 && mem_props.memory_types[i as usize].property_flags.contains(required))
}
