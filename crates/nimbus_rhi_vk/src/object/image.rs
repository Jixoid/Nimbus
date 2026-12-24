// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex};
use ash::vk;
use gpu_allocator::vulkan::Allocation;

use nimbus_rhi::{Format, Image2};

use crate::manager::DeviceInner;


pub struct Image2Inner {
	device: Arc<DeviceInner>,
	handle: vk::Image,
	allocation: Option<Allocation>,
	width: u32,
	height: u32,
	format: Format,
}

unsafe impl Send for Image2Inner {}
unsafe impl Sync for Image2Inner {}

impl Drop for Image2Inner {
	fn drop(&mut self) {
		if self.handle != vk::Image::null() {
			unsafe {
				self.device.device().destroy_image(self.handle, None);
			}
			self.handle = vk::Image::null();
		}
		if let Some(alloc) = self.allocation.take() {
			let mut lock = self.device.allocator().lock().unwrap();
			let _ = lock.free(alloc);
		}
	}
}

#[derive(Clone)]
pub struct VkImage2 {
	inner: Arc<Mutex<Image2Inner>>,
}

unsafe impl Send for VkImage2 {}
unsafe impl Sync for VkImage2 {}

impl VkImage2 {
	pub fn new(device: &Arc<DeviceInner>, handle: vk::Image, allocation: Allocation, width: u32, height: u32, format: Format) -> Self {
		Self {
			inner: Arc::new(Mutex::new(Image2Inner {
				device: device.clone(),
				handle,
				allocation: Some(allocation),
				width,
				height,
				format,
			})),
		}
	}

	pub fn new_unowned(device: &Arc<DeviceInner>, handle: vk::Image, width: u32, height: u32, format: Format) -> Self {
		Self {
			inner: Arc::new(Mutex::new(Image2Inner {
				device: device.clone(),
				handle,
				allocation: None,
				width,
				height,
				format,
			})),
		}
	}

	pub fn handle(&self) -> vk::Image {
		self.inner.lock().unwrap().handle
	}

	pub fn width(&self) -> u32 {
		self.inner.lock().unwrap().width
	}

	pub fn height(&self) -> u32 {
		self.inner.lock().unwrap().height
	}

	pub fn format(&self) -> Format {
		self.inner.lock().unwrap().format
	}
}

impl Image2 for VkImage2 {
	fn extent(&self) -> (u32, u32) {
		let inner = self.inner.lock().unwrap();
		(inner.width, inner.height)
	}

	fn format(&self) -> Format {
		self.inner.lock().unwrap().format
	}
}
