// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::ops::Range;
use std::sync::{Arc, Mutex};
use ash::vk;
use gpu_allocator::vulkan::Allocation;

use nimbus_rhi::{Buffer, RhiError, RhiResult};

use crate::manager::DeviceInner;


pub struct BufferInner {
	device: Arc<DeviceInner>,
	handle: vk::Buffer,
	allocation: Option<Allocation>,
	size: u64,
	device_address: u64,
}

unsafe impl Send for BufferInner {}
unsafe impl Sync for BufferInner {}

impl Drop for BufferInner {
	fn drop(&mut self) {
		if self.handle != vk::Buffer::null() {
			unsafe {
				self.device.device().destroy_buffer(self.handle, None);
			}
			self.handle = vk::Buffer::null();
		}
		if let Some(alloc) = self.allocation.take() {
			let mut lock = self.device.allocator().lock().unwrap();
			let _ = lock.free(alloc);
		}
	}
}

pub struct VkBuffer {
	inner: Arc<Mutex<BufferInner>>,
}

unsafe impl Send for VkBuffer {}
unsafe impl Sync for VkBuffer {}

impl VkBuffer {
	pub fn new(device: &Arc<DeviceInner>, handle: vk::Buffer, allocation: Allocation, size: u64, device_address: u64) -> Self {
		Self {
			inner: Arc::new(Mutex::new(BufferInner {
				device: device.clone(),
				handle,
				allocation: Some(allocation),
				size,
				device_address,
			})),
		}
	}

	pub fn new_unowned(device: &Arc<DeviceInner>, handle: vk::Buffer, size: u64, device_address: u64) -> Self {
		Self {
			inner: Arc::new(Mutex::new(BufferInner {
				device: device.clone(),
				handle,
				allocation: None,
				size,
				device_address,
			})),
		}
	}

	pub fn handle(&self) -> vk::Buffer {
		self.inner.lock().unwrap().handle
	}
}

impl Buffer for VkBuffer {
	fn size(&self) -> u64 {
		self.inner.lock().unwrap().size
	}

	fn address(&self) -> u64 {
		self.inner.lock().unwrap().device_address
	}

	fn flush(&mut self, _rng: Range<u64>) {}

	fn map(&mut self) -> RhiResult<*mut u8> {
		let inner = self.inner.lock().unwrap();
		if let Some(alloc) = &inner.allocation
			&& let Some(ptr) = alloc.mapped_ptr()
		{
			return Ok(ptr.as_ptr() as *mut u8);
		}
		Err(RhiError::BackendError(
			"Buffer memory is not host visible or cannot be mapped".into(),
		))
	}

	fn unmap(&mut self) {
		// gpu-allocator persistently maps host visible allocations
	}
}
