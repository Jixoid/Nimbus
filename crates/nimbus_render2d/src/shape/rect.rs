// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::f32::consts::TAU;
use std::sync::Arc;

use nimbus_math::{Color, Rect, Vec2};
use nimbus_rhi::{Format, PipelineGraphics, PipelineManager};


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
	/// RGBA
	gradient_to: [u8; 4],
	/// In radians, more than 0. It is 0 without a gradient.
	gradient_angle: f32,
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
				gradient_to: [0; 4],
				gradient_angle: 0.0,
			},
		}
	}


	/// The fill turns into `to` on the way through the rectangle. `angle` is in radians: 0 goes to the right, a quarter turn down.
	/// To fade out, `to` is the same color with an alpha of 0.
	pub fn gradient(mut self, to: Color<f32>, angle: f32) -> Self {
		let angle = angle.rem_euclid(TAU);
		self.inst.gradient_to = to.to_array().map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
		self.inst.gradient_angle = if angle > 0.0 { angle } else { TAU };
		self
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

	/// How far it may draw around its rectangle.
	pub(crate) fn reach(&self) -> f32 {
		let [x, y] = self.inst.shadow_offset;
		2.0 + x.abs().max(y.abs()) + self.inst.shadow_blur * 3.0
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


pub struct RectPipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl RectPipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format, texture_array: bool) -> Self {
		let attributes = [
			(0, Format::V4Float32, 0),
			(1, Format::V4Float32, 16),
			(2, Format::V4Float32, 32),
			(3, Format::V4Float32, 48),
			(4, Format::V4Float32, 64),
			(5, Format::V4Float32, 80),
			(6, Format::Float32, 96),
			(7, Format::Int32U, 100),
			(8, Format::V4Norm8U, 104),
			(9, Format::Float32, 108),
		];
		Self {
			pipeline: super::pipeline::<RectInstance>(pipeline_manager, color_format, texture_array, "rect", &attributes),
		}
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
