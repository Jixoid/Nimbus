// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::ffi::CString;
use std::sync::{Arc, Mutex};
use ash::vk::{self, PhysicalDeviceType};
use gpu_allocator::AllocationSizes;
use gpu_allocator::vulkan::{Allocator as GpuAllocator, AllocatorCreateDesc};
use raw_window_handle::{DisplayHandle, WindowHandle};

use nimbus_except::*;
use nimbus_rhi::{
	Allocator, Buffer, CommandManager, Device, ExternalMemoryHandle, Format, ImportedTexture, Queue, QueueGroup, RenderTarget,
	RenderTargetBuilder, RhiError, RhiResult, Sampler2, Surface, Swapchain, TextureSlot, View2,
};

#[cfg(all(feature = "external_memory", any(unix, windows)))]
use crate::external::ImportedExternalTexture;

use crate::manager::{VkAllocator, VkCommandManager, VkPipelineManager, VkSurface, VkSwapchain, VkUploader};
use crate::object::{VkSampler2, VkView2};
use crate::render_pass_cache::RenderPassCache;
use crate::render_target::VkRenderTarget;


const MAX_TEXTURES: u32 = 4096;
const SETS_PER_POOL: u32 = 128;

/// The descriptors of all textures. Devices with descriptor indexing keep them in one array, others in a set for each texture.
pub struct TextureHeap {
	layout: vk::DescriptorSetLayout,
	slots: Mutex<SlotPool>,
	sets: TextureSets,
}

enum TextureSets {
	Array { pool: vk::DescriptorPool, set: vk::DescriptorSet },
	Single(Mutex<SingleSets>),
}

/// `sets` goes by texture id. A set stays when its id is given back, for the next texture that gets the id.
#[derive(Default)]
struct SingleSets {
	pools: Vec<vk::DescriptorPool>,
	sets: Vec<vk::DescriptorSet>,
}

impl TextureHeap {
	fn new(device: &ash::Device, array: bool) -> Result<Self, vk::Result> {
		let bindings = [vk::DescriptorSetLayoutBinding::default()
			.binding(0)
			.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.descriptor_count(if array { MAX_TEXTURES } else { 1 })
			.stage_flags(vk::ShaderStageFlags::FRAGMENT | vk::ShaderStageFlags::COMPUTE)];
		let binding_flags = [vk::DescriptorBindingFlags::PARTIALLY_BOUND | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND];
		let mut binding_flags_info = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&binding_flags);
		let mut layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
		if array {
			layout_info = layout_info
				.flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
				.push_next(&mut binding_flags_info);
		}
		let layout = unsafe { device.create_descriptor_set_layout(&layout_info, None)? };

		let sets = if array {
			let made = Self::create_pool(device, vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND, 1, MAX_TEXTURES)
				.and_then(|pool| match Self::allocate(device, pool, &[layout]) {
					Ok(sets) => Ok((pool, sets[0])),
					Err(e) => {
						unsafe { device.destroy_descriptor_pool(pool, None) };
						Err(e)
					}
				});
			match made {
				Ok((pool, set)) => TextureSets::Array { pool, set },
				Err(e) => {
					unsafe { device.destroy_descriptor_set_layout(layout, None) };
					return Err(e);
				}
			}
		} else {
			TextureSets::Single(Mutex::default())
		};
		Ok(Self {
			layout,
			slots: Mutex::new(SlotPool::new(MAX_TEXTURES)),
			sets,
		})
	}

	fn create_pool(
		device: &ash::Device,
		flags: vk::DescriptorPoolCreateFlags,
		sets: u32,
		textures: u32,
	) -> Result<vk::DescriptorPool, vk::Result> {
		let sizes = [vk::DescriptorPoolSize::default()
			.ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
			.descriptor_count(textures)];
		let info = vk::DescriptorPoolCreateInfo::default().flags(flags).max_sets(sets).pool_sizes(&sizes);
		unsafe { device.create_descriptor_pool(&info, None) }
	}

	fn allocate(
		device: &ash::Device,
		pool: vk::DescriptorPool,
		layouts: &[vk::DescriptorSetLayout],
	) -> Result<Vec<vk::DescriptorSet>, vk::Result> {
		let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(layouts);
		unsafe { device.allocate_descriptor_sets(&info) }
	}

	pub fn is_array(&self) -> bool {
		matches!(self.sets, TextureSets::Array { .. })
	}

	pub fn layout(&self) -> vk::DescriptorSetLayout {
		self.layout
	}

	pub fn array_set(&self) -> Option<vk::DescriptorSet> {
		match &self.sets {
			TextureSets::Array { set, .. } => Some(*set),
			TextureSets::Single(_) => None,
		}
	}

	/// The set that holds only this texture; None on devices with the array.
	pub fn single_set(&self, id: u32) -> Option<vk::DescriptorSet> {
		match &self.sets {
			TextureSets::Array { .. } => None,
			TextureSets::Single(single) => single.lock().unwrap().sets.get(id as usize).copied(),
		}
	}

	fn acquire(&self, device: &ash::Device) -> RhiResult<u32> {
		let id = self.slots.lock().unwrap().acquire();
		let id = id.ok_or_else(|| RhiError::ResourceCreation("All texture slots are in use".into()))?;
		if let TextureSets::Single(single) = &self.sets {
			let mut single = single.lock().unwrap();
			if id as usize >= single.sets.len() {
				let made = Self::create_pool(device, vk::DescriptorPoolCreateFlags::empty(), SETS_PER_POOL, SETS_PER_POOL).and_then(|pool| {
					single.pools.push(pool);
					Self::allocate(device, pool, &[self.layout; SETS_PER_POOL as usize])
				});
				match made {
					Ok(sets) => single.sets.extend(sets),
					Err(e) => {
						self.slots.lock().unwrap().release(id);
						return Err(RhiError::ResourceCreation(format!("Failed to allocate texture descriptors: {e}")));
					}
				}
			}
		}
		Ok(id)
	}

	fn release(&self, id: u32) {
		self.slots.lock().unwrap().release(id);
	}

	/// Where the descriptor of a texture is: the set and the index in it.
	fn place(&self, id: u32) -> Option<(vk::DescriptorSet, u32)> {
		match &self.sets {
			TextureSets::Array { set, .. } => Some((*set, id)),
			TextureSets::Single(_) => self.single_set(id).map(|set| (set, 0)),
		}
	}

	fn destroy(&self, device: &ash::Device) {
		unsafe {
			match &self.sets {
				TextureSets::Array { pool, .. } => device.destroy_descriptor_pool(*pool, None),
				TextureSets::Single(single) => {
					for pool in single.lock().unwrap().pools.drain(..) {
						device.destroy_descriptor_pool(pool, None);
					}
				}
			}
			device.destroy_descriptor_set_layout(self.layout, None);
		}
	}
}

/// Gives out the ids of textures.
#[derive(Debug)]
pub struct SlotPool {
	next: u32,
	capacity: u32,
	free: Vec<u32>,
}

impl SlotPool {
	pub fn new(capacity: u32) -> Self {
		Self {
			next: 0,
			capacity,
			free: Vec::new(),
		}
	}

	pub fn acquire(&mut self) -> Option<u32> {
		if let Some(id) = self.free.pop() {
			return Some(id);
		}
		if self.next == self.capacity {
			return None;
		}
		self.next += 1;
		Some(self.next - 1)
	}

	pub fn release(&mut self, id: u32) {
		debug_assert!(id < self.next && !self.free.contains(&id), "texture slot {id} is not in use");
		self.free.push(id);
	}
}

pub struct VkTextureSlot {
	device: VkDevice,
	id: u32,
}

impl TextureSlot for VkTextureSlot {
	fn id(&self) -> u32 {
		self.id
	}

	fn update(&self, view: &dyn View2, sampler: &dyn Sampler2) {
		Device::update_texture_descriptor(&self.device, self.id, view, sampler);
	}
}

impl Drop for VkTextureSlot {
	fn drop(&mut self) {
		self.device.wait_idle();
		self.device.inner.compat.textures.release(self.id);

	}
}

#[derive(Debug, Clone, Copy)]
pub struct DeviceCapabilities {
	pub api_version: u32,
	pub has_dynamic_rendering_core: bool,
	pub has_dynamic_rendering_khr: bool,
	pub has_synchronization2_core: bool,
	pub has_synchronization2_khr: bool,
	pub has_depth_clamp: bool,
	pub has_sampler_anisotropy: bool,
	pub max_image_dimension_2d: u32,
}

impl DeviceCapabilities {
	pub fn use_dynamic_rendering(&self) -> bool {
		self.has_dynamic_rendering_core || self.has_dynamic_rendering_khr
	}

	pub fn use_synchronization2(&self) -> bool {
		self.has_synchronization2_core || self.has_synchronization2_khr
	}
}

pub struct DeviceCompat {
	pub caps: DeviceCapabilities,
	pub dynamic_rendering_khr: Option<ash::khr::dynamic_rendering::Device>,
	pub synchronization2_khr: Option<ash::khr::synchronization2::Device>,
	pub render_pass_cache: RenderPassCache,
	pub textures: TextureHeap,
}

pub struct DeviceInner {
	entry: ash::Entry,
	surface_loader: Option<ash::khr::surface::Instance>,
	debug_utils_loader: Option<ash::ext::debug_utils::Instance>,
	debug_messenger: Option<vk::DebugUtilsMessengerEXT>,
	allocator: Option<Arc<Mutex<GpuAllocator>>>,
	device: Option<ash::Device>,
	instance: Option<ash::Instance>,
	physical_device: vk::PhysicalDevice,
	queue: vk::Queue,
	queue_family: u32,
	main_q: Queue,
	graphic_q: QueueGroup,
	compute_q: QueueGroup,
	transfer_q: QueueGroup,
	compat: Arc<DeviceCompat>,
}

unsafe impl Send for DeviceInner {}
unsafe impl Sync for DeviceInner {}

impl DeviceInner {
	pub fn device(&self) -> &ash::Device {
		self.device.as_ref().expect("VkDevice logical device already destroyed")
	}

	pub fn instance(&self) -> &ash::Instance {
		self.instance.as_ref().expect("VkDevice instance already destroyed")
	}

	pub fn surface_loader(&self) -> &ash::khr::surface::Instance {
		self.surface_loader.as_ref().expect("VkDevice surface loader already destroyed")
	}

	pub fn allocator(&self) -> &Arc<Mutex<GpuAllocator>> {
		self.allocator.as_ref().expect("VkDevice allocator already destroyed")
	}

	pub fn compat(&self) -> &Arc<DeviceCompat> {
		&self.compat
	}
}

impl Drop for DeviceInner {
	fn drop(&mut self) {
		unsafe {
			if let Some(device) = &self.device {
				let _ = device.device_wait_idle();
				self.compat.render_pass_cache.destroy_all(device);
				self.compat.textures.destroy(device);
			}
			drop(self.allocator.take());
			if let Some(device) = self.device.take() {
				device.destroy_device(None);
			}
			if let (Some(loader), Some(messenger)) = (&self.debug_utils_loader, self.debug_messenger) {
				loader.destroy_debug_utils_messenger(messenger, None);
			}
			self.surface_loader = None;
			self.debug_utils_loader = None;
			if let Some(instance) = self.instance.take() {
				instance.destroy_instance(None);
			}
		}
	}
}

/// Debug builds treat the features in `NIMBUS_TEST_VK_MISSING` (a list with commas) as missing, to try what older phones get.
fn hidden_features() -> String {
	if cfg!(debug_assertions) { std::env::var("NIMBUS_TEST_VK_MISSING").unwrap_or_default() } else { String::new() }
}

unsafe extern "system" fn vulkan_debug_callback(
	message_severity: vk::DebugUtilsMessageSeverityFlagsEXT,
	message_types: vk::DebugUtilsMessageTypeFlagsEXT,
	p_callback_data: *const vk::DebugUtilsMessengerCallbackDataEXT,
	_p_user_data: *mut std::ffi::c_void,
) -> vk::Bool32 {
	let message = if !p_callback_data.is_null() && unsafe { !(*p_callback_data).p_message.is_null() } {
		unsafe { std::ffi::CStr::from_ptr((*p_callback_data).p_message) }.to_string_lossy()
	} else {
		std::borrow::Cow::Borrowed("unknown")
	};

	let type_str = if message_types.contains(vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE) {
		"PERF"
	} else if message_types.contains(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION) {
		"VALIDATION"
	} else {
		"GENERAL"
	};

	if message_severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
		nimbus_error!("[Vulkan {type_str}] {message}");
	} else if message_severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING) {
		nimbus_warn!("[Vulkan {type_str}] {message}");
	} else {
		nimbus_verb!("[Vulkan {type_str}] {message}");
	}

	vk::FALSE
}

#[derive(Clone)]
pub struct VkDevice {
	inner: Arc<DeviceInner>,
}

unsafe impl Send for VkDevice {}
unsafe impl Sync for VkDevice {}

impl VkDevice {
	pub fn new(app_name: &str, major: u16, minor: u16, patch: u16, build: u16) -> RhiResult<Self> {
		Self::new_with_options(app_name, major, minor, patch, build, false)
	}

	pub fn new_with_options(app_name: &str, major: u16, minor: u16, patch: u16, _build: u16, validation: bool) -> RhiResult<Self> {
		let entry = unsafe { ash::Entry::load().map_err(|e| RhiError::InitializationFailed(format!("{e}")))? };

		let loader_version = unsafe { entry.try_enumerate_instance_version() }
			.unwrap_or(None)
			.unwrap_or(vk::API_VERSION_1_0);
		if loader_version < vk::API_VERSION_1_1 {
			return Err(RhiError::Unsupported("this system has Vulkan 1.0, Nimbus needs 1.1".into()));
		}
		let instance_api_version = loader_version.min(vk::API_VERSION_1_3);

		let app_cname = CString::new(app_name).map_err(|e| RhiError::InitializationFailed(e.to_string()))?;
		let app_info = vk::ApplicationInfo::default()
			.application_name(&app_cname)
			.application_version(vk::make_api_version(0, major as u32, minor as u32, patch as u32))
			.engine_name(c"Nimbus")
			.engine_version(vk::make_api_version(0, 0, 1, 0))
			.api_version(instance_api_version);

		let mut extension_names = vec![ash::khr::surface::NAME.as_ptr()];

		#[cfg(all(unix, not(target_os = "android"), not(target_os = "macos")))]
		{
			extension_names.push(ash::khr::wayland_surface::NAME.as_ptr());
			extension_names.push(ash::khr::xlib_surface::NAME.as_ptr());
			extension_names.push(ash::khr::xcb_surface::NAME.as_ptr());
		}

		#[cfg(windows)]
		{
			extension_names.push(ash::khr::win32_surface::NAME.as_ptr());
		}

		#[cfg(target_os = "android")]
		{
			extension_names.push(ash::khr::android_surface::NAME.as_ptr());
		}

		let supported_inst_exts = unsafe { entry.enumerate_instance_extension_properties(None).unwrap_or_default() };
		let mut enabled_inst_extensions = Vec::new();
		for req in &extension_names {
			let req_cstr = unsafe { std::ffi::CStr::from_ptr(*req) };
			if supported_inst_exts.iter().any(|ext| {
				let name = unsafe { std::ffi::CStr::from_ptr(ext.extension_name.as_ptr()) };
				name == req_cstr
			}) {
				enabled_inst_extensions.push(*req);
			}
		}

		let available_layers = unsafe { entry.enumerate_instance_layer_properties().unwrap_or_default() };

		let khronos_validation_layer = c"VK_LAYER_KHRONOS_validation";
		let has_validation_layer = available_layers.iter().any(|layer| {
			let name = unsafe { std::ffi::CStr::from_ptr(layer.layer_name.as_ptr()) };
			name == khronos_validation_layer
		});

		let mut enabled_layers = Vec::new();
		let mut debug_enabled = false;

		if validation {
			if has_validation_layer {
				enabled_layers.push(khronos_validation_layer.as_ptr());
				nimbus_log!("Vulkan validation layer enabled (VK_LAYER_KHRONOS_validation)");

				let debug_utils_ext_name = ash::ext::debug_utils::NAME;
				let has_debug_utils = supported_inst_exts.iter().any(|ext| {
					let name = unsafe { std::ffi::CStr::from_ptr(ext.extension_name.as_ptr()) };
					name == debug_utils_ext_name
				});

				if has_debug_utils {
					if !enabled_inst_extensions.contains(&debug_utils_ext_name.as_ptr()) {
						enabled_inst_extensions.push(debug_utils_ext_name.as_ptr());
					}
					debug_enabled = true;
				}
			} else {
				nimbus_warn!("Vulkan validation layer requested, but 'VK_LAYER_KHRONOS_validation' was not found on this system");
			}
		}

		let mut debug_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
			.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING)
			.message_type(
				vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
					| vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
					| vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
			)
			.pfn_user_callback(Some(vulkan_debug_callback));

		let mut instance_create_info = vk::InstanceCreateInfo::default()
			.application_info(&app_info)
			.enabled_extension_names(&enabled_inst_extensions)
			.enabled_layer_names(&enabled_layers);

		if debug_enabled {
			instance_create_info = instance_create_info.push_next(&mut debug_info);
		}

		let instance = unsafe {
			entry
				.create_instance(&instance_create_info, None)
				.map_err(|e| RhiError::InitializationFailed(format!("Failed to create Vulkan instance: {e}")))?
		};

		let (debug_utils_loader, debug_messenger) = if debug_enabled {
			let loader = ash::ext::debug_utils::Instance::new(&entry, &instance);
			let messenger = unsafe { loader.create_debug_utils_messenger(&debug_info, None).ok() };
			(Some(loader), messenger)
		} else {
			(None, None)
		};

		let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

		let physical_devices = unsafe {
			instance
				.enumerate_physical_devices()
				.map_err(|e| RhiError::InitializationFailed(format!("{e}")))?
		};

		let mut selected_phys = None;
		let mut selected_q_family = None;

		for phys in &physical_devices {
			let props = unsafe { instance.get_physical_device_properties(*phys) };
			if props.device_type == vk::PhysicalDeviceType::DISCRETE_GPU {
				let q_props = unsafe { instance.get_physical_device_queue_family_properties(*phys) };
				for (idx, q) in q_props.iter().enumerate() {
					if q.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE) {
						selected_phys = Some(*phys);
						selected_q_family = Some(idx as u32);
						break;
					}
				}
				if selected_phys.is_some() {
					break;
				}
			}
		}

		if selected_phys.is_none() {
			for phys in &physical_devices {
				let q_props = unsafe { instance.get_physical_device_queue_family_properties(*phys) };
				for (idx, q) in q_props.iter().enumerate() {
					if q.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE) {
						selected_phys = Some(*phys);
						selected_q_family = Some(idx as u32);
						break;
					}
				}
				if selected_phys.is_some() {
					break;
				}
			}
		}

		let physical_device = selected_phys.ok_or_else(|| RhiError::InitializationFailed("No suitable Vulkan physical device found".into()))?;
		let queue_family = selected_q_family.unwrap();

		let queue_priorities = [1.0f32];
		let queue_create_info = vk::DeviceQueueCreateInfo::default()
			.queue_family_index(queue_family)
			.queue_priorities(&queue_priorities);

		let queue_create_infos = [queue_create_info];

		let props = unsafe { instance.get_physical_device_properties(physical_device) };
		let device_api_version = props.api_version.min(instance_api_version);
		if device_api_version < vk::API_VERSION_1_1 {
			return Err(RhiError::Unsupported(format!(
				"{} has Vulkan 1.0, Nimbus needs 1.1",
				unsafe { std::ffi::CStr::from_ptr(props.device_name.as_ptr()) }.to_string_lossy()
			)));
		}
		let hidden = hidden_features();
		let hides = |name: &str| hidden.split(',').any(|h| h.trim() == name);

		let supported_dev_exts = unsafe { instance.enumerate_device_extension_properties(physical_device).unwrap_or_default() };
		let has_ext = |target: &std::ffi::CStr| {
			supported_dev_exts.iter().any(|ext| {
				let name = unsafe { std::ffi::CStr::from_ptr(ext.extension_name.as_ptr()) };
				name == target
			})
		};

		let mut enabled_dev_extensions = Vec::new();
		if has_ext(ash::khr::swapchain::NAME) {
			enabled_dev_extensions.push(ash::khr::swapchain::NAME.as_ptr());
		}
		#[cfg(all(feature = "external_memory", unix))]
		if has_ext(ash::khr::external_memory_fd::NAME) {
			enabled_dev_extensions.push(ash::khr::external_memory_fd::NAME.as_ptr());
		}
		#[cfg(all(feature = "external_memory", windows))]
		if has_ext(ash::khr::external_memory_win32::NAME) {
			enabled_dev_extensions.push(ash::khr::external_memory_win32::NAME.as_ptr());
		}

		// The core version and the extension of a feature share one structure.
		let is_1_2 = device_api_version >= vk::API_VERSION_1_2;
		let is_1_3 = device_api_version >= vk::API_VERSION_1_3;
		let knows_indexing = is_1_2 || has_ext(ash::ext::descriptor_indexing::NAME);
		let knows_dynamic_rendering = is_1_3 || has_ext(ash::khr::dynamic_rendering::NAME);
		let knows_synchronization2 = is_1_3 || has_ext(ash::khr::synchronization2::NAME);

		let mut has_indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default();
		let mut has_dynamic_rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default();
		let mut has_synchronization2 = vk::PhysicalDeviceSynchronization2Features::default();
		let mut supported = vk::PhysicalDeviceFeatures2::default();
		if knows_indexing {
			supported = supported.push_next(&mut has_indexing);
		}
		if knows_dynamic_rendering {
			supported = supported.push_next(&mut has_dynamic_rendering);
		}
		if knows_synchronization2 {
			supported = supported.push_next(&mut has_synchronization2);
		}
		unsafe { instance.get_physical_device_features2(physical_device, &mut supported) };
		let supported = supported.features;

		let has = |name: &str, supported: vk::Bool32| supported == vk::TRUE && !hides(name);
		let dynamic_rendering = has("dynamicRendering", has_dynamic_rendering.dynamic_rendering);
		let synchronization2 = has("synchronization2", has_synchronization2.synchronization2);
		let caps = DeviceCapabilities {
			api_version: device_api_version,
			has_dynamic_rendering_core: dynamic_rendering && is_1_3,
			has_dynamic_rendering_khr: dynamic_rendering && !is_1_3,
			has_synchronization2_core: synchronization2 && is_1_3,
			has_synchronization2_khr: synchronization2 && !is_1_3,
			has_depth_clamp: supported.depth_clamp == vk::TRUE,
			has_sampler_anisotropy: supported.sampler_anisotropy == vk::TRUE,
			max_image_dimension_2d: props.limits.max_image_dimension2_d,
		};

		let texture_array = [
			("runtimeDescriptorArray", has_indexing.runtime_descriptor_array),
			("shaderSampledImageArrayNonUniformIndexing", has_indexing.shader_sampled_image_array_non_uniform_indexing),
			("descriptorBindingPartiallyBound", has_indexing.descriptor_binding_partially_bound),
			(
				"descriptorBindingSampledImageUpdateAfterBind",
				has_indexing.descriptor_binding_sampled_image_update_after_bind,
			),
		]
		.into_iter()
		.all(|(name, supported)| has(name, supported))
			&& {
				let mut limits = vk::PhysicalDeviceDescriptorIndexingProperties::default();
				let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut limits);
				unsafe { instance.get_physical_device_properties2(physical_device, &mut props) };
				[
					limits.max_per_stage_descriptor_update_after_bind_samplers,
					limits.max_per_stage_descriptor_update_after_bind_sampled_images,
					limits.max_per_stage_update_after_bind_resources,
					limits.max_descriptor_set_update_after_bind_samplers,
					limits.max_descriptor_set_update_after_bind_sampled_images,
				]
				.into_iter()
				.all(|limit| limit >= MAX_TEXTURES)
			};

		if texture_array && !is_1_2 {
			enabled_dev_extensions.push(ash::ext::descriptor_indexing::NAME.as_ptr());
		}
		if caps.has_dynamic_rendering_khr {
			enabled_dev_extensions.push(ash::khr::dynamic_rendering::NAME.as_ptr());
			for needed in [ash::khr::create_renderpass2::NAME, ash::khr::depth_stencil_resolve::NAME] {
				if has_ext(needed) {
					enabled_dev_extensions.push(needed.as_ptr());
				}
			}
		}
		if caps.has_synchronization2_khr {
			enabled_dev_extensions.push(ash::khr::synchronization2::NAME.as_ptr());
		}

		let features = vk::PhysicalDeviceFeatures::default()
			.sampler_anisotropy(caps.has_sampler_anisotropy)
			.depth_clamp(caps.has_depth_clamp);
		let mut use_indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default()
			.runtime_descriptor_array(true)
			.shader_sampled_image_array_non_uniform_indexing(true)
			.descriptor_binding_partially_bound(true)
			.descriptor_binding_sampled_image_update_after_bind(true);
		let mut use_dynamic_rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default().dynamic_rendering(true);
		let mut use_synchronization2 = vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true);

		let mut device_create_info = vk::DeviceCreateInfo::default()
			.queue_create_infos(&queue_create_infos)
			.enabled_extension_names(&enabled_dev_extensions)
			.enabled_features(&features);
		if texture_array {
			device_create_info = device_create_info.push_next(&mut use_indexing);
		}
		if dynamic_rendering {
			device_create_info = device_create_info.push_next(&mut use_dynamic_rendering);
		}
		if synchronization2 {
			device_create_info = device_create_info.push_next(&mut use_synchronization2);
		}

		let device = unsafe {
			instance
				.create_device(physical_device, &device_create_info, None)
				.map_err(|e| RhiError::InitializationFailed(format!("Failed to create Vulkan logical device: {e}")))?
		};

		let queue = unsafe { device.get_device_queue(queue_family, 0) };

		let dynamic_rendering_khr = if caps.has_dynamic_rendering_khr && !caps.has_dynamic_rendering_core {
			Some(ash::khr::dynamic_rendering::Device::new(&instance, &device))
		} else {
			None
		};
		let synchronization2_khr = if caps.has_synchronization2_khr && !caps.has_synchronization2_core {
			Some(ash::khr::synchronization2::Device::new(&instance, &device))
		} else {
			None
		};
		let textures = TextureHeap::new(&device, texture_array)
			.map_err(|e| RhiError::InitializationFailed(format!("Failed to create the texture descriptors: {e}")))?;

		let compat = Arc::new(DeviceCompat {
			caps,
			dynamic_rendering_khr,
			synchronization2_khr,
			render_pass_cache: RenderPassCache::new(),
			textures,
		});

		const MB: u64 = 1024 * 1024;
		let allocator_desc = AllocatorCreateDesc {
			instance: instance.clone(),
			device: device.clone(),
			physical_device,
			debug_settings: Default::default(),
			buffer_device_address: false,
			// The default is one block of 256 MB, most of the memory that a phone gives to a program.
			allocation_sizes: AllocationSizes::new(8 * MB, 4 * MB)
				.with_max_device_memblock_size(64 * MB)
				.with_max_host_memblock_size(64 * MB),
		};

		let allocator =
			GpuAllocator::new(&allocator_desc).map_err(|e| RhiError::InitializationFailed(format!("Failed to create GPU allocator: {e}")))?;

		let props = unsafe { instance.get_physical_device_properties(physical_device) };
		let dev_name = unsafe { std::ffi::CStr::from_ptr(props.device_name.as_ptr()) }.to_string_lossy();
		let pdt = match props.device_type {
			PhysicalDeviceType::INTEGRATED_GPU => "integrated",
			PhysicalDeviceType::DISCRETE_GPU => "discrete",
			PhysicalDeviceType::CPU => "cpu",
			PhysicalDeviceType::VIRTUAL_GPU => "virtual",
			_ => "other",
		};
		let vk_major = vk::api_version_major(caps.api_version);
		let vk_minor = vk::api_version_minor(caps.api_version);
		nimbus_log!(
			"Device initialized: {dev_name} ({pdt}, Vulkan {vk_major}.{vk_minor}, dynamic_rendering={}, sync2={}, texture_array={texture_array})",
			caps.use_dynamic_rendering(),
			caps.use_synchronization2()
		);

		let main_q = Queue::new(queue_family);
		let mut graphic_q = QueueGroup::new();
		graphic_q.add_primary(Queue::new(queue_family));
		let compute_q = QueueGroup::new();
		let transfer_q = QueueGroup::new();

		let inner = DeviceInner {
			entry,
			instance: Some(instance),
			physical_device,
			device: Some(device),
			queue,
			queue_family,
			main_q,
			graphic_q,
			compute_q,
			transfer_q,
			allocator: Some(Arc::new(Mutex::new(allocator))),
			surface_loader: Some(surface_loader),
			debug_utils_loader,
			debug_messenger,
			compat,
		};

		Ok(Self { inner: Arc::new(inner) })
	}

	pub fn capabilities(&self) -> DeviceCapabilities {
		self.inner.compat.caps
	}

	pub fn compat(&self) -> &Arc<DeviceCompat> {
		&self.inner.compat
	}

	pub fn device(&self) -> &ash::Device {
		self.inner.device()
	}

	pub fn instance(&self) -> &ash::Instance {
		self.inner.instance()
	}

	pub fn physical_device(&self) -> vk::PhysicalDevice {
		self.inner.physical_device
	}

	pub fn queue(&self) -> vk::Queue {
		self.inner.queue
	}

	pub fn main_queue_family(&self) -> u32 {
		self.inner.queue_family
	}

	pub fn allocator(&self) -> &Arc<Mutex<GpuAllocator>> {
		self.inner.allocator()
	}

	pub fn entry(&self) -> &ash::Entry {
		&self.inner.entry
	}

	pub fn surface_loader(&self) -> &ash::khr::surface::Instance {
		self.inner.surface_loader()
	}

	pub fn create_allocator(&self) -> VkAllocator {
		VkAllocator::new(self.inner.clone())
	}

	pub fn create_pipeline_manager(&self) -> VkPipelineManager {
		VkPipelineManager::new(
			self.inner.device(),
			self.inner.compat.clone(),
		)
	}

	pub fn create_command_manager(&self) -> RhiResult<VkCommandManager> {
		VkCommandManager::new(
			self.inner.device(),
			self.inner.queue_family,
			self.inner.queue,
			self.inner.compat.clone(),
		)
	}

	pub fn create_uploader(&self, allocator: Arc<dyn Allocator>, command_manager: Arc<dyn CommandManager>) -> VkUploader {
		VkUploader::new(self.inner.device(), self.inner.compat.clone(), allocator, command_manager)
	}

	pub fn create_swapchain(&self, surface: &dyn Surface, width: u32, height: u32, vsync: bool) -> RhiResult<VkSwapchain> {
		let vk_surface = surface
			.as_any()
			.downcast_ref::<VkSurface>()
			.ok_or_else(|| RhiError::SurfaceCreation("Invalid Surface backend type".into()))?;

		VkSwapchain::new(
			self.inner.instance(),
			self.inner.device(),
			self.inner.surface_loader().clone(),
			self.inner.physical_device,
			self.inner.allocator().clone(),
			self.inner.queue,
			vk_surface.vk_handle(),
			width,
			height,
			vsync,
			self.inner.compat.clone(),
		)
	}

	pub fn write_texture_descriptor(&self, view: &VkView2, sampler: &VkSampler2) -> RhiResult<u32> {
		self.write_raw_texture_descriptor(view.handle(), sampler.handle())
	}

	pub fn update_texture_descriptor(&self, id: u32, view: &VkView2, sampler: &VkSampler2) {
		self.update_raw_texture_descriptor(id, view.handle(), sampler.handle());
	}

	pub fn write_raw_texture_descriptor(&self, view: vk::ImageView, sampler: vk::Sampler) -> RhiResult<u32> {
		let id = self.inner.compat.textures.acquire(self.inner.device())?;
		self.update_raw_texture_descriptor(id, view, sampler);
		Ok(id)
	}

	pub fn update_raw_texture_descriptor(&self, id: u32, view: vk::ImageView, sampler: vk::Sampler) {
		if let Some((set, index)) = self.inner.compat.textures.place(id) {
			let image_info = [vk::DescriptorImageInfo::default()
				.sampler(sampler)
				.image_view(view)
				.image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];

			let write = [vk::WriteDescriptorSet::default()
				.dst_set(set)
				.dst_binding(0)
				.dst_array_element(index)
				.descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
				.image_info(&image_info)];

			unsafe {
				self.inner.device().update_descriptor_sets(&write, &[]);
			}
		}
	}
}

impl Device for VkDevice {
	fn wait_idle(&self) {
		unsafe {
			let _ = self.inner.device().device_wait_idle();
		}
	}

	fn main_q(&self) -> &Queue {
		&self.inner.main_q
	}

	fn graphic_q(&self) -> &QueueGroup {
		&self.inner.graphic_q
	}

	fn compute_q(&self) -> &QueueGroup {
		&self.inner.compute_q
	}

	fn transfer_q(&self) -> &QueueGroup {
		&self.inner.transfer_q
	}

	fn descriptor_heap(&self) -> Option<&dyn Buffer> {
		None
	}

	fn init_descriptor_heap(&mut self, _alloc: &dyn Allocator) {}

	fn fini_descriptor_heap(&mut self) {}

	fn create_render_target(&self, desc: RenderTargetBuilder) -> Box<dyn RenderTarget> {
		Box::new(VkRenderTarget::new_from_builder(desc))
	}

	fn create_surface(&self, window: WindowHandle<'_>, display: DisplayHandle<'_>) -> RhiResult<Box<dyn Surface>> {
		let surface = unsafe {
			ash_window::create_surface(&self.inner.entry, self.inner.instance(), display.as_raw(), window.as_raw(), None)
				.map_err(|e| RhiError::SurfaceCreation(format!("Failed to create window surface: {e}")))?
		};

		Ok(Box::new(VkSurface::new(self.inner.clone(), surface)))
	}

	fn create_swapchain(&self, surface: &dyn Surface, width: u32, height: u32, vsync: bool) -> RhiResult<Box<dyn Swapchain>> {
		let sc = VkDevice::create_swapchain(self, surface, width, height, vsync)?;
		Ok(Box::new(sc))
	}

	fn write_texture_descriptor(&self, view: &dyn View2, sampler: &dyn Sampler2) -> u32 {
		let vk_view = view.as_any().downcast_ref::<VkView2>().expect("Invalid View2 backend type");
		let vk_sampler = sampler
			.as_any()
			.downcast_ref::<VkSampler2>()
			.expect("Invalid Sampler2 backend type");
		VkDevice::write_texture_descriptor(self, vk_view, vk_sampler).expect("RHI: failed to write texture descriptor")
	}

	fn texture_array(&self) -> bool {
		self.inner.compat.textures.is_array()
	}

	fn create_texture_slot(&self, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<Box<dyn TextureSlot>> {
		let vk_view = view.as_any().downcast_ref::<VkView2>().expect("Invalid View2 backend type");
		let vk_sampler = sampler
			.as_any()
			.downcast_ref::<VkSampler2>()
			.expect("Invalid Sampler2 backend type");
		let id = VkDevice::write_texture_descriptor(self, vk_view, vk_sampler)?;
		Ok(Box::new(VkTextureSlot { device: self.clone(), id }))
	}

	fn update_texture_descriptor(&self, id: u32, view: &dyn View2, sampler: &dyn Sampler2) {
		let vk_view = view.as_any().downcast_ref::<VkView2>().expect("Invalid View2 backend type");
		let vk_sampler = sampler
			.as_any()
			.downcast_ref::<VkSampler2>()
			.expect("Invalid Sampler2 backend type");
		VkDevice::update_texture_descriptor(self, id, vk_view, vk_sampler);
	}

	fn import_external_texture(
		&self,
		handle: ExternalMemoryHandle,
		allocation_size: u64,
		width: u32,
		height: u32,
		format: Format,
		existing_texture_id: Option<u32>,
	) -> RhiResult<Box<dyn ImportedTexture>> {
		#[cfg(all(feature = "external_memory", any(unix, windows)))]
		{
			let imported = ImportedExternalTexture::import(self, handle, allocation_size, width, height, format, existing_texture_id)?;
			Ok(Box::new(imported))
		}
		#[cfg(not(all(feature = "external_memory", any(unix, windows))))]
		{
			let _ = (handle, allocation_size, width, height, format, existing_texture_id);
			Err(RhiError::Unsupported(
				"importing textures needs the external_memory feature of Nimbus".into(),
			))
		}
	}
	fn adapter_luid(&self) -> Option<[u8; 8]> {
		let mut id_props = vk::PhysicalDeviceIDProperties::default();
		let mut props2 = vk::PhysicalDeviceProperties2::default().push_next(&mut id_props);
		unsafe { self.instance().get_physical_device_properties2(self.physical_device(), &mut props2) };
		(id_props.device_luid_valid == vk::TRUE).then_some(id_props.device_luid)
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn slots_are_reused_and_limited() {
		let mut pool = SlotPool::new(2);
		assert_eq!(pool.acquire(), Some(0));
		assert_eq!(pool.acquire(), Some(1));
		assert_eq!(pool.acquire(), None);

		pool.release(0);
		assert_eq!(pool.acquire(), Some(0));
		assert_eq!(pool.acquire(), None);
	}
}
