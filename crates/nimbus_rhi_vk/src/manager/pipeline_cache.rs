// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use ash::vk;


/// The compiled pipelines of this device. Every pipeline is made through it.
pub struct PipelineCache {
	handle: vk::PipelineCache,
	header: Header,
}

/// What the header of saved data must say to fit this GPU and driver (Vulkan specification, "Pipeline Cache").
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Header {
	vendor_id: u32,
	device_id: u32,
	driver_version: u32,
	uuid: [u8; vk::UUID_SIZE],
}

impl Header {
	fn accepts(&self, data: &[u8]) -> bool {
		let word = |i: usize| data.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
		word(0).is_some_and(|len| len as usize >= 16 + vk::UUID_SIZE)
			&& word(1) == Some(vk::PipelineCacheHeaderVersion::ONE.as_raw() as u32)
			&& word(2) == Some(self.vendor_id)
			&& word(3) == Some(self.device_id)
			&& data.get(16..16 + vk::UUID_SIZE) == Some(&self.uuid[..])
	}
}

impl PipelineCache {
	pub(super) fn new(device: &ash::Device, props: &vk::PhysicalDeviceProperties) -> Result<Self, vk::Result> {
		let handle = unsafe { device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)? };
		Ok(Self {
			handle,
			header: Header {
				vendor_id: props.vendor_id,
				device_id: props.device_id,
				driver_version: props.driver_version,
				uuid: props.pipeline_cache_uuid,
			},
		})
	}

	pub fn handle(&self) -> vk::PipelineCache {
		self.handle
	}

	pub(super) fn key(&self) -> String {
		let Header { vendor_id, device_id, driver_version, uuid } = self.header;
		let uuid: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
		format!("vulkan-{vendor_id:04x}-{device_id:04x}-{driver_version:08x}-{uuid}")
	}

	pub(super) fn data(&self, device: &ash::Device) -> Option<Vec<u8>> {
		unsafe { device.get_pipeline_cache_data(self.handle) }.ok()
	}

	pub(super) fn load(&self, device: &ash::Device, data: &[u8]) -> bool {
		if !self.header.accepts(data) {
			return false;
		}
		unsafe {
			let Ok(saved) = device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default().initial_data(data), None) else {
				return false;
			};
			let merged = device.merge_pipeline_caches(self.handle, &[saved]).is_ok();
			device.destroy_pipeline_cache(saved, None);
			merged
		}
	}

	pub(super) fn destroy(&self, device: &ash::Device) {
		unsafe { device.destroy_pipeline_cache(self.handle, None) };
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_data_of_this_driver_is_accepted() {
		let header = Header { vendor_id: 0x8086, device_id: 7, driver_version: 1, uuid: [3; 16] };
		let mut data = Vec::new();
		for word in [32u32, 1, 0x8086, 7] {
			data.extend(word.to_le_bytes());
		}
		data.extend([3; 16]);
		assert!(header.accepts(&data));
		assert!(!header.accepts(&data[..20]));
		assert!(!header.accepts(&[]));
		data[31] = 4;
		assert!(!header.accepts(&data));
	}
}
