// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_rhi::{
	Format, MsaaSamples, PipelineGraphics, PipelineGraphicsBuilder, PipelineLayoutBuilder, PipelineManager, PolygonMode, PrimitiveTopology,
	PushConstantSlot, ShaderBuilder, ShaderFormat, ShaderStage, VT, VertexAttribute, VertexBufferLayout,
};


mod curve;
mod rect;
mod text;
mod triangle;

pub use curve::*;
pub use rect::*;
pub use text::*;
pub use triangle::*;


/// `shaders/build_shaders.sh` makes these from the QW sources beside them.
static SPIRV: &[u8] = include_bytes!("../../shaders/render2d.spv");
static SPIRV_ARRAY: &[u8] = include_bytes!("../../shaders/render2d_array.spv");
static WGSL: &[u8] = include_bytes!("../../shaders/render2d.wgsl");

/// What every pipeline gets with a batch; `Push` in `shaders/canvas.qw`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct CanvasPushConstants {
	pub screen_size: [f32; 2],
	pub texture_id: u32,
	pub _pad: u32,
	/// Left, top, right and bottom, in pixels of the target.
	pub round_clip: [f32; 4],
	pub round_clip_radii: [f32; 4],
}

/// The pipeline with the shaders `<name>_vs` and `<name>_fs`. `attributes` are (location, format, offset in `T`).
/// With `texture_array` the fragment shader indexes the array of all textures.
fn pipeline<T>(
	pipeline_manager: &dyn PipelineManager,
	color_format: Format,
	texture_array: bool,
	name: &str,
	attributes: &[(u32, Format, u32)],
) -> Arc<dyn PipelineGraphics> {
	let (vertex, fragment) = match pipeline_manager.shader_format() {
		ShaderFormat::SpirV => (SPIRV, if texture_array { SPIRV_ARRAY } else { SPIRV }),
		ShaderFormat::Wgsl => (WGSL, WGSL),
	};
	let shader = |stage, code, suffix: &str| {
		ShaderBuilder::new(stage, code, &format!("{name}_{suffix}"))
			.build(pipeline_manager)
			.unwrap_or_else(|e| panic!("Failed to create the shader {name}_{suffix}: {e}"))
	};
	let vertex = shader(ShaderStage::Vertex, vertex, "vs");
	let fragment = shader(ShaderStage::Pixel, fragment, "fs");

	let layout = PipelineLayoutBuilder::new(vec![PushConstantSlot {
		stage: ShaderStage::Vertex | ShaderStage::Pixel,
		types: vec![VT::new(std::mem::size_of::<CanvasPushConstants>() as u64, 4, Format::Undefined, 1)],
	}])
	.build(pipeline_manager)
	.unwrap_or_else(|e| panic!("Failed to create the layout of the {name} pipeline: {e}"));

	let instances = VertexBufferLayout {
		stride: std::mem::size_of::<T>() as u32,
		per_instance: true,
		attributes: attributes
			.iter()
			.map(|&(location, format, offset)| VertexAttribute { location, format, offset })
			.collect(),
	};
	PipelineGraphicsBuilder::new(layout.as_ref(), vec![vertex.as_ref(), fragment.as_ref()])
		.vertex_buffer(instances)
		.polygon_mode(PolygonMode::Fill)
		.topology(PrimitiveTopology::TriangleList)
		.color_format(color_format)
		.depth(Format::Undefined, false)
		.blend(true)
		.samples(MsaaSamples::Off)
		.build(pipeline_manager)
		.unwrap_or_else(|e| panic!("Failed to create the {name} pipeline: {e}"))
}
