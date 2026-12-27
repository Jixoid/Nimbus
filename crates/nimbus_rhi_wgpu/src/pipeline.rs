// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_rhi::{
	CullMode, Format, MsaaSamples, PipelineCompute, PipelineComputeBuilder, PipelineGraphics, PipelineGraphicsBuilder, PipelineLayout,
	PipelineLayoutBuilder, PipelineManager, PolygonMode, PrimitiveTopology, RhiError, RhiResult, Shader, ShaderBuilder, ShaderFormat,
	ShaderStage,
};

use crate::command::MAX_PUSH_CONSTANTS;
use crate::{WgpuDevice, convert};


pub struct WgpuShader {
	module: wgpu::ShaderModule,
	stage: ShaderStage,
	entry: String,
}

impl Shader for WgpuShader {}

/// All pipelines have the same layout.
pub struct WgpuPipelineLayout;

impl PipelineLayout for WgpuPipelineLayout {}

pub struct WgpuPipelineGraphics {
	pub(crate) pipeline: wgpu::RenderPipeline,
}

impl PipelineGraphics for WgpuPipelineGraphics {}

pub struct WgpuPipelineCompute {
	pub(crate) pipeline: wgpu::ComputePipeline,
}

impl PipelineCompute for WgpuPipelineCompute {}


#[derive(Clone)]
pub struct WgpuPipelineManager {
	pub(crate) device: WgpuDevice,
}

fn shader(shader: &dyn Shader) -> RhiResult<&WgpuShader> {
	shader
		.as_any()
		.downcast_ref::<WgpuShader>()
		.ok_or_else(|| RhiError::PipelineCreation("Invalid Shader backend type".into()))
}

fn defined(format: Option<Format>) -> RhiResult<Option<wgpu::TextureFormat>> {
	format
		.filter(|&format| format != Format::Undefined)
		.map(convert::texture_format)
		.transpose()
}

impl PipelineManager for WgpuPipelineManager {
	fn shader_format(&self) -> ShaderFormat {
		ShaderFormat::Wgsl
	}

	fn create_shader(&self, desc: ShaderBuilder) -> RhiResult<Box<dyn Shader>> {
		let code = std::str::from_utf8(desc.code).map_err(|_| RhiError::ShaderCompilation("the shader is not WGSL".into()))?;
		Ok(Box::new(WgpuShader {
			module: self.device.inner().device.create_shader_module(wgpu::ShaderModuleDescriptor {
				label: Some(desc.entry),
				source: wgpu::ShaderSource::Wgsl(code.into()),
			}),
			stage: desc.stage,
			entry: desc.entry.to_owned(),
		}))
	}

	fn create_pipeline_layout(&self, desc: PipelineLayoutBuilder) -> RhiResult<Arc<dyn PipelineLayout>> {
		let size: u64 = desc
			.push
			.iter()
			.flat_map(|slot| &slot.types)
			.map(|ty| ty.size() * u64::from(ty.count().max(1)))
			.sum();
		if size > MAX_PUSH_CONSTANTS as u64 {
			return Err(RhiError::Unsupported(format!(
				"push constants of {size} bytes; there are at most {MAX_PUSH_CONSTANTS}"
			)));
		}
		Ok(Arc::new(WgpuPipelineLayout))
	}

	fn create_pipeline_graphics(&self, desc: PipelineGraphicsBuilder) -> RhiResult<Arc<dyn PipelineGraphics>> {
		let inner = self.device.inner();
		if desc.polymode.unwrap_or(PolygonMode::Fill) != PolygonMode::Fill {
			return Err(RhiError::Unsupported("WebGPU only fills polygons".into()));
		}
		let mut vertex = None;
		let mut fragment = None;
		for &module in &desc.shaders {
			let module = shader(module)?;
			if module.stage.contains(ShaderStage::Vertex) {
				vertex = Some(module);
			} else if module.stage.contains(ShaderStage::Pixel) {
				fragment = Some(module);
			}
		}
		let vertex = vertex.ok_or_else(|| RhiError::PipelineCreation("a graphics pipeline needs a vertex shader".into()))?;

		let attributes: Vec<Vec<wgpu::VertexAttribute>> = desc
			.vertex_buffers
			.iter()
			.map(|buffer| {
				buffer
					.attributes
					.iter()
					.map(|attribute| {
						Ok(wgpu::VertexAttribute {
							format: convert::vertex_format(attribute.format)?,
							offset: attribute.offset.into(),
							shader_location: attribute.location,
						})
					})
					.collect()
			})
			.collect::<RhiResult<_>>()?;
		let buffers: Vec<_> = desc
			.vertex_buffers
			.iter()
			.zip(&attributes)
			.map(|(buffer, attributes)| {
				Some(wgpu::VertexBufferLayout {
					array_stride: buffer.stride.into(),
					step_mode: if buffer.per_instance {
						wgpu::VertexStepMode::Instance
					} else {
						wgpu::VertexStepMode::Vertex
					},
					attributes,
				})
			})
			.collect();

		let topology = desc.topology.unwrap_or(PrimitiveTopology::TriangleList);
		let color = defined(desc.color_format)?;
		let depth = defined(desc.depth_format)?;
		let triangles = matches!(topology, PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip);
		// The same as in `nimbus_rhi_vk`.
		let cull_mode = desc.cull_mode.unwrap_or(if depth.is_some() && triangles {
			CullMode::Back
		} else {
			CullMode::None
		});
		let topology = convert::topology(topology)?;

		let over = |src_factor| wgpu::BlendComponent {
			src_factor,
			dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
			operation: wgpu::BlendOperation::Add,
		};
		let blend = desc.blend_enable.unwrap_or(false).then_some(wgpu::BlendState {
			color: over(wgpu::BlendFactor::SrcAlpha),
			alpha: over(wgpu::BlendFactor::One),
		});
		let targets = color.map(|format| {
			Some(wgpu::ColorTargetState {
				format,
				blend,
				write_mask: wgpu::ColorWrites::ALL,
			})
		});

		let pipeline = inner.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
			label: Some(&vertex.entry),
			layout: Some(&inner.pipeline_layout),
			vertex: wgpu::VertexState {
				module: &vertex.module,
				entry_point: Some(&vertex.entry),
				compilation_options: Default::default(),
				buffers: &buffers,
			},
			primitive: wgpu::PrimitiveState {
				topology,
				// WebGPU restarts strips always, and wants to know at which index.
				strip_index_format: topology.is_strip().then_some(wgpu::IndexFormat::Uint32),
				front_face: wgpu::FrontFace::Ccw,
				cull_mode: convert::cull_mode(cull_mode),
				..Default::default()
			},
			depth_stencil: depth.map(|format| wgpu::DepthStencilState {
				format,
				depth_write_enabled: Some(desc.depth_write.unwrap_or(true)),
				depth_compare: Some(wgpu::CompareFunction::LessEqual),
				stencil: Default::default(),
				bias: if color.is_none() && triangles {
					wgpu::DepthBiasState {
						constant: 1,
						slope_scale: 1.75,
						clamp: 0.0,
					}
				} else {
					Default::default()
				},
			}),
			multisample: wgpu::MultisampleState {
				count: desc.samples.unwrap_or(MsaaSamples::Off).count(),
				..Default::default()
			},
			fragment: fragment.map(|fragment| wgpu::FragmentState {
				module: &fragment.module,
				entry_point: Some(&fragment.entry),
				compilation_options: Default::default(),
				targets: targets.as_slice(),
			}),
			multiview_mask: None,
			cache: None,
		});
		Ok(Arc::new(WgpuPipelineGraphics { pipeline }))
	}

	fn create_pipeline_compute(&self, desc: PipelineComputeBuilder) -> RhiResult<Arc<dyn PipelineCompute>> {
		let inner = self.device.inner();
		let module = shader(desc.shader)?;
		let pipeline = inner.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
			label: Some(&module.entry),
			layout: Some(&inner.pipeline_layout),
			module: &module.module,
			entry_point: Some(&module.entry),
			compilation_options: Default::default(),
			cache: None,
		});
		Ok(Arc::new(WgpuPipelineCompute { pipeline }))
	}
}
