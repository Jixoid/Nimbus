// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_rhi::{Command, Format, RenderTarget, RenderTargetBuilder, RhiError, RhiResult, Surface, Swapchain, View2};

use crate::{WgpuDevice, WgpuView2, command, convert};


pub(crate) struct ColorTarget {
	pub view: wgpu::TextureView,
	/// Gets the picture of a `view` with several samples.
	pub resolve: Option<wgpu::TextureView>,
}

pub struct WgpuRenderTarget {
	pub(crate) color: Option<ColorTarget>,
	pub(crate) depth: Option<wgpu::TextureView>,
	pub(crate) extent: (u32, u32),
	pub(crate) color_format: Format,
	pub(crate) depth_format: Format,
}

impl WgpuRenderTarget {
	pub(crate) fn from_builder(desc: &RenderTargetBuilder<'_>) -> Self {
		let view = |view: Option<&dyn View2>| {
			let view = view?.as_any().downcast_ref::<WgpuView2>().expect("Invalid View2 backend type");
			Some(view.view().clone())
		};
		let (color, samples) = (view(desc.color_view), view(desc.msaa_color_view));
		Self {
			color: match samples {
				Some(samples) => Some(ColorTarget {
					view: samples,
					resolve: color,
				}),
				None => color.map(|view| ColorTarget { view, resolve: None }),
			},
			// WebGPU cannot resolve depth.
			depth: view(desc.msaa_depth_view.or(desc.depth_view)),
			extent: (desc.width, desc.height),
			color_format: desc.color_format.unwrap_or(Format::Undefined),
			depth_format: desc.depth_format.unwrap_or(Format::Undefined),
		}
	}
}

impl RenderTarget for WgpuRenderTarget {
	fn color_format(&self) -> Format {
		self.color_format
	}

	fn depth_format(&self) -> Format {
		self.depth_format
	}
}


pub struct WgpuSurface {
	pub(crate) surface: std::sync::Arc<wgpu::Surface<'static>>,
}

impl Surface for WgpuSurface {
	fn handle(&self) -> u64 {
		0
	}
}


pub struct WgpuSwapchain {
	device: WgpuDevice,
	surface: std::sync::Arc<wgpu::Surface<'static>>,
	config: wgpu::SurfaceConfiguration,
	color_format: Format,
	vsync: bool,
	/// The image of this frame.
	current: Option<(wgpu::SurfaceTexture, WgpuRenderTarget)>,
}

impl WgpuSwapchain {
	pub(crate) fn new(device: &WgpuDevice, surface: &WgpuSurface, width: u32, height: u32, vsync: bool) -> RhiResult<Self> {
		let caps = surface.surface.get_capabilities(&device.inner().adapter);
		let (format, color_format) = caps
			.formats
			.iter()
			.filter(|format| format.remove_srgb_suffix() == **format)
			.find_map(|&format| Some((format, convert::from_texture_format(format)?)))
			.ok_or_else(|| RhiError::SurfaceCreation("the surface has no format that Nimbus draws to".into()))?;
		let config = wgpu::SurfaceConfiguration {
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
			format,
			color_space: Default::default(),
			width: 0,
			height: 0,
			present_mode: if vsync {
				wgpu::PresentMode::AutoVsync
			} else {
				wgpu::PresentMode::AutoNoVsync
			},
			desired_maximum_frame_latency: 2,
			alpha_mode: wgpu::CompositeAlphaMode::Auto,
			view_formats: Vec::new(),
		};
		let mut swapchain = Self {
			device: device.clone(),
			surface: surface.surface.clone(),
			config,
			color_format,
			vsync,
			current: None,
		};
		swapchain.try_resize(width, height)?;
		Ok(swapchain)
	}
}

impl Swapchain for WgpuSwapchain {
	fn try_resize(&mut self, width: u32, height: u32) -> RhiResult<()> {
		let device = &self.device.inner().device;
		let limit = device.limits().max_texture_dimension_2d;
		self.current = None;
		(self.config.width, self.config.height) = (width.clamp(1, limit), height.clamp(1, limit));
		self.surface.configure(device, &self.config);
		Ok(())
	}

	fn try_acquire_next_image(&mut self) -> RhiResult<u32> {
		self.current = None;
		let image = match self.surface.get_current_texture() {
			wgpu::CurrentSurfaceTexture::Success(image) | wgpu::CurrentSurfaceTexture::Suboptimal(image) => image,
			wgpu::CurrentSurfaceTexture::Outdated => return Err(RhiError::SwapchainOutOfDate),
			wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Err(RhiError::Timeout),
			wgpu::CurrentSurfaceTexture::Lost => return Err(RhiError::SwapchainLost),
			wgpu::CurrentSurfaceTexture::Validation => return Err(RhiError::BackendError("the surface is not valid".into())),
		};
		let view = image.texture.create_view(&Default::default());
		let target = WgpuRenderTarget {
			color: Some(ColorTarget { view, resolve: None }),
			depth: None,
			extent: self.extent(),
			color_format: self.color_format,
			depth_format: Format::Undefined,
		};
		self.current = Some((image, target));
		Ok(0)
	}

	fn extent(&self) -> (u32, u32) {
		(self.config.width, self.config.height)
	}

	fn try_present(&mut self, cmd: &dyn Command, _image_index: u32) -> RhiResult<()> {
		command::command(cmd).submit();
		let (image, _) = self.current.take().ok_or(RhiError::SwapchainOutOfDate)?;
		self.device.inner().queue.present(image);
		Ok(())
	}

	fn image_count(&self) -> u32 {
		1
	}

	fn render_target(&self, _index: u32) -> Option<&dyn RenderTarget> {
		self.current.as_ref().map(|(_, target)| target as &dyn RenderTarget)
	}

	fn vsync(&self) -> bool {
		self.vsync
	}

	fn color_format(&self) -> Format {
		self.color_format
	}
}
