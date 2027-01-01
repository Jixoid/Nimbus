// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;
use ash::vk;

use nimbus_rhi::View2;

use crate::manager::DeviceInner;


pub struct View2Inner {
	device: Arc<DeviceInner>,
	handle: vk::ImageView,
}

unsafe impl Send for View2Inner {}
unsafe impl Sync for View2Inner {}

impl Drop for View2Inner {
	fn drop(&mut self) {
		if self.handle != vk::ImageView::null() {
			self.device.compat().render_pass_cache.forget_view(self.device.device(), self.handle);
			unsafe {
				self.device.device().destroy_image_view(self.handle, None);
			}
			self.handle = vk::ImageView::null();
		}
	}
}

#[derive(Clone)]
pub struct VkView2 {
	inner: Arc<View2Inner>,
}

unsafe impl Send for VkView2 {}
unsafe impl Sync for VkView2 {}

impl VkView2 {
	pub fn new(device: &Arc<DeviceInner>, handle: vk::ImageView) -> Self {
		Self {
			inner: Arc::new(View2Inner {
				device: device.clone(),
				handle,
			}),
		}
	}

	pub fn handle(&self) -> vk::ImageView {
		self.inner.handle
	}
}

impl View2 for VkView2 {}
