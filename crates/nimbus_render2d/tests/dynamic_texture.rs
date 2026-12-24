// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Needs a Vulkan device; passes without checking anything where there is none.
//! Errors of the validation layer fail the tests where the layer is installed.

use std::ffi::{CStr, c_void};
use std::sync::{Arc, Mutex};

use ash::vk;
use nimbus_render2d::DynamicTexture;
use nimbus_rhi::{Allocator, CommandManager, Uploader};
use nimbus_rhi_vk::VkDevice;


struct Gpu {
	uploader: Box<dyn Uploader>,
	allocator: Arc<dyn Allocator>,
	device: VkDevice,
	messenger: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
	errors: Box<Mutex<Vec<String>>>,
}

unsafe extern "system" fn on_message(
	_severity: vk::DebugUtilsMessageSeverityFlagsEXT,
	_types: vk::DebugUtilsMessageTypeFlagsEXT,
	data: *const vk::DebugUtilsMessengerCallbackDataEXT,
	errors: *mut c_void,
) -> vk::Bool32 {
	let (errors, message) = unsafe { (&*(errors as *const Mutex<Vec<String>>), CStr::from_ptr((*data).p_message)) };
	errors.lock().unwrap().push(message.to_string_lossy().into_owned());
	vk::FALSE
}

impl Gpu {
	fn open() -> Option<Self> {
		let device = match VkDevice::new_with_options("dynamic_texture", 0, 1, 0, 0, true) {
			Ok(device) => device,
			Err(e) => {
				eprintln!("skipped, no Vulkan device: {e}");
				return None;
			}
		};

		let errors = Box::new(Mutex::new(Vec::new()));
		let layers = unsafe { device.entry().enumerate_instance_layer_properties() }.unwrap_or_default();
		let validated = layers.iter().any(|l| l.layer_name_as_c_str() == Ok(c"VK_LAYER_KHRONOS_validation"));
		let messenger = validated.then(|| {
			let loader = ash::ext::debug_utils::Instance::new(device.entry(), device.instance());
			let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
				.message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
				.message_type(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION)
				.pfn_user_callback(Some(on_message))
				.user_data(&*errors as *const Mutex<Vec<String>> as *mut c_void);
			let messenger = unsafe { loader.create_debug_utils_messenger(&info, None) }.unwrap();
			(loader, messenger)
		});

		let allocator: Arc<dyn Allocator> = Arc::new(device.create_allocator());
		let commands: Arc<dyn CommandManager> = Arc::new(device.create_command_manager().unwrap());
		let uploader = Box::new(device.create_uploader(allocator.clone(), commands));
		Some(Self {
			uploader,
			allocator,
			device,
			messenger,
			errors,
		})
	}

	fn texture(&self, width: u32, height: u32) -> nimbus_rhi::RhiResult<DynamicTexture> {
		DynamicTexture::new_nearest(&self.device, self.allocator.as_ref(), self.uploader.as_ref(), width, height)
	}
}

impl Drop for Gpu {
	fn drop(&mut self) {
		if let Some((loader, messenger)) = self.messenger.take() {
			unsafe { loader.destroy_debug_utils_messenger(messenger, None) };
		}
		if !std::thread::panicking() {
			assert_eq!(*self.errors.lock().unwrap(), Vec::<String>::new());
		}
	}
}


#[test]
fn uploads_only_changed_pixels() {
	let Some(gpu) = Gpu::open() else { return };
	let mut texture = gpu.texture(2, 2).unwrap();
	assert!(!texture.is_dirty());

	assert!(!texture.set_rgba_bytes(&[255; 15]));
	assert!(!texture.is_dirty());

	assert!(texture.set_rgba_bytes(&[255; 16]));
	assert!(texture.is_dirty());
	texture.update_gpu(gpu.uploader.as_ref()).unwrap();
	assert!(!texture.is_dirty());

	assert!(texture.set_rgba_bytes(&[255; 16]));
	assert!(!texture.is_dirty());
}

#[test]
fn resize_keeps_the_id_and_an_error_keeps_the_texture() {
	let Some(gpu) = Gpu::open() else { return };
	let (allocator, uploader) = (gpu.allocator.as_ref(), gpu.uploader.as_ref());
	let mut texture = gpu.texture(0, 0).unwrap();
	let id = texture.texture_id();
	assert_eq!((texture.width(), texture.height()), (1, 1));

	for size in 1..50 {
		texture.resize(&gpu.device, allocator, uploader, size, size * 2).unwrap();
		assert_eq!(texture.texture_id(), id);
		assert!(texture.set_rgba_bytes(&vec![size as u8; (size * size * 8) as usize]));
		texture.update_gpu(uploader).unwrap();
	}

	assert!(texture.resize(&gpu.device, allocator, uploader, u32::MAX, 1).is_err());
	assert_eq!((texture.width(), texture.height()), (49, 98));
	assert!(gpu.texture(1, u32::MAX).is_err());
}

#[test]
fn ids_are_given_back() {
	let Some(gpu) = Gpu::open() else { return };
	let kept = gpu.texture(1, 1).unwrap();
	let id = gpu.texture(1, 1).unwrap().texture_id();
	assert_ne!(id, kept.texture_id());

	// More than the bindless array holds.
	for _ in 0..5000 {
		assert_eq!(gpu.texture(1, 1).unwrap().texture_id(), id);
	}
}

#[test]
fn too_many_textures_is_an_error() {
	let Some(gpu) = Gpu::open() else { return };
	let mut textures = Vec::new();
	let error = loop {
		match gpu.texture(1, 1) {
			Ok(texture) => textures.push(texture),
			Err(e) => break e,
		}
		assert!(textures.len() <= 4096);
	};
	eprintln!("{} textures, then: {error}", textures.len());

	textures.pop();
	assert!(gpu.texture(1, 1).is_ok());
}

#[test]
fn outlives_the_other_handles_of_the_device() {
	let Some(mut gpu) = Gpu::open() else { return };
	// The messenger must go before the instance, which the texture destroys here.
	let (loader, messenger) = gpu.messenger.take().unzip();
	if let (Some(loader), Some(messenger)) = (loader, messenger) {
		unsafe { loader.destroy_debug_utils_messenger(messenger, None) };
	}
	let texture = gpu.texture(4, 4).unwrap();
	drop(gpu);
	drop(texture);
}
