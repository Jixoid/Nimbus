// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_math::{Color, Rect, Vec2};
use nimbus_rhi::{
	Format, MsaaSamples, PipelineGraphics, PipelineGraphicsBuilder, PipelineLayoutBuilder, PipelineManager, PolygonMode, PrimitiveTopology,
	PushConstantSlot, ShaderBuilder, ShaderStage, VT,
};


pub static RECT_VERT_SPV: &[u8] = include_bytes!("../../shaders/rect.vert.spv");
pub static RECT_FRAG_SPV: &[u8] = include_bytes!("../../shaders/rect.frag.spv");
pub static RECT_ARRAY_FRAG_SPV: &[u8] = include_bytes!("../../shaders/rect_array.frag.spv");

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RectInstance {
	pub(crate) rect: [f32; 4],
	radii: [f32; 4],
	fill_color: [f32; 4],
	border_color: [f32; 4],
	shadow_color: [f32; 4],
	shadow_offset: [f32; 2],
	border_width: f32,
	shadow_blur: f32,
	noise: f32,
	pub(crate) texture_id: u32,
	_pad: [f32; 2],
}

const _: () = {
	assert!(std::mem::size_of::<RectInstance>() == 112);
	assert!(std::mem::align_of::<RectInstance>() == 16);
};


pub struct RectShape {
	pub(crate) inst: RectInstance,
}

impl RectShape {
	pub fn new(rect: Rect<f32>, fill: Color<f32>) -> Self {
		Self {
			inst: RectInstance {
				rect: [rect.x(), rect.y(), rect.width(), rect.height()],
				fill_color: fill.to_array(),
				radii: [0.0; 4],
				border_color: [0.0; 4],
				shadow_color: [0.0; 4],
				shadow_offset: [0.0; 2],
				border_width: 0.0,
				shadow_blur: 0.0,
				noise: 0.0,
				texture_id: u32::MAX,
				_pad: [0.0; 2],
			},
		}
	}


	pub fn border(mut self, color: Color<f32>, width: f32) -> Self {
		self.inst.border_color = color.to_array();
		self.inst.border_width = width;
		self
	}

	pub fn radius(mut self, radii: f32) -> Self {
		self.inst.radii = [radii; 4];
		self
	}

	pub fn radius4(mut self, radii: [f32; 4]) -> Self {
		self.inst.radii = radii;
		self
	}

	pub fn shadow(mut self, color: Color<f32>, offset: Vec2<f32>, blur: f32) -> Self {
		self.inst.shadow_color = color.to_array();
		self.inst.shadow_offset = offset.to_array();
		self.inst.shadow_blur = blur;
		self
	}

	pub fn noise(mut self, intensity: f32) -> Self {
		self.inst.noise = intensity.clamp(0.0, 1.0);
		self
	}

	pub fn texture(mut self, texture_id: u32) -> Self {
		self.inst.texture_id = texture_id;
		self
	}
}


#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct RectPushConstants {
	pub(crate) screen_size: [f32; 2],
}

pub struct RectPipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl RectPipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format, texture_array: bool) -> Self {
		let vert_shader = ShaderBuilder::new(ShaderStage::Vertex, RECT_VERT_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create rect vertex shader");
		let frag_shader = ShaderBuilder::new(ShaderStage::Pixel, if texture_array { RECT_ARRAY_FRAG_SPV } else { RECT_FRAG_SPV }, "main")
			.build(pipeline_manager)
			.expect("Failed to create rect fragment shader");

		let layout = PipelineLayoutBuilder::new(vec![PushConstantSlot {
			stage: ShaderStage::Vertex,
			types: vec![VT::new(std::mem::size_of::<RectPushConstants>() as u64, 4, Format::Undefined, 1)],
		}])
		.build(pipeline_manager)
		.expect("Failed to create rect pipeline layout");

		let pipeline = PipelineGraphicsBuilder::new(layout.as_ref(), vec![vert_shader.as_ref(), frag_shader.as_ref()])
			.vertex_buffer(super::instance_layout::<RectInstance>(&[(0, Format::V4Float32, 0), (1, Format::V4Float32, 16), (2, Format::V4Float32, 32), (3, Format::V4Float32, 48), (4, Format::V4Float32, 64), (5, Format::V4Float32, 80), (6, Format::Float32, 96), (7, Format::Int32U, 100)]))
			.polygon_mode(PolygonMode::Fill)
			.topology(PrimitiveTopology::TriangleList)
			.color_format(color_format)
			.depth(Format::Undefined, false)
			.blend(true)
			.samples(MsaaSamples::Off)
			.build(pipeline_manager)
			.expect("Failed to create rect graphics pipeline");

		Self { pipeline }
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
