// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex};
use ash::vk::{self, Handle};

use nimbus_except::*;
use nimbus_rhi::{Command, Format, MsaaSamples, RenderTarget, RhiError, RhiResult, Surface, Swapchain};

use crate::command::VkCommand;
use crate::convert::from_vk_format;
use crate::manager::{DeviceCompat, DeviceInner};
use crate::render_target::VkRenderTarget;
use crate::sync::{VkFence, VkSemaphore};


const MAX_FRAMES_IN_FLIGHT: usize = 2;


pub struct VkSurface {
	device: Arc<DeviceInner>,
	handle: vk::SurfaceKHR,
}

unsafe impl Send for VkSurface {}
unsafe impl Sync for VkSurface {}

impl VkSurface {
	pub fn new(device: Arc<DeviceInner>, handle: vk::SurfaceKHR) -> Self {
		Self { device, handle }
	}

	pub fn vk_handle(&self) -> vk::SurfaceKHR {
		self.handle
	}
}

impl Drop for VkSurface {
	fn drop(&mut self) {
		if self.handle != vk::SurfaceKHR::null() {
			unsafe {
				self.device.surface_loader().destroy_surface(self.handle, None);
			}
			self.handle = vk::SurfaceKHR::null();
		}
	}
}

impl Surface for VkSurface {
	fn handle(&self) -> u64 {
		self.handle.as_raw()
	}
}


pub struct SwapchainInner {
	device: ash::Device,
	swapchain_loader: ash::khr::swapchain::Device,
	surface_loader: ash::khr::surface::Instance,
	physical_device: vk::PhysicalDevice,
	queue: vk::Queue,
	surface: vk::SurfaceKHR,
	swapchain: vk::SwapchainKHR,
	present_mode: vk::PresentModeKHR,
	vsync: bool,
	color_format: vk::Format,
	extent: vk::Extent2D,
	images: Vec<vk::Image>,
	image_views: Vec<vk::ImageView>,
	compat: Arc<DeviceCompat>,
}

unsafe impl Send for SwapchainInner {}
unsafe impl Sync for SwapchainInner {}

impl SwapchainInner {
	fn destroy_resources(&mut self) {
		for view in self.image_views.drain(..) {
			self.compat.render_pass_cache.forget_view(&self.device, view);
			unsafe {
				self.device.destroy_image_view(view, None);
			}
		}
	}
}

impl Drop for SwapchainInner {
	fn drop(&mut self) {
		self.destroy_resources();
		if self.swapchain != vk::SwapchainKHR::null() {
			unsafe {
				self.swapchain_loader.destroy_swapchain(self.swapchain, None);
			}
			self.swapchain = vk::SwapchainKHR::null();
		}
	}
}

pub struct VkSwapchain {
	inner: Arc<Mutex<SwapchainInner>>,
	targets: Vec<VkRenderTarget>,
	render_finished_semaphores: Vec<VkSemaphore>,
	image_available_semaphores: Vec<VkSemaphore>,
	in_flight_fences: Vec<VkFence>,
	current_frame: usize,
}

unsafe impl Send for VkSwapchain {}
unsafe impl Sync for VkSwapchain {}

impl VkSwapchain {
	#[allow(clippy::too_many_arguments)]
	pub fn new(
		instance: &ash::Instance,
		device: &ash::Device,
		surface_loader: ash::khr::surface::Instance,
		physical_device: vk::PhysicalDevice,
			queue: vk::Queue,
		surface: vk::SurfaceKHR,
		width: u32,
		height: u32,
		vsync: bool,
		compat: Arc<DeviceCompat>,
	) -> RhiResult<Self> {
		let swapchain_loader = ash::khr::swapchain::Device::new(instance, device);

		let caps = unsafe {
			surface_loader
				.get_physical_device_surface_capabilities(physical_device, surface)
				.map_err(|e| RhiError::BackendError(format!("Failed to get surface caps: {e}")))?
		};

		let formats = unsafe {
			surface_loader
				.get_physical_device_surface_formats(physical_device, surface)
				.map_err(|e| RhiError::BackendError(format!("Failed to get surface formats: {e}")))?
		};

		let selected_format = formats
			.iter()
			.find(|f| {
				(f.format == vk::Format::B8G8R8A8_UNORM || f.format == vk::Format::R8G8B8A8_UNORM)
					&& f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
			})
			.cloned()
			.unwrap_or(formats[0]);

		let pre_transform = select_pre_transform(&caps);
		let extent = select_swapchain_extent(&caps, pre_transform, width, height);

		let present_modes = unsafe {
			surface_loader
				.get_physical_device_surface_present_modes(physical_device, surface)
				.unwrap_or_default()
		};

		let present_mode = select_present_mode(vsync, &present_modes);
		let image_count = select_image_count(&caps, present_mode);

		let composite_alpha = select_composite_alpha(caps.supported_composite_alpha);
		let create_info = vk::SwapchainCreateInfoKHR::default()
			.surface(surface)
			.min_image_count(image_count)
			.image_format(selected_format.format)
			.image_color_space(selected_format.color_space)
			.image_extent(extent)
			.image_array_layers(1)
			.image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
			.image_sharing_mode(vk::SharingMode::EXCLUSIVE)
			.pre_transform(pre_transform)
			.composite_alpha(composite_alpha)
			.present_mode(present_mode)
			.clipped(true);

		let swapchain = unsafe {
			swapchain_loader
				.create_swapchain(&create_info, None)
				.map_err(|e| RhiError::BackendError(format!("Failed to create swapchain: {e}")))?
		};

		let images = unsafe {
			swapchain_loader
				.get_swapchain_images(swapchain)
				.map_err(|e| RhiError::BackendError(format!("Failed to get swapchain images: {e}")))?
		};

		let mut inner = SwapchainInner {
			device: device.clone(),
			swapchain_loader,
			surface_loader,
			physical_device,
			queue,
			surface,
			swapchain,
			present_mode,
			vsync,
			color_format: selected_format.format,
			extent,
			images,
			image_views: Vec::new(),
			compat,
		};

		let (targets, render_finished_semaphores) = Self::build_targets(&mut inner)?;

		let mut image_available_semaphores = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
		let mut in_flight_fences = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
		let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
		for _ in 0..MAX_FRAMES_IN_FLIGHT {
			let sem = unsafe {
				device
					.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
					.map_err(|e| RhiError::BackendError(format!("Failed to create semaphore: {e}")))?
			};
			let fence = unsafe {
				device
					.create_fence(&fence_info, None)
					.map_err(|e| RhiError::BackendError(format!("Failed to create fence: {e}")))?
			};
			image_available_semaphores.push(VkSemaphore::new(device, sem));
			in_flight_fences.push(VkFence::new(device, fence));
		}

		nimbus_log!(
			"Swapchain created: {}x{}, {} images",
			inner.extent.width,
			inner.extent.height,
			targets.len()
		);

		Ok(Self {
			inner: Arc::new(Mutex::new(inner)),
			targets,
			render_finished_semaphores,
			image_available_semaphores,
			in_flight_fences,
			current_frame: 0,
		})
	}

	fn build_targets(inner: &mut SwapchainInner) -> RhiResult<(Vec<VkRenderTarget>, Vec<VkSemaphore>)> {
		let mut targets = Vec::new();
		let mut semaphores = Vec::new();

		for img in &inner.images {
			let subresource_range = vk::ImageSubresourceRange::default()
				.aspect_mask(vk::ImageAspectFlags::COLOR)
				.base_mip_level(0)
				.level_count(1)
				.base_array_layer(0)
				.layer_count(1);

			let view_info = vk::ImageViewCreateInfo::default()
				.image(*img)
				.view_type(vk::ImageViewType::TYPE_2D)
				.format(inner.color_format)
				.subresource_range(subresource_range);

			let view = unsafe {
				inner
					.device
					.create_image_view(&view_info, None)
					.map_err(|e| RhiError::BackendError(format!("Failed to create image view: {e}")))?
			};
			inner.image_views.push(view);
		}

		for i in 0..inner.images.len() {
			let sem = unsafe {
				inner
					.device
					.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
					.map_err(|e| RhiError::BackendError(format!("Failed to create semaphore: {e}")))?
			};
			semaphores.push(VkSemaphore::new(&inner.device, sem));

			let target = VkRenderTarget {
				color_image: inner.images[i],
				color_view: inner.image_views[i],
				resolve_image: vk::Image::null(),
				resolve_view: vk::ImageView::null(),
				color_format: from_vk_format(inner.color_format),
				depth_image: vk::Image::null(),
				depth_view: vk::ImageView::null(),
				resolve_depth_image: vk::Image::null(),
				resolve_depth_view: vk::ImageView::null(),
				depth_format: Format::Undefined,
				extent: inner.extent,
				final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
				samples: MsaaSamples::Off,
			};
			targets.push(target);
		}

		Ok((targets, semaphores))
	}
}

impl Swapchain for VkSwapchain {
	fn try_resize(&mut self, width: u32, height: u32) -> RhiResult<()> {
		let mut inner = self.inner.lock().unwrap();
		unsafe {
			let _ = inner.device.device_wait_idle();
		}

		inner.destroy_resources();

		let old_swapchain = inner.swapchain;
		let caps = unsafe {
			inner
				.surface_loader
				.get_physical_device_surface_capabilities(inner.physical_device, inner.surface)
				.map_err(|e| surface_error("Failed to get surface caps", e))?
		};

		let pre_transform = select_pre_transform(&caps);
		let extent = select_swapchain_extent(&caps, pre_transform, width, height);
		inner.extent = extent;

		let image_count = select_image_count(&caps, inner.present_mode);
		let composite_alpha = select_composite_alpha(caps.supported_composite_alpha);
		let create_info = vk::SwapchainCreateInfoKHR::default()
			.surface(inner.surface)
			.min_image_count(image_count)
			.image_format(inner.color_format)
			.image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
			.image_extent(extent)
			.image_array_layers(1)
			.image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
			.image_sharing_mode(vk::SharingMode::EXCLUSIVE)
			.pre_transform(pre_transform)
			.composite_alpha(composite_alpha)
			.present_mode(inner.present_mode)
			.clipped(true)
			.old_swapchain(old_swapchain);

		let new_swapchain = unsafe {
			inner
				.swapchain_loader
				.create_swapchain(&create_info, None)
				.map_err(|e| surface_error("Failed to recreate swapchain", e))?
		};

		unsafe {
			inner.swapchain_loader.destroy_swapchain(old_swapchain, None);
		}
		inner.swapchain = new_swapchain;

		inner.images = unsafe {
			inner
				.swapchain_loader
				.get_swapchain_images(new_swapchain)
				.map_err(|e| surface_error("Failed to get swapchain images", e))?
		};

		let (targets, semaphores) = Self::build_targets(&mut inner)?;
		self.targets = targets;
		self.render_finished_semaphores = semaphores;
		Ok(())
	}

	fn try_acquire_next_image(&mut self) -> RhiResult<u32> {
		let fence = self.in_flight_fences[self.current_frame].handle();
		let sem = self.image_available_semaphores[self.current_frame].handle();
		let inner = self.inner.lock().unwrap();

		unsafe {
			let result = inner.device.wait_for_fences(&[fence], true, u64::MAX);
			inner.compat.note(result).map_err(|e| surface_error("wait_for_fences failed", e))?;
		}

		let (index, _is_suboptimal) = unsafe {
			let result = inner.swapchain_loader.acquire_next_image(inner.swapchain, u64::MAX, sem, vk::Fence::null());
			inner.compat.note(result).map_err(|e| surface_error("Failed to acquire an image", e))?
		};

		unsafe {
			inner
				.device
				.reset_fences(&[fence])
				.map_err(|e| RhiError::BackendError(format!("reset_fences failed: {e}")))?;
		}

		Ok(index)
	}

	fn extent(&self) -> (u32, u32) {
		let ext = self.inner.lock().unwrap().extent;
		(ext.width, ext.height)
	}

	fn try_present(&mut self, cmd: &dyn Command, image_index: u32) -> RhiResult<()> {
		let vk_cmd = cmd
			.as_any()
			.downcast_ref::<VkCommand>()
			.ok_or_else(|| RhiError::BackendError("Invalid Command backend type".into()))?;

		let wait_sem = [self.image_available_semaphores[self.current_frame].handle()];
		let wait_stage = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
		let signal_sem = [self.render_finished_semaphores[image_index as usize].handle()];
		let fence = self.in_flight_fences[self.current_frame].handle();
		let cmds = [vk_cmd.handle()];

		let submit_info = vk::SubmitInfo::default()
			.command_buffers(&cmds)
			.wait_semaphores(&wait_sem)
			.wait_dst_stage_mask(&wait_stage)
			.signal_semaphores(&signal_sem);

		let inner = self.inner.lock().unwrap();
		unsafe {
			let result = inner.device.queue_submit(inner.queue, &[submit_info], fence);
			let result = inner.compat.note(result).and_then(|()| inner.compat.count_frame());
			result.map_err(|e| surface_error("queue_submit failed", e))?;
		}

		let swapchains = [inner.swapchain];
		let image_indices = [image_index];
		let present_info = vk::PresentInfoKHR::default()
			.wait_semaphores(&signal_sem)
			.swapchains(&swapchains)
			.image_indices(&image_indices);

		let res = unsafe {
			let result = inner.swapchain_loader.queue_present(inner.queue, &present_info);
			inner.compat.note(result).map_err(|e| surface_error("Failed to present", e))
		};

		self.current_frame = (self.current_frame + 1) % MAX_FRAMES_IN_FLIGHT;
		res.map(|_| ())
	}

	fn image_count(&self) -> u32 {
		self.targets.len() as u32
	}

	fn render_target(&self, index: u32) -> Option<&dyn RenderTarget> {
		self.targets.get(index as usize).map(|t| t as &dyn RenderTarget)
	}

	fn vsync(&self) -> bool {
		self.inner.lock().unwrap().vsync
	}

	fn color_format(&self) -> Format {
		from_vk_format(self.inner.lock().unwrap().color_format)
	}
}

fn surface_error(what: &str, e: vk::Result) -> RhiError {
	match e {
		vk::Result::ERROR_OUT_OF_DATE_KHR => RhiError::SwapchainOutOfDate,
		vk::Result::ERROR_SURFACE_LOST_KHR => RhiError::SwapchainLost,
		vk::Result::ERROR_DEVICE_LOST => RhiError::DeviceLost,
		other => RhiError::BackendError(format!("{what}: {other}")),
	}
}

/// MAILBOX is no vsync: it draws as fast as it can and throws frames away.
fn select_present_mode(vsync: bool, supported: &[vk::PresentModeKHR]) -> vk::PresentModeKHR {
	if vsync {
		return vk::PresentModeKHR::FIFO;
	}
	[vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE]
		.into_iter()
		.find(|mode| supported.contains(mode))
		.unwrap_or(vk::PresentModeKHR::FIFO)
}

fn select_image_count(caps: &vk::SurfaceCapabilitiesKHR, present_mode: vk::PresentModeKHR) -> u32 {
	let wanted = if present_mode == vk::PresentModeKHR::MAILBOX { 4 } else { 3 };
	let count = caps.min_image_count.max(wanted);
	if caps.max_image_count > 0 { count.min(caps.max_image_count) } else { count }
}

fn select_pre_transform(caps: &vk::SurfaceCapabilitiesKHR) -> vk::SurfaceTransformFlagsKHR {
	if caps.supported_transforms.contains(vk::SurfaceTransformFlagsKHR::IDENTITY) {
		vk::SurfaceTransformFlagsKHR::IDENTITY
	} else {
		caps.current_transform
	}
}

fn select_swapchain_extent(
	caps: &vk::SurfaceCapabilitiesKHR,
	pre_transform: vk::SurfaceTransformFlagsKHR,
	req_width: u32,
	req_height: u32,
) -> vk::Extent2D {
	if caps.current_extent.width != u32::MAX {
		let rotated_90_or_270 = caps.current_transform.contains(vk::SurfaceTransformFlagsKHR::ROTATE_90)
			|| caps.current_transform.contains(vk::SurfaceTransformFlagsKHR::ROTATE_270);
		let swap_needed = pre_transform == vk::SurfaceTransformFlagsKHR::IDENTITY
			&& rotated_90_or_270
			&& req_width > 0
			&& req_height > 0
			&& ((req_width > req_height) != (caps.current_extent.width > caps.current_extent.height));
		if swap_needed {
			vk::Extent2D {
				width: caps
					.current_extent
					.height
					.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
				height: caps
					.current_extent
					.width
					.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
			}
		} else {
			caps.current_extent
		}
	} else {
		vk::Extent2D {
			width: req_width.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
			height: req_height.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
		}
	}
}

fn select_composite_alpha(supported: vk::CompositeAlphaFlagsKHR) -> vk::CompositeAlphaFlagsKHR {
	for flag in [
		vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
		vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
		vk::CompositeAlphaFlagsKHR::INHERIT,
		vk::CompositeAlphaFlagsKHR::OPAQUE,
	] {
		if supported.contains(flag) {
			return flag;
		}
	}
	vk::CompositeAlphaFlagsKHR::OPAQUE
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn vsync_never_drops_frames() {
		let all = [vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::FIFO];
		assert_eq!(select_present_mode(true, &all), vk::PresentModeKHR::FIFO);
		assert_eq!(select_present_mode(false, &all), vk::PresentModeKHR::MAILBOX);
		assert_eq!(select_present_mode(false, &all[2..]), vk::PresentModeKHR::FIFO);
	}

	#[test]
	fn image_count_stays_in_the_limits_of_the_surface() {
		let count = |min, max, mode| {
			let caps = vk::SurfaceCapabilitiesKHR::default().min_image_count(min).max_image_count(max);
			select_image_count(&caps, mode)
		};
		assert_eq!(count(2, 0, vk::PresentModeKHR::FIFO), 3);
		assert_eq!(count(2, 0, vk::PresentModeKHR::MAILBOX), 4);
		assert_eq!(count(2, 2, vk::PresentModeKHR::FIFO), 2);
		assert_eq!(count(5, 8, vk::PresentModeKHR::FIFO), 5);
	}
}
