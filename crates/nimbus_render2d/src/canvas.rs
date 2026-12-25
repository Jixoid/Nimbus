// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

use nimbus_math::Rect;
use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Allocator, Buffer, BufferBuilder, BufferUsage, Device, Format, PipelineManager, RecordGraphics,
	Rect2D, ShaderStage, Uploader,
};

use crate::{CurveShape, RectShape, TextShape};
use crate::atlas::GlyphAtlas;
use crate::{CurveInstance, CurvePipeline, CurvePushConstants};
use crate::{RectInstance, RectPipeline, RectPushConstants};
use crate::{GlyphInstance, TextPipeline, TextPushConstants};

const INITIAL_BUFFER_CAPACITY: usize = 1024;
const FRAME_BUFFER_SLOTS: usize = 3;


#[derive(Copy, Clone, Debug, PartialEq)]
pub enum DrawBatch {
	/// `texture` is only set where the device has no texture array.
	Rects { start: u32, count: u32, clip: Option<Rect<f32>>, texture: Option<u32> },
	Text { start: u32, count: u32, clip: Option<Rect<f32>> },
	Curves { start: u32, count: u32, clip: Option<Rect<f32>> },
}

impl DrawBatch {
	pub fn clip(&self) -> Option<Rect<f32>> {
		match self {
			DrawBatch::Rects { clip, .. } | DrawBatch::Text { clip, .. } | DrawBatch::Curves { clip, .. } => *clip,
		}
	}
}


#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CanvasTransform {
	pub origin: [f32; 2],
	pub scale: [f32; 2],
}


pub struct Canvas2D {
	rect_pipeline: RectPipeline,
	text_pipeline: TextPipeline,
	curve_pipeline: CurvePipeline,
	atlas: GlyphAtlas,
	rect_instances: Vec<RectInstance>,
	glyph_instances: Vec<GlyphInstance>,
	curve_instances: Vec<CurveInstance>,
	batches: Vec<DrawBatch>,
	clip_stack: Vec<Rect<f32>>,
	transform_stack: Vec<CanvasTransform>,
	rect_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	glyph_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
	curve_buffers: [Option<Box<dyn Buffer>>; FRAME_BUFFER_SLOTS],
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
		let atlas = GlyphAtlas::new(device, allocator);

		Self {
			rect_pipeline,
			text_pipeline,
			curve_pipeline,
			atlas,
			rect_instances: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			glyph_instances: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			curve_instances: Vec::with_capacity(256),
			batches: Vec::with_capacity(INITIAL_BUFFER_CAPACITY),
			clip_stack: Vec::new(),
			transform_stack: Vec::new(),
			rect_buffers: std::array::from_fn(|_| None),
			glyph_buffers: std::array::from_fn(|_| None),
			curve_buffers: std::array::from_fn(|_| None),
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
		self.rect_instances.clear();
		self.glyph_instances.clear();
		self.curve_instances.clear();
		self.batches.clear();
		self.clip_stack.clear();
		self.transform_stack.clear();
	}

	pub fn push_stretch(&mut self, origin: [f32; 2], scale: [f32; 2]) {
		let next = match self.transform_stack.last() {
			Some(prev) => CanvasTransform {
				origin: [
					prev.origin[0] + (origin[0] - prev.origin[0]) * prev.scale[0],
					prev.origin[1] + (origin[1] - prev.origin[1]) * prev.scale[1],
				],
				scale: [prev.scale[0] * scale[0], prev.scale[1] * scale[1]],
			},
			None => CanvasTransform { origin, scale },
		};
		self.transform_stack.push(next);
	}

	pub fn pop_stretch(&mut self) {
		self.transform_stack.pop();
	}

	pub fn current_transform(&self) -> Option<CanvasTransform> {
		self.transform_stack.last().copied()
	}

	pub fn push_clip(&mut self, clip: Rect<f32>) {
		let transformed = match self.transform_stack.last() {
			Some(t) => Rect::new(
				t.origin[0] + (clip.x() - t.origin[0]) * t.scale[0],
				t.origin[1] + (clip.y() - t.origin[1]) * t.scale[1],
				clip.width() * t.scale[0],
				clip.height() * t.scale[1],
			),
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

	pub fn current_clip(&self) -> Option<Rect<f32>> {
		self.clip_stack.last().copied()
	}

	// Draw API
	pub fn draw<T>(&mut self, shape: T)
	where
		T: DrawShape,
	{
		DrawShape::draw(self, shape);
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

		#[derive(Copy, Clone, PartialEq, Eq)]
		enum ActivePipeline {
			Rect,
			Text,
			Curve,
		}

		let mut current_scissor: Option<Rect2D> = None;
		let mut active_pipeline: Option<ActivePipeline> = None;
		let mut rect_texture = None;

		for batch in &self.batches {
			let desired_scissor = match batch.clip() {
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

			match batch {
				DrawBatch::Rects { start, count, texture, .. } => {
					if let Some(buf) = &self.rect_buffers[slot] {
						if active_pipeline != Some(ActivePipeline::Rect) {
							rec.bind_pipeline(self.rect_pipeline.pipeline());
							rec.bind_vertex_buffer(0, buf.as_ref(), 0);
							let pc = RectPushConstants {
								screen_size,
							};
							rec.push_constant(ShaderStage::Vertex, 0, &pc);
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
							let pc = TextPushConstants {
								screen_size,
								texture_id: self.atlas.texture_id(),
								_pad: 0,
							};
							rec.push_constant(ShaderStage::Vertex | ShaderStage::Pixel, 0, &pc);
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
							let pc = CurvePushConstants {
								screen_size,
							};
							rec.push_constant(ShaderStage::Vertex, 0, &pc);
							active_pipeline = Some(ActivePipeline::Curve);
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
			shape.inst.rect = [
				t.origin[0] + (x - t.origin[0]) * t.scale[0],
				t.origin[1] + (y - t.origin[1]) * t.scale[1],
				w * t.scale[0],
				h * t.scale[1],
			];
		}
		let clip = canvas.current_clip();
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
		let clip = canvas.current_clip();
		let start = canvas.curve_instances.len() as u32;
		let added = shape.count as u32;
		let tf = canvas.current_transform();
		for mut inst in shape.instances[..shape.count].iter().copied() {
			if let Some(t) = tf {
				inst.p0 = [
					t.origin[0] + (inst.p0[0] - t.origin[0]) * t.scale[0],
					t.origin[1] + (inst.p0[1] - t.origin[1]) * t.scale[1],
				];
				inst.p1 = [
					t.origin[0] + (inst.p1[0] - t.origin[0]) * t.scale[0],
					t.origin[1] + (inst.p1[1] - t.origin[1]) * t.scale[1],
				];
				inst.p2 = [
					t.origin[0] + (inst.p2[0] - t.origin[0]) * t.scale[0],
					t.origin[1] + (inst.p2[1] - t.origin[1]) * t.scale[1],
				];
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
		let mut pen_x = shape.pos[0];
		let mut pen_y = shape.pos[1] + line_height * 0.8;
		let clip = canvas.current_clip();
		let start_glyph_idx = canvas.glyph_instances.len() as u32;

		for ch in shape.text.chars() {
			if ch == '\n' {
				pen_x = shape.pos[0];
				pen_y += line_height;
				continue;
			}

			if let Some(glyph) = canvas.atlas.get_or_cache(shape.font.id(), ch, phys_px, &shape.font.face().inner) {
				if glyph.size[0] > 0.0 && glyph.size[1] > 0.0 {
					let mut gw = glyph.size[0] / scale;
					let mut gh = glyph.size[1] / scale;
					let mut gx = pen_x + glyph.offset[0] / scale;
					let mut gy = pen_y - glyph.offset[1] / scale - gh;
					if let Some(t) = canvas.current_transform() {
						gx = t.origin[0] + (gx - t.origin[0]) * t.scale[0];
						gy = t.origin[1] + (gy - t.origin[1]) * t.scale[1];
						gw *= t.scale[0];
						gh *= t.scale[1];
					}

					canvas.glyph_instances.push(GlyphInstance {
						rect: [gx, gy, gw, gh],
						uv_rect: glyph.uv_rect,
						color: shape.color.to_array(),
					});
				}
				pen_x += glyph.advance / scale;
			}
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
