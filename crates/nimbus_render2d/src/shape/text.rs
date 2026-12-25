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

use crate::Font;


pub static TEXT_VERT_SPV: &[u8] = include_bytes!("../../shaders/text.vert.spv");
pub static TEXT_FRAG_SPV: &[u8] = include_bytes!("../../shaders/text.frag.spv");
pub static TEXT_ARRAY_FRAG_SPV: &[u8] = include_bytes!("../../shaders/text_array.frag.spv");

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GlyphInstance {
	pub rect: [f32; 4],
	pub uv_rect: [f32; 4],
	pub color: [f32; 4],
}

const _: () = {
	assert!(std::mem::size_of::<GlyphInstance>() == 48);
	assert!(std::mem::align_of::<GlyphInstance>() == 16);
};


pub struct TextShape<'a, 'fface> {
	pub(crate) text: &'a str,
	pub(crate) font: Font<'fface>,
	pub(crate) size: f32,
	pub(crate) pos: Vec2<f32>,
	pub(crate) color: Color<f32>,
}

impl<'a, 'fface> TextShape<'a, 'fface> {
	pub fn new(text: &'a str, font: Font<'fface>, size: f32, pos: Vec2<f32>, color: Color<f32>) -> Self {
		Self {
			text,
			font,
			size,
			pos,
			color,
		}
	}
}


#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct TextPushConstants {
	pub screen_size: [f32; 2],
	pub texture_id: u32,
	pub _pad: u32,
}

pub struct TextPipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl TextPipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format, texture_array: bool) -> Self {
		let vert_shader = ShaderBuilder::new(ShaderStage::Vertex, TEXT_VERT_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create text vertex shader");
		let frag_shader = ShaderBuilder::new(ShaderStage::Pixel, if texture_array { TEXT_ARRAY_FRAG_SPV } else { TEXT_FRAG_SPV }, "main")
			.build(pipeline_manager)
			.expect("Failed to create text fragment shader");

		let layout = PipelineLayoutBuilder::new(vec![PushConstantSlot {
			stage: ShaderStage::Vertex | ShaderStage::Pixel,
			types: vec![VT::new(std::mem::size_of::<TextPushConstants>() as u64, 4, Format::Undefined, 1)],
		}])
		.build(pipeline_manager)
		.expect("Failed to create text pipeline layout");

		let pipeline = PipelineGraphicsBuilder::new(layout.as_ref(), vec![vert_shader.as_ref(), frag_shader.as_ref()])
			.vertex_buffer(super::instance_layout::<GlyphInstance>(&[(0, Format::V4Float32, 0), (1, Format::V4Float32, 16), (2, Format::V4Float32, 32)]))
			.polygon_mode(PolygonMode::Fill)
			.topology(PrimitiveTopology::TriangleList)
			.color_format(color_format)
			.depth(Format::Undefined, false)
			.blend(true)
			.samples(MsaaSamples::Off)
			.build(pipeline_manager)
			.expect("Failed to create text graphics pipeline");

		Self { pipeline }
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
