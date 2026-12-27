// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Mutex;

use nimbus_rhi::{RhiError, RhiResult, Sampler2, TextureSlot, View2};

use crate::{WgpuDevice, WgpuSampler2, WgpuView2};


/// The bind groups of all textures, by texture id.
pub(crate) struct TextureHeap {
	pub layout: wgpu::BindGroupLayout,
	/// For draws that use no texture, as a group has to be bound nevertheless.
	pub none: wgpu::BindGroup,
	slots: Mutex<Vec<Option<wgpu::BindGroup>>>,
}

impl TextureHeap {
	pub fn new(device: &wgpu::Device) -> Self {
		let stages = wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE;
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("texture"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: stages,
					ty: wgpu::BindingType::Texture {
						sample_type: wgpu::TextureSampleType::Float { filterable: true },
						view_dimension: wgpu::TextureViewDimension::D2,
						multisampled: false,
					},
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: stages,
					ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
					count: None,
				},
			],
		});
		let texture = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("no texture"),
			size: wgpu::Extent3d::default(),
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
			texture_binding_view_dimension: None,
		});
		let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
		Self {
			none: Self::group(device, &layout, &view, &sampler),
			layout,
			slots: Mutex::default(),
		}
	}

	fn group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
		device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("texture"),
			layout,
			entries: &[
				wgpu::BindGroupEntry {
					binding: 0,
					resource: wgpu::BindingResource::TextureView(view),
				},
				wgpu::BindGroupEntry {
					binding: 1,
					resource: wgpu::BindingResource::Sampler(sampler),
				},
			],
		})
	}

	pub fn insert(&self, device: &wgpu::Device, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<u32> {
		let group = self.group_of(device, view, sampler)?;
		let mut slots = self.slots.lock().unwrap();
		let id = slots.iter().position(Option::is_none).unwrap_or(slots.len());
		if id == slots.len() {
			slots.push(None);
		}
		slots[id] = Some(group);
		Ok(id as u32)
	}

	pub fn update(&self, device: &wgpu::Device, id: u32, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<()> {
		let group = self.group_of(device, view, sampler)?;
		if let Some(slot) = self.slots.lock().unwrap().get_mut(id as usize) {
			*slot = Some(group);
		}
		Ok(())
	}

	fn group_of(&self, device: &wgpu::Device, view: &dyn View2, sampler: &dyn Sampler2) -> RhiResult<wgpu::BindGroup> {
		let view = view.as_any().downcast_ref::<WgpuView2>().expect("Invalid View2 backend type");
		let sampler = sampler
			.as_any()
			.downcast_ref::<WgpuSampler2>()
			.expect("Invalid Sampler2 backend type");
		if !view.filterable() {
			return Err(RhiError::Unsupported(
				"WebGPU samples only textures of numbers that can be filtered".into(),
			));
		}
		Ok(Self::group(device, &self.layout, view.view(), sampler.sampler()))
	}

	pub fn get(&self, id: u32) -> Option<wgpu::BindGroup> {
		self.slots.lock().unwrap().get(id as usize)?.clone()
	}

	pub fn release(&self, id: u32) {
		if let Some(slot) = self.slots.lock().unwrap().get_mut(id as usize) {
			*slot = None;
		}
	}
}


pub struct WgpuTextureSlot {
	pub(crate) device: WgpuDevice,
	pub(crate) id: u32,
}

impl TextureSlot for WgpuTextureSlot {
	fn id(&self) -> u32 {
		self.id
	}

	fn update(&self, view: &dyn View2, sampler: &dyn Sampler2) {
		nimbus_rhi::Device::update_texture_descriptor(&self.device, self.id, view, sampler);
	}
}

impl Drop for WgpuTextureSlot {
	fn drop(&mut self) {
		// Commands that use the bind group keep it.
		self.device.inner().textures.release(self.id);
	}
}
