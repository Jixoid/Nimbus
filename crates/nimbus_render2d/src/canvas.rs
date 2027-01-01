// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

use nimbus_math::{Color, Rect, Vec2};
use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, Buffer, BufferBuilder, BufferUsage, Device, Format, PipelineManager, RecordGraphics,
	Rect2D, ShaderStage, Uploader,
};

use crate::{CurveShape, RectShape, TextShape, TriangleShape};
use crate::atlas::GlyphAtlas;
use crate::glyphs;
use crate::{CurveInstance, CurvePipeline};
use crate::{RectInstance, RectPipeline};
use crate::{GlyphInstance, TextPipeline};
use crate::{TriangleInstance, TrianglePipeline};
use crate::shape::CanvasPushConstants;

const INITIAL_BUFFER_CAPACITY: usize = 1024;
const FRAME_BUFFER_SLOTS: usize = 3;


/// A rectangle whose corners are cut off too, in logical pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RoundClip {
	pub rect: Rect<f32>,
	/// Top left, top right, bottom right and bottom left.
	pub radii: [f32; 4],
}

/// Where a batch may draw.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Clip {
	pub rect: Option<Rect<f32>>,
	pub round: Option<RoundClip>,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum DrawBatch {
	/// `texture` is only set where the device has no texture array.
	Rects { start: u32, count: u32, clip: Clip, texture: Option<u32> },
	Text { start: u32, count: u32, clip: Clip },
	Curves { start: u32, count: u32, clip: Clip },
	Triangles { start: u32, count: u32, clip: Clip },
}

impl DrawBatch {
	pub fn clip(&self) -> Clip {
		match self {
			DrawBatch::Rects { clip, .. }
			| DrawBatch::Text { clip, .. }
			| DrawBatch::Curves { clip, .. }
			| DrawBatch::Triangles { clip, .. } => *clip,
		}
	}
}


#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CanvasTransform {
	pub origin: [f32; 2],
	pub scale: [f32; 2],
	pub offset: [f32; 2],
}

impl CanvasTransform {
	pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
		[
			self.origin[0] + (p[0] - self.origin[0]) * self.scale[0] + self.offset[0],
			self.origin[1] + (p[1] - self.origin[1]) * self.scale[1] + self.offset[1],
		]
	}
}


pub struct Canvas2D {
	rect_pipeline: RectPipeline,
	text_pipeline: TextPipeline,
	curve_pipeline: CurvePipeline,
	triangle_pipeline: TrianglePipeline,
	atlas: GlyphAtlas,
	rect_instances: Vec<RectInstance>,
	glyph_instances: Vec<GlyphInstance>,
	curve_instances: Vec<CurveInstance>,
	triangle_instances: Vec<TriangleInstance>,
	batches: Vec<DrawBatch>,
	clip_stack: Vec<Rect<f32>>,
	round_clip_stack: Vec<RoundClip>,
	transform_stack: Vec<CanvasTransform>,
	rect_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	glyph_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	curve_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	triangle_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	frame_slot: usize,
	scale_factor: f32,
	texture_array: bool,
}

impl Canvas2D {
	pub fn new(device: &dyn Device, allocator: &dyn Allocator, pipeline_manager: &dyn PipelineManager, color_format: Format) -> Self {
		let texture_array = device.texture_array();
		let rect_pipeline = RectPipeline::new(pipeline_manager, color_format, texture_array);
		let text_pipeline = TextPipeline::new(pipeline_manager, color_format, texture_array);
		let curve_pipeline = CurvePipeline::new(pipeline_manager, color_format);
		let triangle_pipeline = TrianglePipeline::new(pipeline_manager, color_format);
		let atlas = GlyphAtlas::new(device, allocator);

		Self {
			rect_pipeline,
			text_pipeline,
			curve_pipeline,
			triangle_pipeline,
			atlas,
			rect_instances: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			glyph_instances: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			curve_instances: Vec::with_capacity(256),
			triangle_instances: Vec::with_capacity(256),
			batches: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			clip_stack: Vec::new(),
			round_clip_stack: Vec::new(),
			transform_stack: Vec::new(),
			rect_buffers: std::array::from_fn(|_| None),
			glyph_buffers: std::array::from_fn(|_| None),
			curve_buffers: std::array::from_fn(|_| None),
			triangle_buffers: std::array::from_fn(|_| None),
			frame_slot: 0,
			scale_factor: 1.0,
			texture_array,
		}
	}

	pub fn set_scale_factor(&mut self, scale: f32) {
		self.scale_factor = scale.max(0.5);
	}

	pub fn scale_factor(&self) -> f32 {
		self.scale_factor
	}

	pub fn clear_batches(&mut self) {
		self.atlas.begin_frame();
		self.rect_instances.clear();
		self.glyph_instances.clear();
		self.curve_instances.clear();
		self.triangle_instances.clear();
		self.batches.clear();
		self.clip_stack.clear();
		self.round_clip_stack.clear();
		self.transform_stack.clear();
	}

	/// Whether the frame lacks glyphs that another one will have, as the atlas for them was full.
	pub fn wants_frame(&self) -> bool {
		self.atlas.wants_frame()
	}

	pub fn push_transform(&mut self, origin: [f32; 2], scale: [f32; 2], offset: [f32; 2]) {
		let next = match self.transform_stack.last() {
			Some(prev) => CanvasTransform {
				origin: prev.apply(origin),
				scale: [prev.scale[0] * scale[0], prev.scale[1] * scale[1]],
				offset: [prev.offset[0] + offset[0] * prev.scale[0], prev.offset[1] + offset[1] * prev.scale[1]],
			},
			None => CanvasTransform { origin, scale, offset },
		};
		self.transform_stack.push(next);
	}

	pub fn pop_transform(&mut self) {
		self.transform_stack.pop();
	}

	pub fn push_stretch(&mut self, origin: [f32; 2], scale: [f32; 2]) {
		self.push_transform(origin, scale, [0.0, 0.0]);
	}

	pub fn pop_stretch(&mut self) {
		self.pop_transform();
	}

	pub fn current_transform(&self) -> Option<CanvasTransform> {
		self.transform_stack.last().copied()
	}

	pub fn push_clip(&mut self, clip: Rect<f32>) {
		let transformed = match self.transform_stack.last() {
			Some(t) => {
				let min = t.apply([clip.x(), clip.y()]);
				Rect::new(min[0], min[1], clip.width() * t.scale[0], clip.height() * t.scale[1])
			}
			None => clip,
		};
		let effective = match self.clip_stack.last() {
			Some(parent) => parent.intersection(&transformed).unwrap_or(Rect::ZERO),
			None => transformed,
		};
		self.clip_stack.push(effective);
	}

	pub fn pop_clip(&mut self) {
		self.clip_stack.pop();
	}

	/// Clips to `rect` with round corners. Of nested ones only the innermost rounds its corners.
	pub fn push_round_clip(&mut self, rect: Rect<f32>, radii: [f32; 4]) {
		let round = match self.transform_stack.last() {
			Some(t) => {
				let min = t.apply([rect.x(), rect.y()]);
				RoundClip {
					rect: Rect::new(min[0], min[1], rect.width() * t.scale[0], rect.height() * t.scale[1]),
					radii: radii.map(|r| r * t.scale[0].min(t.scale[1])),
				}
			}
			None => RoundClip { rect, radii },
		};
		self.push_clip(rect);
		self.round_clip_stack.push(round);
	}

	pub fn pop_round_clip(&mut self) {
		self.round_clip_stack.pop();
		self.pop_clip();
	}

	pub fn current_clip(&self) -> Option<Rect<f32>> {
		self.clip_stack.last().copied()
	}

	/// Whether nothing between these corners is inside the clip.
	fn is_clipped_out(&self, min: [f32; 2], max: [f32; 2]) -> bool {
		self
			.current_clip()
			.is_some_and(|clip| max[0] < clip.min.x || max[1] < clip.min.y || min[0] > clip.max.x || min[1] > clip.max.y)
	}

	fn batch_clip(&self) -> Clip {
		Clip {
			rect: self.current_clip(),
			round: self.round_clip_stack.last().copied(),
		}
	}

	// Draw API
	pub fn draw<T>(&mut self, shape: T)
	where
		T: DrawShape,
	{
		DrawShape::draw(self, shape);
	}

	/// Draws a convex or star-shaped polygon as a triangle fan anchored at `points[0]`.
	pub fn draw_polygon(&mut self, points: &[Vec2<f32>], color: Color<f32>) {
		if points.len() < 3 {
			return;
		}
		let p0 = points[0];
		for i in 1..(points.len() - 1) {
			self.draw(TriangleShape::new(p0, points[i], points[i + 1], color));
		}
	}

	pub fn measure_text(&self, text: &str, font_size: f32) -> (f32, f32) {
		crate::FontManager::default_font().measure_text(text, font_size)
	}

	pub fn batches(&self) -> &[DrawBatch] {
		&self.batches
	}

	#[allow(clippy::too_many_arguments)]
	pub fn render(&mut self, rec: &mut dyn RecordGraphics, width: u32, height: u32, allocator: &dyn Allocator, uploader: &dyn Uploader) {
		if self.batches.is_empty() {
			return;
		}

		// Flush any new glyphs to the GPU atlas texture
		self.atlas.update_gpu(uploader);

		let scale = self.scale_factor.max(0.5);
		let screen_size = [width as f32 / scale, height as f32 / scale];
		rec.set_viewport_and_scissor(width, height);

		let slot = self.frame_slot;
		self.frame_slot = (self.frame_slot + 1) % FRAME_BUFFER_SLOTS;

		// Prepare rect buffer for this frame slot if needed
		if !self.rect_instances.is_empty() {
			let byte_size = (self.rect_instances.len() * std::mem::size_of::<RectInstance>()) as u64;

			let needs_realloc = match &self.rect_buffers[slot] {
				Some(buf) => buf.size() < byte_size,
				None => true,
			};

			if needs_realloc {
				let alloc_size = byte_size.max(INITIAL_BUFFER_CAPACITY as u64 * 96).next_power_of_two();
				self.rect_buffers[slot] = Some(
					BufferBuilder::new(alloc_size)
						.usage(BufferUsage::VertexBuffer)
						.create(AllocationCreate::Mapped | AllocationCreate::HostSequentialWrite)
						.location(AllocationLocation::PreferHost)
						.build(allocator),
				);
			}

			if let Some(buf) = &mut self.rect_buffers[slot] {
				let slice = unsafe { std::slice::from_raw_parts(self.rect_instances.as_ptr() as *const u8, byte_size as usize) };
				buf.write_bytes(0, slice).expect("Failed to write rect instances to GPU buffer");
			}
		}

		// Prepare glyph buffer for this frame slot if needed
		if !self.glyph_instances.is_empty() {
			let byte_size = (self.glyph_instances.len() * std::mem::size_of::<GlyphInstance>()) as u64;

			let needs_realloc = match &self.glyph_buffers[slot] {
				Some(buf) => buf.size() < byte_size,
				None => true,
			};

			if needs_realloc {
				let alloc_size = byte_size.max(INITIAL_BUFFER_CAPACITY as u64 * 48).next_power_of_two();
				self.glyph_buffers[slot] = Some(
					BufferBuilder::new(alloc_size)
						.usage(BufferUsage::VertexBuffer)
						.create(AllocationCreate::Mapped | AllocationCreate::HostSequentialWrite)
						.location(AllocationLocation::PreferHost)
						.build(allocator),
				);
			}

			if let Some(buf) = &mut self.glyph_buffers[slot] {
				let slice = unsafe { std::slice::from_raw_parts(self.glyph_instances.as_ptr() as *const u8, byte_size as usize) };
				buf.write_bytes(0, slice).expect("Failed to write glyph instances to GPU buffer");
			}
		}

		// Prepare curve buffer for this frame slot if needed
		if !self.curve_instances.is_empty() {
			let byte_size = (self.curve_instances.len() * std::mem::size_of::<CurveInstance>()) as u64;

			let needs_realloc = match &self.curve_buffers[slot] {
				Some(buf) => buf.size() < byte_size,
				None => true,
			};

			if needs_realloc {
				let alloc_size = byte_size
					.max(256u64 * std::mem::size_of::<CurveInstance>() as u64)
					.next_power_of_two();
				self.curve_buffers[slot] = Some(
					BufferBuilder::new(alloc_size)
						.usage(BufferUsage::VertexBuffer)
						.create(AllocationCreate::Mapped | AllocationCreate::HostSequentialWrite)
						.location(AllocationLocation::PreferHost)
						.build(allocator),
				);
			}

			if let Some(buf) = &mut self.curve_buffers[slot] {
				let slice = unsafe { std::slice::from_raw_parts(self.curve_instances.as_ptr() as *const u8, byte_size as usize) };
				buf.write_bytes(0, slice).expect("Failed to write curve instances to GPU buffer");
			}
		}

		// Prepare triangle buffer for this frame slot if needed
		if !self.triangle_instances.is_empty() {
			let byte_size = (self.triangle_instances.len() * std::mem::size_of::<TriangleInstance>()) as u64;

			let needs_realloc = match &self.triangle_buffers[slot] {
				Some(buf) => buf.size() < byte_size,
				None => true,
			};

			if needs_realloc {
				let alloc_size = byte_size
					.max(256u64 * std::mem::size_of::<TriangleInstance>() as u64)
					.next_power_of_two();
				self.triangle_buffers[slot] = Some(
					BufferBuilder::new(alloc_size)
						.usage(BufferUsage::VertexBuffer)
						.create(AllocationCreate::Mapped | AllocationCreate::HostSequentialWrite)
						.location(AllocationLocation::PreferHost)
						.build(allocator),
				);
			}

			if let Some(buf) = &mut self.triangle_buffers[slot] {
				let slice = unsafe { std::slice::from_raw_parts(self.triangle_instances.as_ptr() as *const u8, byte_size as usize) };
				buf.write_bytes(0, slice).expect("Failed to write triangle instances to GPU buffer");
			}
		}

		#[derive(Copy, Clone, PartialEq, Eq)]
		enum ActivePipeline {
			Rect,
			Text,
			Curve,
			Triangle,
		}

		let mut current_scissor: Option<Rect2D> = None;
		let mut active_pipeline: Option<ActivePipeline> = None;
		let mut rect_texture = None;
		let mut active_round = None;

		for batch in &self.batches {
			let desired_scissor = match batch.clip().rect {
				Some(c) => {
					let x0 = ((c.x() * scale).floor().max(0.0).min(width as f32) as i32).max(0);
					let y0 = ((c.y() * scale).floor().max(0.0).min(height as f32) as i32).max(0);
					let x1 = ((c.max.x * scale).ceil().max(0.0).min(width as f32) as i32).max(x0);
					let y1 = ((c.max.y * scale).ceil().max(0.0).min(height as f32) as i32).max(y0);
					let w = (x1 - x0) as u32;
					let h = (y1 - y0) as u32;
					Rect2D::new(x0, y0, w, h)
				}
				None => Rect2D::new(0, 0, width, height),
			};

			if current_scissor != Some(desired_scissor) {
				rec.set_scissor(desired_scissor.x, desired_scissor.y, desired_scissor.width, desired_scissor.height);
				current_scissor = Some(desired_scissor);
			}

			let round = batch.clip().round;
			if active_round != round {
				active_round = round;
				// The constants go along with the pipeline.
				active_pipeline = None;
			}
			let constants = CanvasPushConstants {
				screen_size,
				texture_id: self.atlas.texture_id(),
				round_clip: round.map_or([0.0; 4], |r| [r.rect.x(), r.rect.y(), r.rect.max.x, r.rect.max.y].map(|v| v * scale)),
				round_clip_radii: round.map_or([0.0; 4], |r| r.radii.map(|v| v * scale)),
				..Default::default()
			};
			let stages = ShaderStage::Vertex | ShaderStage::Pixel;

			match batch {
				DrawBatch::Rects { start, count, texture, .. } => {
					if let Some(buf) = &self.rect_buffers[slot] {
						if active_pipeline != Some(ActivePipeline::Rect) {
							rec.bind_pipeline(self.rect_pipeline.pipeline());
							rec.bind_vertex_buffer(0, buf.as_ref(), 0);
							rec.push_constant(stages, 0, &constants);
							active_pipeline = Some(ActivePipeline::Rect);
							rect_texture = None;
						}
						// The shader needs one, even for rects that do not use it.
						let wanted = texture.or(rect_texture).unwrap_or(self.atlas.texture_id());
						if rect_texture != Some(wanted) {
							rec.bind_texture(wanted);
							rect_texture = Some(wanted);
						}
						rec.draw(6, *count, 0, *start);
					}
				}
				DrawBatch::Text { start, count, .. } => {
					if let Some(buf) = &self.glyph_buffers[slot] {
						if active_pipeline != Some(ActivePipeline::Text) {
							rec.bind_pipeline(self.text_pipeline.pipeline());
							rec.bind_vertex_buffer(0, buf.as_ref(), 0);
							rec.push_constant(stages, 0, &constants);
							rec.bind_texture(self.atlas.texture_id());
							active_pipeline = Some(ActivePipeline::Text);
						}
						rec.draw(6, *count, 0, *start);
					}
				}
				DrawBatch::Curves { start, count, .. } => {
					if let Some(buf) = &self.curve_buffers[slot] {
						if active_pipeline != Some(ActivePipeline::Curve) {
							rec.bind_pipeline(self.curve_pipeline.pipeline());
							rec.bind_vertex_buffer(0, buf.as_ref(), 0);
							rec.push_constant(stages, 0, &constants);
							active_pipeline = Some(ActivePipeline::Curve);
						}
						rec.draw(6, *count, 0, *start);
					}
				}
				DrawBatch::Triangles { start, count, .. } => {
					if let Some(buf) = &self.triangle_buffers[slot] {
						if active_pipeline != Some(ActivePipeline::Triangle) {
							rec.bind_pipeline(self.triangle_pipeline.pipeline());
							rec.bind_vertex_buffer(0, buf.as_ref(), 0);
							rec.push_constant(stages, 0, &constants);
							active_pipeline = Some(ActivePipeline::Triangle);
						}
						rec.draw(6, *count, 0, *start);
					}
				}
			}
		}
	}
}


pub trait DrawShape {
	fn draw(canvas: &mut Canvas2D, shape: Self);
}

impl DrawShape for RectShape {
	fn draw(canvas: &mut Canvas2D, mut shape: Self) {
		if let Some(t) = canvas.current_transform() {
			let [x, y, w, h] = shape.inst.rect;
			let min = t.apply([x, y]);
			shape.inst.rect = [min[0], min[1], w * t.scale[0], h * t.scale[1]];
		}
		let ([x, y, w, h], around) = (shape.inst.rect, shape.reach());
		if canvas.is_clipped_out([x - around, y - around], [x + w + around, y + h + around]) {
			return;
		}
		let clip = canvas.batch_clip();
		let idx = canvas.rect_instances.len() as u32;
		canvas.rect_instances.push(shape.inst);

		let id = shape.inst.texture_id;
		let texture = (!canvas.texture_array && id != u32::MAX).then_some(id);
		if let Some(DrawBatch::Rects {
			count,
			clip: batch_clip,
			texture: batch_texture,
			..
		}) = canvas.batches.last_mut()
			&& *batch_clip == clip
			&& (texture.is_none() || batch_texture.is_none() || *batch_texture == texture)
		{
			*batch_texture = batch_texture.or(texture);
			*count += 1;
			return;
		}

		canvas.batches.push(DrawBatch::Rects {
			start: idx,
			count: 1,
			clip,
			texture,
		});
	}
}

impl DrawShape for CurveShape {
	fn draw(canvas: &mut Canvas2D, shape: Self) {
		if shape.count == 0 {
			return;
		}
		let clip = canvas.batch_clip();
		let start = canvas.curve_instances.len() as u32;
		let added = shape.count as u32;
		let tf = canvas.current_transform();
		for mut inst in shape.instances[..shape.count].iter().copied() {
			if let Some(t) = tf {
				inst.p0 = t.apply(inst.p0);
				if inst.half_sweep > 0.0 {
					inst.p2[0] *= (t.scale[0] * t.scale[1]).abs().sqrt();
				} else {
					inst.p1 = t.apply(inst.p1);
					inst.p2 = t.apply(inst.p2);
				}
			}
			canvas.curve_instances.push(inst);
		}

		if let Some(DrawBatch::Curves {
			count, clip: batch_clip, ..
		}) = canvas.batches.last_mut()
			&& *batch_clip == clip
		{
			*count += added;
			return;
		}

		canvas.batches.push(DrawBatch::Curves { start, count: added, clip });
	}
}

impl DrawShape for TriangleShape {
	fn draw(canvas: &mut Canvas2D, mut shape: Self) {
		if let Some(t) = canvas.current_transform() {
			shape.inst.p0 = t.apply(shape.inst.p0);
			shape.inst.p1 = t.apply(shape.inst.p1);
			shape.inst.p2 = t.apply(shape.inst.p2);
			shape.inst.radius *= (t.scale[0] + t.scale[1]) * 0.5;
		}
		let clip = canvas.batch_clip();
		let start = canvas.triangle_instances.len() as u32;
		canvas.triangle_instances.push(shape.inst);

		if let Some(DrawBatch::Triangles {
			count, clip: batch_clip, ..
		}) = canvas.batches.last_mut()
			&& *batch_clip == clip
		{
			*count += 1;
			return;
		}

		canvas.batches.push(DrawBatch::Triangles { start, count: 1, clip });
	}
}

impl<'a, 'fface> DrawShape for TextShape<'a, 'fface> {
	fn draw(canvas: &mut Canvas2D, shape: Self) {
		let line_height = shape
			.font
			.face()
			.inner
			.horizontal_line_metrics(shape.size)
			.map(|m| m.new_line_size)
			.unwrap_or(shape.size * 1.2);

		let scale = canvas.scale_factor.max(0.5);
		let phys_px = (shape.size * scale).round().max(1.0) as u32;
		let clip = canvas.batch_clip();
		let start_glyph_idx = canvas.glyph_instances.len() as u32;

		let transform = canvas.current_transform();
		let (atlas, instances) = (&mut canvas.atlas, &mut canvas.glyph_instances);
		for (i, line) in shape.text.split('\n').enumerate() {
			let base_y = shape.pos[1] + line_height * (0.8 + i as f32);
			// Marks may be above and below the line.
			let (top, bottom) = ([shape.pos[0] - line_height, base_y - line_height * 2.0], [f32::INFINITY, base_y + line_height * 2.0]);
			let (top, bottom) = transform.map_or((top, bottom), |t| (t.apply(top), t.apply(bottom)));
			if clip.rect.is_some_and(|clip| bottom[1] < clip.min.y || top[1] > clip.max.y || top[0] > clip.max.x) {
				continue;
			}
			glyphs::glyphs(shape.font.face(), line, phys_px as f32, |placed| {
				let glyph = atlas.get_or_cache(shape.font, placed.origin, phys_px);
				if glyph.size[0] <= 0.0 || glyph.size[1] <= 0.0 {
					return;
				}
				let mut gw = glyph.size[0] / scale;
				let mut gh = glyph.size[1] / scale;
				let mut gx = shape.pos[0] + (placed.x + glyph.offset[0]) / scale;
				let mut gy = base_y - (placed.y + glyph.offset[1]) / scale - gh;
				if let Some(t) = transform {
					[gx, gy] = t.apply([gx, gy]);
					gw *= t.scale[0];
					gh *= t.scale[1];
				}
				instances.push(GlyphInstance {
					rect: [gx, gy, gw, gh],
					uv_rect: glyph.uv_rect,
					color: shape.color.to_array(),
				});
			});
		}

		let glyph_count = (canvas.glyph_instances.len() as u32) - start_glyph_idx;
		if glyph_count == 0 {
			return;
		}

		if let Some(DrawBatch::Text {
			count, clip: batch_clip, ..
		}) = canvas.batches.last_mut()
			&& *batch_clip == clip
		{
			*count += glyph_count;
			return;
		}

		canvas.batches.push(DrawBatch::Text {
			start: start_glyph_idx,
			count: glyph_count,
			clip,
		});
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn canvas_transform_applies_scale_and_offset() {
		let tf = CanvasTransform {
			origin: [100.0, 50.0],
			scale: [0.9, 0.9],
			offset: [20.0, -5.0],
		};
		assert_eq!(tf.apply([100.0, 50.0]), [120.0, 45.0]);
		let p = tf.apply([200.0, 150.0]);
		assert!((p[0] - 210.0).abs() < 1e-4);
		assert!((p[1] - 135.0).abs() < 1e-4);
	}

	#[test]
	fn triangle_shape_clamps_radius() {
		let tri = TriangleShape::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(5.0, 10.0), Color::WHITE).radius(-3.0);
		assert_eq!(tri.inst.radius, 0.0);
		let rounded = TriangleShape::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(5.0, 10.0), Color::WHITE).radius(4.0);
		assert_eq!(rounded.inst.radius, 4.0);
	}
}
