// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Draws with `wgpu` outside of a browser, where the pixels can be read back.

use nimbus_math::{Color, Rect, Vec2, Vec4};
use nimbus_render2d::{Canvas2D, CurveShape, DynamicTexture, Font, RectShape, TextShape, TriangleShape};
use nimbus_rhi::{BufferBuilder, BufferUsage, CommandManager, Device, Format, Image2Builder, ImageUsage, RenderTargetBuilder, View2Builder};
use nimbus_rhi_wgpu::{WgpuDevice, WgpuImage2};


const SIZE: u32 = 256;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// None where there is no GPU that wgpu knows.
fn open() -> Option<WgpuDevice> {
	match pollster::block_on(WgpuDevice::new()) {
		Ok(device) => Some(device),
		Err(e) => {
			assert!(std::env::var_os("NIMBUS_TEST_NEEDS_GPU").is_none(), "no GPU: {e}");
			eprintln!("skipped: {e}");
			None
		}
	}
}

fn color([r, g, b, a]: [u8; 4]) -> Color<f32> {
	let [r, g, b, a] = [r, g, b, a].map(|v| f32::from(v) / 255.0);
	Color::new(r, g, b, a)
}

fn texture(device: &WgpuDevice, width: u32, height: u32, pixels: &[[u8; 4]]) -> DynamicTexture {
	let (allocator, uploader) = (device.create_allocator(), device.create_uploader());
	let mut texture = DynamicTexture::new_nearest(device, &allocator, &uploader, width, height).unwrap();
	assert!(texture.set_rgba_bytes(pixels.as_flattened()));
	texture.update_gpu(&uploader).unwrap();
	texture
}

struct Pixels(Vec<u8>);

impl Pixels {
	fn at(&self, x: u32, y: u32) -> [u8; 4] {
		let i = ((y * SIZE + x) * 4) as usize;
		self.0[i..i + 4].try_into().unwrap()
	}
}

/// Draws each scene in a frame of its own on black, all with one canvas, and gives back the pixels of the last.
fn draw(device: &WgpuDevice, scenes: &[&dyn Fn(&mut Canvas2D)]) -> Pixels {
	let (allocator, uploader) = (device.create_allocator(), device.create_uploader());
	let format = Format::V4Norm8U;
	let mut canvas = Canvas2D::new(device, &allocator, &device.create_pipeline_manager(), format);

	let image = Image2Builder::new(SIZE, SIZE, format)
		.usage(ImageUsage::ColorAttachment | ImageUsage::Sampled | ImageUsage::TransferSrc)
		.build(&allocator);
	let view = View2Builder::new(image.as_ref(), format).build(&allocator);
	let target = RenderTargetBuilder::new(SIZE, SIZE)
		.color(image.as_ref(), view.as_ref(), format)
		.build(device);
	let commands = device.create_command_manager();
	let mut cmd = commands.allocate_graphics_command().unwrap();
	for scene in scenes {
		canvas.clear_batches();
		scene(&mut canvas);
		cmd.record(|c| {
			c.record_graphics(target.as_ref(), Some(Vec4::new(0.0, 0.0, 0.0, 1.0)), |r| {
				canvas.render(r, SIZE, SIZE, &allocator, &uploader);
			});
		});
		commands.submit_sync(cmd.as_ref());
	}
	read(device, image.as_any().downcast_ref::<WgpuImage2>().unwrap().texture())
}

fn read(device: &WgpuDevice, texture: &wgpu::Texture) -> Pixels {
	let buffer = device.device().create_buffer(&wgpu::BufferDescriptor {
		label: None,
		size: u64::from(SIZE * SIZE * 4),
		usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
		mapped_at_creation: false,
	});
	let mut encoder = device.device().create_command_encoder(&Default::default());
	encoder.copy_texture_to_buffer(
		texture.as_image_copy(),
		wgpu::TexelCopyBufferInfo {
			buffer: &buffer,
			layout: wgpu::TexelCopyBufferLayout {
				offset: 0,
				bytes_per_row: Some(SIZE * 4),
				rows_per_image: None,
			},
		},
		texture.size(),
	);
	device.queue().submit([encoder.finish()]);
	buffer.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
	device.wait_idle();
	Pixels(buffer.slice(..).get_mapped_range().unwrap().to_vec())
}


#[test]
fn every_shape_lands_where_it_was_asked_for() {
	let Some(device) = open() else { return };
	let pixels = draw(
		&device,
		&[&|canvas| {
			canvas.draw(RectShape::new(Rect::new(10.0, 10.0, 40.0, 40.0), color(RED)));
			canvas.draw(
				RectShape::new(Rect::new(60.0, 10.0, 40.0, 40.0), color(GREEN))
					.radius(20.0)
					.border(color(BLUE), 6.0),
			);
			canvas.draw(CurveShape::line(Vec2::new(10.0, 80.0), Vec2::new(100.0, 80.0), 8.0, color(WHITE)));
			canvas.draw(TextShape::new(
				"\u{2588}\u{2588}",
				Font::of(None, 40.0),
				40.0,
				Vec2::new(10.0, 100.0),
				color(BLUE),
			));
			canvas.draw(TriangleShape::new(
				Vec2::new(150.0, 10.0),
				Vec2::new(200.0, 60.0),
				Vec2::new(150.0, 60.0),
				color(GREEN),
			));
			canvas.push_round_clip(Rect::new(10.0, 180.0, 60.0, 60.0), [30.0, 0.0, 0.0, 0.0]);
			canvas.draw(RectShape::new(Rect::new(0.0, 170.0, 100.0, 60.0), color(RED)));
			canvas.pop_round_clip();
		}],
	);
	assert_eq!(pixels.at(30, 30), RED);
	assert_eq!(pixels.at(55, 30), BLACK);
	assert_eq!(pixels.at(80, 30), GREEN);
	assert_eq!(pixels.at(63, 30), BLUE);
	assert_eq!(pixels.at(61, 11), BLACK);
	assert_eq!(pixels.at(50, 80), WHITE);
	assert_eq!(pixels.at(50, 90), BLACK);
	assert_eq!(pixels.at(25, 125), BLUE);
	assert_eq!(pixels.at(155, 50), GREEN);
	assert_eq!(pixels.at(190, 20), BLACK);
	assert_eq!(pixels.at(12, 182), BLACK);
	assert_eq!(pixels.at(68, 182), RED);
	assert_eq!(pixels.at(40, 235), BLACK);
}

#[test]
fn every_rect_gets_its_own_texture() {
	let Some(device) = open() else { return };
	let textures: Vec<_> = [[RED, GREEN, BLUE, WHITE], [GREEN; 4], [BLUE; 4]]
		.iter()
		.map(|pixels| texture(&device, 2, 2, pixels))
		.collect();
	let rects = |canvas: &mut Canvas2D| {
		for (i, texture) in textures.iter().enumerate() {
			let rect = Rect::new(i as f32 * 50.0, 0.0, 40.0, 40.0);
			canvas.draw(RectShape::new(rect, color(WHITE)).texture(texture.texture_id()));
		}
		canvas.draw(RectShape::new(Rect::new(150.0, 0.0, 40.0, 40.0), color(RED)));
	};
	let pixels = draw(&device, &[&rects]);
	assert_eq!([pixels.at(5, 5), pixels.at(35, 5)], [RED, GREEN]);
	assert_eq!([pixels.at(5, 35), pixels.at(35, 35)], [BLUE, WHITE]);
	assert_eq!([pixels.at(70, 20), pixels.at(120, 20), pixels.at(170, 20)], [GREEN, BLUE, RED]);
}

#[test]
fn a_later_frame_does_not_see_the_data_of_an_earlier_one() {
	let Some(device) = open() else { return };
	// Each clip takes push constants of its own, more than fit into one block.
	let clips = |shift: u32, of: [u8; 4]| {
		move |canvas: &mut Canvas2D| {
			for i in 0..400 {
				let (x, y) = ((i % 20 * 12 + shift) as f32, (i / 20 * 12) as f32);
				canvas.push_round_clip(Rect::new(x, y, 5.0, 5.0), [0.5; 4]);
				canvas.draw(RectShape::new(Rect::new(0.0, 0.0, 256.0, 256.0), color(of)));
				canvas.pop_round_clip();
			}
		}
	};
	let (first, second) = (clips(0, RED), clips(6, GREEN));
	let pixels = draw(&device, &[&first, &second, &first, &second]);
	for i in 0..400 {
		let (x, y) = (i % 20 * 12, i / 20 * 12 + 2);
		assert_eq!(pixels.at(x + 2, y), BLACK, "clip {i}");
		assert_eq!(pixels.at(x + 8, y), GREEN, "clip {i}");
	}
}

#[test]
fn a_buffer_takes_data_at_any_offset() {
	let Some(device) = open() else { return };
	let mut buffer = BufferBuilder::new(10)
		.usage(BufferUsage::VertexBuffer)
		.build(&device.create_allocator());
	assert_eq!(buffer.size(), 10);
	buffer.write_bytes(0, &[1; 8]).unwrap();
	buffer.write_bytes(3, &[2; 7]).unwrap();
	assert!(buffer.write_bytes(4, &[3; 7]).is_err());
	buffer.mapped().unwrap()[9] = 4;
}

#[test]
fn glyphs_of_earlier_frames_stay_and_a_full_atlas_starts_over() {
	let Some(device) = open() else { return };
	let write = |canvas: &mut Canvas2D, text: &str, size: f32, y: f32| {
		canvas.draw(TextShape::new(text, Font::of(None, size), size, Vec2::new(4.0, y), color(WHITE)));
	};
	let both = |canvas: &mut Canvas2D| {
		write(canvas, "old", 40.0, 0.0);
		write(canvas, "NEW", 40.0, 60.0);
	};
	let expected = draw(&device, &[&both]);
	let old = |canvas: &mut Canvas2D| write(canvas, "old", 40.0, 0.0);
	assert!(draw(&device, &[&old, &both]).0 == expected.0);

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
	assert!(draw(&device, &[&old, &fill, &last]).0 == expected.0);
}
