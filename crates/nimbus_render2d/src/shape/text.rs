/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


use std::sync::Arc;

use nimbus_math::{Color, Vec2};
use nimbus_rhi::{
	Format, MsaaSamples, PipelineGraphics, PipelineGraphicsBuilder, PipelineLayoutBuilder,
	PipelineManager, PolygonMode, PrimitiveTopology, PushConstantSlot, ShaderBuilder, ShaderStage,
	VT,
};

use crate::Font;


pub static TEXT_VERT_SPV: &[u8] = include_bytes!("../../shaders/text.vert.spv");
pub static TEXT_FRAG_SPV: &[u8] = include_bytes!("../../shaders/text.frag.spv");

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
	pub fn new(
		text: &'a str,
		font: Font<'fface>,
		size: f32,
		pos: Vec2<f32>,
		color: Color<f32>,
	) -> Self {
		Self {
			text,
			font,
			size,
			pos,
			color,
		}
	}
}


#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct TextPushConstants {
	pub glyph_addr: u64,
	pub screen_size: [f32; 2],
	pub texture_id: u32,
	pub _pad: u32,
}

pub struct TextPipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl TextPipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format) -> Self {
		let vert_shader = ShaderBuilder::new(ShaderStage::Vertex, TEXT_VERT_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create text vertex shader");
		let frag_shader = ShaderBuilder::new(ShaderStage::Pixel, TEXT_FRAG_SPV, "main")
			.build(pipeline_manager)
			.expect("Failed to create text fragment shader");

		let layout = PipelineLayoutBuilder::new(vec![PushConstantSlot {
			stage: ShaderStage::Vertex | ShaderStage::Pixel,
			types: vec![VT::new(
				std::mem::size_of::<TextPushConstants>() as u64,
				4,
				Format::Undefined,
				1,
			)],
		}])
		.build(pipeline_manager)
		.expect("Failed to create text pipeline layout");

		let pipeline = PipelineGraphicsBuilder::new(
			layout.as_ref(),
			vec![vert_shader.as_ref(), frag_shader.as_ref()],
		)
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
