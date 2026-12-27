// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Mutex;
use ash::vk;

use nimbus_rhi::{RhiError, RhiResult};


pub(super) const MAX_TEXTURES: u32 = 4096;
const SETS_PER_POOL: u32 = 128;

/// The descriptors of all textures: images in binding 0, their samplers in binding 1. Devices with descriptor indexing keep them in one array, others in a set for each texture.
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
	pub(super) fn new(device: &ash::Device, array: bool) -> Result<Self, vk::Result> {
		let bindings = [(0, vk::DescriptorType::SAMPLED_IMAGE), (1, vk::DescriptorType::SAMPLER)].map(|(binding, kind)| {
			vk::DescriptorSetLayoutBinding::default()
				.binding(binding)
				.descriptor_type(kind)
				.descriptor_count(if array { MAX_TEXTURES } else { 1 })
				.stage_flags(vk::ShaderStageFlags::FRAGMENT | vk::ShaderStageFlags::COMPUTE)
		});
		let binding_flags = [vk::DescriptorBindingFlags::PARTIALLY_BOUND | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND; 2];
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
		let sizes = [vk::DescriptorType::SAMPLED_IMAGE, vk::DescriptorType::SAMPLER]
			.map(|kind| vk::DescriptorPoolSize::default().ty(kind).descriptor_count(textures));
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

	pub(super) fn acquire(&self, device: &ash::Device) -> RhiResult<u32> {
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

	pub(super) fn release(&self, id: u32) {
		self.slots.lock().unwrap().release(id);
	}

	/// Where the descriptors of a texture are: the set and the index in it.
	pub(super) fn place(&self, id: u32) -> Option<(vk::DescriptorSet, u32)> {
		match &self.sets {
			TextureSets::Array { set, .. } => Some((*set, id)),
			TextureSets::Single(_) => self.single_set(id).map(|set| (set, 0)),
		}
	}

	pub(super) fn destroy(&self, device: &ash::Device) {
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
struct SlotPool {
	next: u32,
	capacity: u32,
	free: Vec<u32>,
}

impl SlotPool {
	fn new(capacity: u32) -> Self {
		Self {
			next: 0,
			capacity,
			free: Vec::new(),
		}
	}

	fn acquire(&mut self) -> Option<u32> {
		if let Some(id) = self.free.pop() {
			return Some(id);
		}
		if self.next == self.capacity {
			return None;
		}
		self.next += 1;
		Some(self.next - 1)
	}

	fn release(&mut self, id: u32) {
		debug_assert!(id < self.next && !self.free.contains(&id), "texture slot {id} is not in use");
		self.free.push(id);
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
