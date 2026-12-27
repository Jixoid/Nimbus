// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::{debug_assert_matches, sync::Arc};

use crate::{
	AsAny, CullMode, Format, MsaaSamples, PipelineLayout, PipelineManager, PolygonMode, PrimitiveTopology, RhiResult, Shader, VertexBufferLayout,
};


/// Graphics Pipeline Object
pub trait PipelineGraphics: AsAny + Send + Sync {}


/// Graphics Pipeline Builder
pub struct PipelineGraphicsBuilder<'a> {
	pub layout: &'a dyn PipelineLayout,
	pub shaders: Vec<&'a dyn Shader>,
	pub vertex_buffers: Vec<VertexBufferLayout>,
	pub polymode: Option<PolygonMode>,
	pub topology: Option<PrimitiveTopology>,
	pub cull_mode: Option<CullMode>,
	pub color_format: Option<Format>,
	pub depth_format: Option<Format>,
	pub blend_enable: Option<bool>,
	pub depth_write: Option<bool>,
	pub samples: Option<MsaaSamples>,
	pub primitive_restart: Option<bool>,
}

impl<'a> PipelineGraphicsBuilder<'a> {
	pub fn new(layout: &'a dyn PipelineLayout, shaders: Vec<&'a dyn Shader>) -> Self {
		Self {
			layout,
			shaders,
			vertex_buffers: Vec::new(),
			polymode: None,
			topology: None,
			cull_mode: None,
			color_format: None,
			depth_format: None,
			blend_enable: None,
			depth_write: None,
			samples: None,
			primitive_restart: None,
		}
	}

	pub fn build(self, pipemng: &dyn PipelineManager) -> RhiResult<Arc<dyn PipelineGraphics>> {
		pipemng.create_pipeline_graphics(self)
	}


	/// Adds the next vertex buffer; the first one is slot 0.
	pub fn vertex_buffer(mut self, layout: VertexBufferLayout) -> Self {
		self.vertex_buffers.push(layout);
		self
	}

	pub fn polygon_mode(mut self, polymode: PolygonMode) -> Self {
		debug_assert_matches!(self.polymode, None);
		self.polymode = Some(polymode);
		self
	}

	pub fn topology(mut self, topology: PrimitiveTopology) -> Self {
		debug_assert_matches!(self.topology, None);
		self.topology = Some(topology);
		self
	}

	pub fn cull_mode(mut self, cull_mode: CullMode) -> Self {
		debug_assert_matches!(self.cull_mode, None);
		self.cull_mode = Some(cull_mode);
		self
	}

	pub fn color_format(mut self, format: Format) -> Self {
		debug_assert_matches!(self.color_format, None);
		self.color_format = Some(format);
		self
	}

	pub fn depth(mut self, format: Format, write: bool) -> Self {
		debug_assert_matches!(self.depth_format, None);
		debug_assert_matches!(self.depth_write, None);
		self.depth_format = Some(format);
		self.depth_write = Some(write);
		self
	}

	pub fn blend(mut self, enable: bool) -> Self {
		debug_assert_matches!(self.blend_enable, None);
		self.blend_enable = Some(enable);
		self
	}

	pub fn samples(mut self, samples: MsaaSamples) -> Self {
		debug_assert_matches!(self.samples, None);
		self.samples = Some(samples);
		self
	}

	pub fn primitive_restart(mut self, enable: bool) -> Self {
		debug_assert_matches!(self.primitive_restart, None);
		self.primitive_restart = Some(enable);
		self
	}
}
