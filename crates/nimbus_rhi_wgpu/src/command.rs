// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Mutex;

use nimbus_except::*;
use nimbus_math::Vec4;
use nimbus_rhi::{
	Buffer, Command, CommandManager, CommandState, IndexType, PipelineCompute, PipelineGraphics, RecordCompute, RecordGraphics, RenderTarget,
	RhiResult, ShaderStage,
};

use crate::{WgpuBuffer, WgpuDevice, WgpuPipelineCompute, WgpuPipelineGraphics, WgpuRenderTarget, convert};


/// The most bytes of push constants. Each draw that changes them takes this much of a [`PushBlock`].
pub(crate) const MAX_PUSH_CONSTANTS: usize = 256;
const PUSHES_PER_BLOCK: usize = 256;
const TEXTURE_GROUP: u32 = 0;
const PUSH_GROUP: u32 = 3;

/// A uniform buffer with the push constants of many draws.
pub(crate) struct PushBlock {
	buffer: wgpu::Buffer,
	group: wgpu::BindGroup,
}

/// The blocks that no command uses.
pub(crate) struct PushPool {
	pub layout: wgpu::BindGroupLayout,
	free: Mutex<Vec<PushBlock>>,
}

impl PushPool {
	pub fn new(device: &wgpu::Device) -> Self {
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("push constants"),
			entries: &[wgpu::BindGroupLayoutEntry {
				binding: 0,
				visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
				ty: wgpu::BindingType::Buffer {
					ty: wgpu::BufferBindingType::Uniform,
					has_dynamic_offset: true,
					min_binding_size: None,
				},
				count: None,
			}],
		});
		Self {
			layout,
			free: Mutex::default(),
		}
	}

	fn take(&self, device: &wgpu::Device) -> PushBlock {
		if let Some(block) = self.free.lock().unwrap().pop() {
			return block;
		}
		let buffer = device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("push constants"),
			size: (MAX_PUSH_CONSTANTS * PUSHES_PER_BLOCK) as u64,
			usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("push constants"),
			layout: &self.layout,
			entries: &[wgpu::BindGroupEntry {
				binding: 0,
				resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
					buffer: &buffer,
					offset: 0,
					size: wgpu::BufferSize::new(MAX_PUSH_CONSTANTS as u64),
				}),
			}],
		});
		PushBlock { buffer, group }
	}
}


/// The push constants of the pass being recorded.
struct Push {
	now: [u8; MAX_PUSH_CONSTANTS],
	/// Whether `now` still has to be bound for the next draw.
	changed: bool,
	/// Those bound so far, one after the other through all `blocks`.
	all: Vec<u8>,
	blocks: Vec<PushBlock>,
}

impl Push {
	fn set(&mut self, offset: u32, bytes: &[u8]) {
		let offset = offset as usize;
		self.now[offset..offset + bytes.len()].copy_from_slice(bytes);
		self.changed = true;
	}

	/// The group and offset that the next draw has to bind, if they are new.
	fn next(&mut self, device: &WgpuDevice) -> Option<(&wgpu::BindGroup, u32)> {
		if !std::mem::take(&mut self.changed) {
			return None;
		}
		let index = self.all.len() / MAX_PUSH_CONSTANTS;
		if index / PUSHES_PER_BLOCK == self.blocks.len() {
			let inner = device.inner();
			self.blocks.push(inner.push.take(&inner.device));
		}
		self.all.extend_from_slice(&self.now);
		let offset = index % PUSHES_PER_BLOCK * MAX_PUSH_CONSTANTS;
		Some((&self.blocks.last()?.group, offset as u32))
	}
}

#[allow(clippy::large_enum_variant, reason = "a command has only one, which stays in its place")]
enum Pass {
	None,
	Graphics(wgpu::RenderPass<'static>),
	Compute(wgpu::ComputePass<'static>),
}

/// A finished recording.
struct Recorded {
	buffer: wgpu::CommandBuffer,
	push: Vec<u8>,
	blocks: Vec<PushBlock>,
}

pub struct WgpuCommand {
	device: WgpuDevice,
	state: CommandState,
	encoder: Option<wgpu::CommandEncoder>,
	pass: Pass,
	push: Push,
	recorded: Mutex<Option<Recorded>>,
	/// The part of the target that is drawn to, as WebGPU takes no scissor beyond it.
	extent: (u32, u32),
}

impl WgpuCommand {
	pub(crate) fn new(device: &WgpuDevice) -> Self {
		Self {
			device: device.clone(),
			state: CommandState::Initial,
			encoder: None,
			pass: Pass::None,
			push: Push {
				now: [0; MAX_PUSH_CONSTANTS],
				changed: true,
				all: Vec::new(),
				blocks: Vec::new(),
			},
			recorded: Mutex::new(None),
			extent: (0, 0),
		}
	}

	fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
		self.encoder.as_mut().expect("the command is not being recorded")
	}

	fn graphics(&mut self) -> &mut wgpu::RenderPass<'static> {
		match &mut self.pass {
			Pass::Graphics(pass) => pass,
			_ => panic!("no graphics pass is being recorded"),
		}
	}

	/// The pass, with the push constants of the next draw bound.
	fn ready_graphics(&mut self) -> &mut wgpu::RenderPass<'static> {
		let Pass::Graphics(pass) = &mut self.pass else {
			panic!("no graphics pass is being recorded")
		};
		if let Some((group, offset)) = self.push.next(&self.device) {
			pass.set_bind_group(PUSH_GROUP, group, &[offset]);
		}
		pass
	}

	fn compute(&mut self) -> &mut wgpu::ComputePass<'static> {
		match &mut self.pass {
			Pass::Compute(pass) => pass,
			_ => panic!("no compute pass is being recorded"),
		}
	}

	/// Gives what was recorded to the GPU, once.
	pub(crate) fn submit(&self) {
		let inner = self.device.inner();
		let Some(recorded) = self.recorded.lock().unwrap().take() else {
			nimbus_warn!("A command was submitted that has no new recording");
			return;
		};
		// Goes ahead of the commands of the same submit, and after those of earlier ones: the blocks are free at once.
		for (block, data) in recorded
			.blocks
			.iter()
			.zip(recorded.push.chunks(MAX_PUSH_CONSTANTS * PUSHES_PER_BLOCK))
		{
			inner.queue.write_buffer(&block.buffer, 0, data);
		}
		inner.queue.submit([recorded.buffer]);
		inner.push.free.lock().unwrap().extend(recorded.blocks);
	}
}

impl Command for WgpuCommand {
	fn state(&self) -> CommandState {
		self.state
	}

	fn begin(&mut self) {
		let descriptor = wgpu::CommandEncoderDescriptor { label: None };
		self.pass = Pass::None;
		self.encoder = Some(self.device.inner().device.create_command_encoder(&descriptor));
		if let Some(unused) = self.recorded.get_mut().unwrap().take() {
			self.device.inner().push.free.lock().unwrap().extend(unused.blocks);
		}
		self.state = CommandState::Recording;
	}

	fn end(&mut self) {
		self.pass = Pass::None;
		if let Some(encoder) = self.encoder.take() {
			*self.recorded.get_mut().unwrap() = Some(Recorded {
				buffer: encoder.finish(),
				push: std::mem::take(&mut self.push.all),
				blocks: std::mem::take(&mut self.push.blocks),
			});
		}
		self.state = CommandState::Executable;
	}

	fn begin_graphics(&mut self, target: &dyn RenderTarget, clear_color: Option<Vec4<f32>>) -> &mut dyn RecordGraphics {
		let target = target
			.as_any()
			.downcast_ref::<WgpuRenderTarget>()
			.expect("Invalid RenderTarget backend type");
		let color = target.color.as_ref().map(|color| wgpu::RenderPassColorAttachment {
			view: &color.view,
			depth_slice: None,
			resolve_target: color.resolve.as_ref(),
			ops: wgpu::Operations {
				load: clear_color.map_or(wgpu::LoadOp::Load, |c| {
					wgpu::LoadOp::Clear(wgpu::Color {
						r: c.x.into(),
						g: c.y.into(),
						b: c.z.into(),
						a: c.w.into(),
					})
				}),
				store: wgpu::StoreOp::Store,
			},
		});
		let attachments = [color];
		let depth = target.depth.as_ref().map(|view| wgpu::RenderPassDepthStencilAttachment {
			view,
			depth_ops: Some(wgpu::Operations {
				load: if clear_color.is_some() {
					wgpu::LoadOp::Clear(1.0)
				} else {
					wgpu::LoadOp::Load
				},
				store: wgpu::StoreOp::Store,
			}),
			stencil_ops: (target.depth_format == nimbus_rhi::Format::Depth24Stencil8).then_some(wgpu::Operations {
				load: wgpu::LoadOp::Clear(0),
				store: wgpu::StoreOp::Discard,
			}),
		});
		let mut pass = self
			.encoder()
			.begin_render_pass(&wgpu::RenderPassDescriptor {
				color_attachments: if attachments[0].is_some() { &attachments } else { &[] },
				depth_stencil_attachment: depth,
				..Default::default()
			})
			.forget_lifetime();
		pass.set_bind_group(TEXTURE_GROUP, &self.device.inner().textures.none, &[]);
		self.pass = Pass::Graphics(pass);
		self.push.changed = true;
		self.extent = target.extent;
		self.state = CommandState::RecordingGraphics;
		self
	}

	fn end_graphics(&mut self, _target: &dyn RenderTarget) {
		self.pass = Pass::None;
		self.state = CommandState::Recording;
	}

	fn begin_compute(&mut self) -> &mut dyn RecordCompute {
		let mut pass = self.encoder().begin_compute_pass(&Default::default()).forget_lifetime();
		pass.set_bind_group(TEXTURE_GROUP, &self.device.inner().textures.none, &[]);
		self.pass = Pass::Compute(pass);
		self.push.changed = true;
		self.state = CommandState::RecordingCompute;
		self
	}

	fn end_compute(&mut self) {
		self.pass = Pass::None;
		self.state = CommandState::Recording;
	}
}

fn buffer(buffer: &dyn Buffer) -> &wgpu::Buffer {
	let buffer = buffer.as_any().downcast_ref::<WgpuBuffer>().expect("Invalid Buffer backend type");
	buffer.buffer()
}

impl RecordGraphics for WgpuCommand {
	fn set_viewport(&mut self, x: f32, y: f32, width: f32, height: f32, min_depth: f32, max_depth: f32) {
		self.graphics().set_viewport(x, y, width, height, min_depth, max_depth);
	}

	fn set_scissor(&mut self, x: i32, y: i32, width: u32, height: u32) {
		let clamp = |start: i32, size: u32, limit: u32| {
			let end = (i64::from(start) + i64::from(size)).clamp(0, limit.into()) as u32;
			let start = start.max(0).cast_unsigned().min(end);
			(start, end - start)
		};
		let (x, width) = clamp(x, width, self.extent.0);
		let (y, height) = clamp(y, height, self.extent.1);
		self.graphics().set_scissor_rect(x, y, width, height);
	}

	fn bind_pipeline(&mut self, pipeline: &dyn PipelineGraphics) {
		let pipeline = pipeline
			.as_any()
			.downcast_ref::<WgpuPipelineGraphics>()
			.expect("Invalid PipelineGraphics backend type");
		self.graphics().set_pipeline(&pipeline.pipeline);
	}

	fn bind_descriptor_heap(&mut self, _: Option<&dyn Buffer>, _: Option<&dyn Buffer>, _: u64, _: u64) {}

	fn bind_texture(&mut self, id: u32) {
		let group = self.device.inner().textures.get(id);
		let Some(group) = group else {
			nimbus_warn!("There is no texture {id}");
			return;
		};
		self.graphics().set_bind_group(TEXTURE_GROUP, &group, &[]);
	}

	fn push_constant_bytes(&mut self, _stage: ShaderStage, offset: u32, bytes: &[u8]) {
		self.push.set(offset, bytes);
	}

	fn bind_vertex_buffer(&mut self, slot: u32, data: &dyn Buffer, offset: u64) {
		self.graphics().set_vertex_buffer(slot, buffer(data).slice(offset..));
	}

	fn bind_index_buffer(&mut self, data: &dyn Buffer, offset: u64, index_type: IndexType) {
		self
			.graphics()
			.set_index_buffer(buffer(data).slice(offset..), convert::index_format(index_type));
	}

	fn draw(&mut self, vertex_count: u32, instance_count: u32, first_vertex: u32, first_instance: u32) {
		self.ready_graphics().draw(
			first_vertex..first_vertex + vertex_count,
			first_instance..first_instance + instance_count,
		);
	}

	fn draw_indexed(&mut self, index_count: u32, instance_count: u32, first_index: u32, vertex_offset: i32, first_instance: u32) {
		self.ready_graphics().draw_indexed(
			first_index..first_index + index_count,
			vertex_offset,
			first_instance..first_instance + instance_count,
		);
	}
}

impl RecordCompute for WgpuCommand {
	fn bind_pipeline(&mut self, pipeline: &dyn PipelineCompute) {
		let pipeline = pipeline
			.as_any()
			.downcast_ref::<WgpuPipelineCompute>()
			.expect("Invalid PipelineCompute backend type");
		self.compute().set_pipeline(&pipeline.pipeline);
	}

	fn bind_descriptor_heap(&mut self, _: Option<&dyn Buffer>, _: Option<&dyn Buffer>, _: u64, _: u64) {}

	fn push_constant_bytes(&mut self, _stage: ShaderStage, offset: u32, bytes: &[u8]) {
		self.push.set(offset, bytes);
	}

	fn dispatch(&mut self, group_count_x: u32, group_count_y: u32, group_count_z: u32) {
		let Pass::Compute(pass) = &mut self.pass else {
			panic!("no compute pass is being recorded")
		};
		if let Some((group, offset)) = self.push.next(&self.device) {
			pass.set_bind_group(PUSH_GROUP, group, &[offset]);
		}
		pass.dispatch_workgroups(group_count_x, group_count_y, group_count_z);
	}

	/// WebGPU orders the dispatches itself.
	fn barrier(&mut self) {}
}


#[derive(Clone)]
pub struct WgpuCommandManager {
	pub(crate) device: WgpuDevice,
}

pub(crate) fn command(cmd: &dyn Command) -> &WgpuCommand {
	cmd.as_any().downcast_ref::<WgpuCommand>().expect("Invalid Command backend type")
}

impl CommandManager for WgpuCommandManager {
	fn allocate_graphics_command(&self) -> RhiResult<Box<dyn Command>> {
		Ok(Box::new(WgpuCommand::new(&self.device)))
	}

	fn submit(&self, cmd: &dyn Command) {
		command(cmd).submit();
	}

	fn submit_sync(&self, cmd: &dyn Command) {
		command(cmd).submit();
		nimbus_rhi::Device::wait_idle(&self.device);
	}
}
