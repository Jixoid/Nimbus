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

use crate::Font;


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


pub struct TextPipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl TextPipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format, texture_array: bool) -> Self {
		let attributes = [
			(0, Format::V4Float32, 0),
			(1, Format::V4Float32, 16),
			(2, Format::V4Float32, 32),
		];
		Self {
			pipeline: super::pipeline::<GlyphInstance>(pipeline_manager, color_format, texture_array, "text", &attributes),
		}
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
