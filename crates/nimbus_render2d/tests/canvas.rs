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
fn an_arc_covers_only_its_part_of_the_circle() {
	use std::f32::consts::{FRAC_PI_2, PI, TAU};
	let Some(gpu) = Gpu::open() else { return };
	let half = Color::new(1.0, 1.0, 1.0, 0.5);
	let arc = |x: f32, y: f32, start: f32, sweep: f32| CurveShape::arc(Vec2::new(x, y), 40.0, start, sweep, 10.0, half);
	let pixels = draw(&gpu, |canvas| {
		// From the top to the right, and the same the other way round.
		canvas.draw(arc(60.0, 60.0, -FRAC_PI_2, FRAC_PI_2));
		canvas.draw(arc(180.0, 60.0, 0.0, -FRAC_PI_2));
		// All but the quarter at the top left, and a ring that was asked for twice as much as there is.
		canvas.draw(arc(60.0, 180.0, -FRAC_PI_2, PI * 1.5));
		canvas.draw(arc(180.0, 180.0, 1.0, TAU * 2.0));
	});
	let lit = |x: u32, y: u32| {
		let [r, g, b, _] = pixels.at(x, y);
		assert!(r == g && g == b);
		assert!(r == 0 || (126..=129).contains(&r), "no part is drawn twice: {r} at {x} {y}");
		r > 0
	};
	// Top right, bottom right, bottom left, top left: 28 is 40 times the sine of 45 degrees.
	let quarters = |x: u32, y: u32| [lit(x + 28, y - 28), lit(x + 28, y + 28), lit(x - 28, y + 28), lit(x - 28, y - 28)];
	assert_eq!(quarters(60, 60), [true, false, false, false]);
	assert_eq!(quarters(180, 60), [true, false, false, false]);
	assert_eq!(quarters(60, 180), [true, true, true, false]);
	assert_eq!(quarters(180, 180), [true; 4]);
	// Nothing in the middle, and round caps go on for half the thickness.
	assert!(!lit(60, 60) && !lit(180, 180));
	assert!(lit(57, 20) && !lit(53, 20) && lit(100, 63) && !lit(100, 67));
}

#[test]
fn nothing_is_kept_for_a_target_that_is_gone() {
	let Some(gpu) = Gpu::open() else { return };
	// The driver may give the next target the handles of this one.
	draw(&gpu, |canvas| canvas.draw(RectShape::new(Rect::new(0.0, 0.0, 9.0, 9.0), Color::WHITE)));
	assert_eq!(gpu.device.compat().render_pass_cache.framebuffer_count(), 0);
}

#[test]
fn a_gradient_goes_evenly_from_one_color_to_the_other() {
	use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
	let Some(gpu) = Gpu::open() else { return };
	let (red, blue) = (Color::new(1.0, 0.0, 0.0, 1.0), Color::new(0.0, 0.0, 1.0, 1.0));
	let square = |x: f32, y: f32| RectShape::new(Rect::new(x, y, 100.0, 100.0), red);
	let pixels = draw(&gpu, |canvas| {
		canvas.draw(square(0.0, 0.0).gradient(blue, 0.0));
		// What lies around it does not shift the colors.
		canvas.draw(square(110.0, 10.0).gradient(blue, FRAC_PI_2).shadow(Color::new(0.0, 0.0, 0.0, 1.0), Vec2::new(0.0, 9.0), 12.0));
		canvas.draw(square(0.0, 130.0).gradient(blue, PI + FRAC_PI_4));
		canvas.draw(square(120.0, 140.0).gradient(Color::new(1.0, 0.0, 0.0, 0.0), 0.0));
	});
	let is_near = |x: u32, y: u32, red: i32, blue: i32| {
		let [r, _, b, _] = pixels.at(x, y).map(i32::from);
		assert!((r - red).abs() <= 3 && (b - blue).abs() <= 3, "{x} {y}: {r} {b}");
	};
	for (part, red) in [(0, 254), (25, 190), (50, 126), (99, 1)] {
		is_near(part, 50, red, 255 - red);
		is_near(160, 10 + part, red, 255 - red);
		is_near(120 + part, 190, red, 0);
	}
	// Beside the corners, whose own pixels are soft.
	is_near(98, 228, 251, 4);
	is_near(1, 131, 4, 251);
	is_near(98, 131, 127, 127);
}

#[test]
fn a_faint_gradient_has_no_bands() {
	let Some(gpu) = Gpu::open() else { return };
	let gray = |light: f32| Color::new(light, light, light, 1.0);
	let pixels = draw(&gpu, |canvas| {
		canvas.draw(RectShape::new(Rect::new(0.0, 0.0, 256.0, 256.0), gray(0.10)).gradient(gray(0.11), std::f32::consts::FRAC_PI_2));
	});
	// Between two steps some pixels of a row have one and some the other, more and more of them.
	let row = |y: u32| (0..SIZE).map(|x| f32::from(pixels.at(x, y)[0])).sum::<f32>() / SIZE as f32;
	let light: Vec<f32> = (0..8).map(|i| (0..16).map(|y| row(i * 32 + y)).sum::<f32>() / 16.0).collect();
	assert!(light.windows(2).all(|two| two[1] - two[0] > 0.15 && two[1] - two[0] < 0.5), "{light:?}");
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
