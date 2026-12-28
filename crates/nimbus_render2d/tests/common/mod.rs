// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Needs a Vulkan device; tests pass without checking anything where there is none.
//! Errors of the validation layer fail the tests where the layer is installed.

use std::ffi::{CStr, c_void};
use std::sync::{Arc, Mutex};

use ash::vk;
use nimbus_rhi::{Allocator, CommandManager, Uploader};
use nimbus_rhi_vk::VkDevice;


pub struct Gpu {
	pub uploader: Box<dyn Uploader>,
	pub allocator: Arc<dyn Allocator>,
	pub device: VkDevice,
	pub messenger: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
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
	pub fn open() -> Option<Self> {
		let device = match VkDevice::new_with_options("dynamic_texture", 0, 1, 0, 0, true) {
			Ok(device) => device,
			Err(e) => {
				assert!(std::env::var_os("NIMBUS_TEST_NEEDS_GPU").is_none(), "no Vulkan device: {e}");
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
