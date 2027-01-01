// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::f32::consts::TAU;
use std::sync::Arc;

use nimbus_math::{Color, Vec2};
use nimbus_rhi::{Format, PipelineGraphics, PipelineManager};


#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CurveInstance {
	/// The start, or the center of an arc.
	pub p0: [f32; 2],
	/// The control point, or the direction from the center to the middle of an arc.
	pub p1: [f32; 2],
	/// The end, or the radius of an arc and zero.
	pub p2: [f32; 2],
	pub thickness: f32,
	/// How far an arc goes to both sides of its middle, in radians. Zero for a curve.
	pub half_sweep: f32,
	pub color: [f32; 4],
}

const _: () = {
	assert!(std::mem::size_of::<CurveInstance>() == 48);
	assert!(std::mem::align_of::<CurveInstance>() == 16);
};


pub struct CurveShape {
	pub(crate) instances: [CurveInstance; 2],
	pub(crate) count: usize,
}

impl CurveShape {
	/// Straight line segment with round caps (1 GPU instance).
	pub fn line(p0: Vec2<f32>, p1: Vec2<f32>, thickness: f32, color: Color<f32>) -> Self {
		let mid = Vec2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
		Self::quadratic(p0, mid, p1, thickness, color)
	}

	/// Exact quadratic Bezier curve with round caps (1 GPU instance).
	pub fn quadratic(p0: Vec2<f32>, p1: Vec2<f32>, p2: Vec2<f32>, thickness: f32, color: Color<f32>) -> Self {
		let inst = CurveInstance {
			p0: p0.to_array(),
			p1: p1.to_array(),
			p2: p2.to_array(),
			thickness: thickness.max(0.5),
			half_sweep: 0.0,
			color: color.to_array(),
		};
		Self {
			instances: [inst, CurveInstance::default()],
			count: 1,
		}
	}

	/// Part of a circle with round caps (1 GPU instance). It starts at the angle `start` and goes on for `sweep`, both in radians:
	/// 0 is to the right, and more is clockwise. A `sweep` of a whole turn or more is a ring, and a negative one goes the other way.
	pub fn arc(center: Vec2<f32>, radius: f32, start: f32, sweep: f32, thickness: f32, color: Color<f32>) -> Self {
		let sweep = sweep.clamp(-TAU, TAU);
		let middle = start + sweep * 0.5;
		let inst = CurveInstance {
			p0: center.to_array(),
			p1: [middle.cos(), middle.sin()],
			p2: [radius.max(0.0), 0.0],
			thickness: thickness.max(0.5),
			half_sweep: (sweep.abs() * 0.5).max(Self::SMALLEST_HALF_SWEEP),
			color: color.to_array(),
		};
		Self {
			instances: [inst, CurveInstance::default()],
			count: 1,
		}
	}

	/// An arc that goes nowhere is a dot and still no curve.
	const SMALLEST_HALF_SWEEP: f32 = 1e-4;

	/// Smooth cubic Bezier curve split at t = 0.5 into 2 quadratic Bezier GPU instances.
	pub fn cubic(p0: Vec2<f32>, p1: Vec2<f32>, p2: Vec2<f32>, p3: Vec2<f32>, thickness: f32, color: Color<f32>) -> Self {
		let m01 = (p0 + p1) * 0.5;
		let m12 = (p1 + p2) * 0.5;
		let m23 = (p2 + p3) * 0.5;
		let m012 = (m01 + m12) * 0.5;
		let m123 = (m12 + m23) * 0.5;
		let mid = (m012 + m123) * 0.5;

		// Degree reduction of each half cubic to quadratic: Q = (3*(B+C) - (A+D)) / 4
		let q_left = ((m01 + m012) * 3.0 - (p0 + mid)) * 0.25;
		let q_right = ((m123 + m23) * 3.0 - (mid + p3)) * 0.25;

		let thick = thickness.max(0.5);
		let col = color.to_array();
		Self {
			instances: [
				CurveInstance {
					p0: p0.to_array(),
					p1: q_left.to_array(),
					p2: mid.to_array(),
					thickness: thick,
					half_sweep: 0.0,
					color: col,
				},
				CurveInstance {
					p0: mid.to_array(),
					p1: q_right.to_array(),
					p2: p3.to_array(),
					thickness: thick,
					half_sweep: 0.0,
					color: col,
				},
			],
			count: 2,
		}
	}
}


pub struct CurvePipeline {
	pipeline: Arc<dyn PipelineGraphics>,
}

impl CurvePipeline {
	pub fn new(pipeline_manager: &dyn PipelineManager, color_format: Format) -> Self {
		let attributes = [
			(0, Format::V4Float32, 0),
			(1, Format::V4Float32, 16),
			(2, Format::V4Float32, 32),
		];
		Self {
			pipeline: super::pipeline::<CurveInstance>(pipeline_manager, color_format, false, "curve", &attributes),
		}
	}

	pub fn pipeline(&self) -> &dyn PipelineGraphics {
		self.pipeline.as_ref()
	}
}
