// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;

use nimbus_math::{Color, Vec2};
use nimbus_rhi::{Format, PipelineGraphics, PipelineManager};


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


pub struct TrianglePipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl TrianglePipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format) -> Self {
		let attributes = [
			(0, Format::V4Float32, 0),
			(1, Format::V4Float32, 16),
			(2, Format::V4Float32, 32),
		];
		Self {
			pipeline: super::pipeline::<TriangleInstance>(pipeline_manager, color_format, false, "tri", &attributes),
		}
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
