// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


mod common;

use ash::vk;
use common::Gpu;
use nimbus_math::{Color, Rect, Vec2, Vec4};
use nimbus_render2d::{Canvas2D, CurveShape, DynamicTexture, Font, RectShape, TextShape};
use nimbus_rhi::{
	AllocationCreate, AllocationLocation, Buffer, BufferBuilder, BufferUsage, Command, Format, Image2, Image2Builder, ImageUsage,
	RenderTargetBuilder, View2Builder,
};
use nimbus_rhi_vk::{VkBuffer, VkCommand, VkImage2};


const SIZE: u32 = 256;

struct Pixels(Vec<u8>);

impl Pixels {
	fn at(&self, x: u32, y: u32) -> [u8; 4] {
		let i = ((y * SIZE + x) * 4) as usize;
		self.0[i..i + 4].try_into().unwrap()
	}
}

fn copy_pixels(gpu: &Gpu, cmd: &dyn Command, image: &dyn Image2, buffer: &dyn Buffer) {
	let cmd = cmd.as_any().downcast_ref::<VkCommand>().unwrap().handle();
	let image = image.as_any().downcast_ref::<VkImage2>().unwrap().handle();
	let buffer = buffer.as_any().downcast_ref::<VkBuffer>().unwrap().handle();
	let color = vk::ImageAspectFlags::COLOR;
	let to_src = vk::ImageMemoryBarrier::default()
		.src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
		.dst_access_mask(vk::AccessFlags::TRANSFER_READ)
		.old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
		.new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
		.image(image)
		.subresource_range(vk::ImageSubresourceRange::default().aspect_mask(color).level_count(1).layer_count(1));
	let region = vk::BufferImageCopy::default()
		.image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(color).layer_count(1))
		.image_extent(vk::Extent3D { width: SIZE, height: SIZE, depth: 1 });
	unsafe {
		let device = gpu.device.device();
		device.cmd_pipeline_barrier(
			cmd,
			vk::PipelineStageFlags::ALL_COMMANDS,
			vk::PipelineStageFlags::TRANSFER,
			vk::DependencyFlags::empty(),
			&[],
			&[],
			&[to_src],
		);
		device.cmd_copy_image_to_buffer(cmd, image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, buffer, &[region]);
	}
}

/// Draws on black and gives the pixels back.
fn draw(gpu: &Gpu, scene: impl Fn(&mut Canvas2D)) -> Pixels {
	draw_frames(gpu, &[&scene])
}

/// Draws each scene in a frame of its own, all with one canvas, and gives back the pixels of the last.
fn draw_frames(gpu: &Gpu, scenes: &[&dyn Fn(&mut Canvas2D)]) -> Pixels {
	let allocator = gpu.allocator.as_ref();
	let format = Format::V4Norm8U;
	let pipelines = gpu.device.create_pipeline_manager();
	let commands = gpu.device.create_command_manager().unwrap();
	let mut canvas = Canvas2D::new(&gpu.device, allocator, &pipelines, format);

	let image = Image2Builder::new(SIZE, SIZE, format)
		.usage(ImageUsage::ColorAttachment | ImageUsage::Sampled | ImageUsage::TransferSrc)
		.build(allocator);
	let view = View2Builder::new(image.as_ref(), format).build(allocator);
	let target = RenderTargetBuilder::new(SIZE, SIZE)
		.color(image.as_ref(), view.as_ref(), format)
		.build(&gpu.device);
	let mut buffer = BufferBuilder::new((SIZE * SIZE * 4) as u64)
		.usage(BufferUsage::TransferDst)
		.create(AllocationCreate::Mapped | AllocationCreate::HostRandomAccess)
		.location(AllocationLocation::PreferHost)
		.build(allocator);

	use nimbus_rhi::CommandManager;
	let mut cmd = commands.allocate_graphics_command().unwrap();
	for (i, scene) in scenes.iter().enumerate() {
		canvas.clear_batches();
		scene(&mut canvas);
		cmd.record(|c| {
			c.record_graphics(target.as_ref(), Some(Vec4::new(0.0, 0.0, 0.0, 1.0)), |r| {
				canvas.render(r, SIZE, SIZE, allocator, gpu.uploader.as_ref());
			});
			if i + 1 == scenes.len() {
				copy_pixels(gpu, c, image.as_ref(), buffer.as_ref());
			}
		});
		commands.submit_sync(cmd.as_ref());
	}
	Pixels(buffer.mapped().unwrap().to_vec())
}

fn one_color(gpu: &Gpu, rgba: [u8; 4]) -> DynamicTexture {
	let mut texture = DynamicTexture::new_nearest(&gpu.device, gpu.allocator.as_ref(), gpu.uploader.as_ref(), 1, 1).unwrap();
	assert!(texture.set_rgba_bytes(&rgba));
	texture.update_gpu(gpu.uploader.as_ref()).unwrap();
	texture
}


const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];

#[test]
fn every_shape_lands_where_it_was_asked_for() {
	let Some(gpu) = Gpu::open() else { return };
	let pixels = draw(&gpu, |canvas| {
		canvas.draw(RectShape::new(Rect::new(10.0, 10.0, 40.0, 40.0), Color::new(1.0, 0.0, 0.0, 1.0)));
		canvas.draw(
			RectShape::new(Rect::new(60.0, 10.0, 40.0, 40.0), Color::new(0.0, 1.0, 0.0, 1.0))
				.radius(20.0)
				.border(Color::new(0.0, 0.0, 1.0, 1.0), 6.0),
		);
		canvas.draw(CurveShape::line(
			Vec2::new(10.0, 80.0),
			Vec2::new(100.0, 80.0),
			8.0,
			Color::new(1.0, 1.0, 1.0, 1.0),
		));
		canvas.draw(TextShape::new(
			"\u{2588}\u{2588}",
			Font::of(None, 40.0),
			40.0,
			Vec2::new(10.0, 100.0),
			Color::new(0.0, 0.0, 1.0, 1.0),
		));
	});

	assert_eq!(pixels.at(30, 30), RED);
	assert_eq!(pixels.at(55, 30), BLACK);
	assert_eq!(pixels.at(80, 30), GREEN);
	assert_eq!(pixels.at(63, 30), BLUE);
	assert_eq!(pixels.at(61, 11), BLACK);
	assert_eq!(pixels.at(50, 80), WHITE);
	assert_eq!(pixels.at(50, 90), BLACK);
	assert_eq!(pixels.at(25, 125), BLUE);
}

#[test]
fn every_rect_gets_its_own_texture() {
	let Some(gpu) = Gpu::open() else { return };
	let textures = [RED, GREEN, BLUE].map(|rgba| one_color(&gpu, rgba));
	let white = Color::new(1.0, 1.0, 1.0, 1.0);
	let pixels = draw(&gpu, |canvas| {
		for i in 0..16 {
			let rect = RectShape::new(Rect::new(i as f32 * 16.0, 0.0, 16.0, 16.0), white);
			// Every fourth has none.
			canvas.draw(match textures.get(i % 4) {
				Some(texture) => rect.texture(texture.texture_id()),
				None => rect,
			});
		}
	});

	for i in 0..16 {
		assert_eq!(pixels.at(i * 16 + 8, 8), [RED, GREEN, BLUE, WHITE][i as usize % 4], "rect {i}");
	}
}

#[test]
fn glyphs_of_earlier_frames_stay_and_a_full_atlas_starts_over() {
	let Some(gpu) = Gpu::open() else { return };
	let write = |canvas: &mut Canvas2D, text: &str, size: f32, y: f32| {
		canvas.draw(TextShape::new(text, Font::of(None, size), size, Vec2::new(4.0, y), Color::new(1.0, 1.0, 1.0, 1.0)));
	};
	let both = |canvas: &mut Canvas2D| {
		write(canvas, "old", 40.0, 0.0);
		write(canvas, "NEW", 40.0, 60.0);
	};
	let expected = draw_frames(&gpu, &[&both]);
	let old = |canvas: &mut Canvas2D| write(canvas, "old", 40.0, 0.0);
	assert!(draw_frames(&gpu, &[&old, &both]).0 == expected.0);

	let fill = |canvas: &mut Canvas2D| {
		for size in 150..330 {
			write(canvas, "M", size as f32, 0.0);
		}
		assert!(canvas.wants_frame());
	};
	let last = |canvas: &mut Canvas2D| {
		both(canvas);
		assert!(!canvas.wants_frame());
	};
	assert!(draw_frames(&gpu, &[&old, &fill, &last]).0 == expected.0);
}
