// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_math::{Color, Vec2};
use nimbus_rhi::{
	Format, MsaaSamples, PipelineGraphics, PipelineGraphicsBuilder, PipelineLayoutBuilder, PipelineManager, PolygonMode, PrimitiveTopology,
	PushConstantSlot, ShaderBuilder, ShaderStage, VT,
};


pub static TRI_VERT_SPV: &[u8] = include_bytes!("../../shaders/tri.vert.spv");
pub static TRI_FRAG_SPV: &[u8] = include_bytes!("../../shaders/tri.frag.spv");

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TriangleInstance {
	pub p0: [f32; 2],
	pub p1: [f32; 2],
	pub p2: [f32; 2],
	pub radius: f32,
	pub _pad: f32,
	pub color: [f32; 4],
}

const _: () = {
	assert!(std::mem::size_of::<TriangleInstance>() == 48);
	assert!(std::mem::align_of::<TriangleInstance>() == 16);
};


pub struct TriangleShape {
	pub(crate) inst: TriangleInstance,
}

impl TriangleShape {
	pub fn new(p0: Vec2<f32>, p1: Vec2<f32>, p2: Vec2<f32>, color: Color<f32>) -> Self {
		Self {
			inst: TriangleInstance {
				p0: p0.to_array(),
				p1: p1.to_array(),
				p2: p2.to_array(),
				radius: 0.0,
				_pad: 0.0,
				color: color.to_array(),
			},
		}
	}

	pub fn radius(mut self, radius: f32) -> Self {
		self.inst.radius = radius.max(0.0);
		self
	}
}


#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct TrianglePushConstants {
	pub(crate) screen_size: [f32; 2],
}

pub struct TrianglePipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl TrianglePipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format) -> Self {
		let vert_shader = ShaderBuilder::new(ShaderStage::Vertex, TRI_VERT_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create triangle vertex shader");
		let frag_shader = ShaderBuilder::new(ShaderStage::Pixel, TRI_FRAG_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create triangle fragment shader");

		let layout = PipelineLayoutBuilder::new(vec![PushConstantSlot {
			stage: ShaderStage::Vertex,
			types: vec![VT::new(std::mem::size_of::<TrianglePushConstants>() as u64, 4, Format::Undefined, 1)],
		}])
		.build(pipeline_manager)
		.expect("Failed to create triangle pipeline layout");

		let pipeline = PipelineGraphicsBuilder::new(layout.as_ref(), vec![vert_shader.as_ref(), frag_shader.as_ref()])
			.vertex_buffer(super::instance_layout::<TriangleInstance>(&[
				(0, Format::V4Float32, 0),
				(1, Format::V4Float32, 16),
				(2, Format::V4Float32, 32),
			]))
			.polygon_mode(PolygonMode::Fill)
			.topology(PrimitiveTopology::TriangleList)
			.color_format(color_format)
			.depth(Format::Undefined, false)
			.blend(true)
			.samples(MsaaSamples::Off)
			.build(pipeline_manager)
			.expect("Failed to create triangle graphics pipeline");

		Self { pipeline }
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
