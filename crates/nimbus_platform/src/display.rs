// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::Arc;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowAttributes};

use nimbus_except::*;
use nimbus_rhi::{Command, Device, Format, RenderTarget, RhiError, RhiResult, Surface, Swapchain};


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum WindowStyle {
	#[default]
	Native,
	Frameless,
}

#[derive(Clone, Debug)]
pub struct WindowIcon {
	pub rgba: Vec<u8>,
	pub width: u32,
	pub height: u32,
}

impl WindowIcon {
	pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, String> {
		let expected = (width as usize)
			.checked_mul(height as usize)
			.and_then(|n| n.checked_mul(4))
			.ok_or_else(|| "WindowIcon dimensions overflow".to_string())?;
		if width == 0 || height == 0 || rgba.len() != expected {
			return Err(format!(
				"WindowIcon invalid buffer: got {} bytes for {}x{}",
				rgba.len(),
				width,
				height
			));
		}
		Ok(Self { rgba, width, height })
	}

	pub(crate) fn to_winit(&self) -> Result<winit::window::Icon, String> {
		winit::window::Icon::from_rgba(self.rgba.clone(), self.width, self.height)
			.map_err(|e| format!("Failed to create winit window icon: {e}"))
	}
}

#[derive(Clone, Debug)]
pub struct DisplayOptions<'a> {
	pub title: &'a str,
	pub width: u32,
	pub height: u32,
	pub vsync: bool,
	pub style: WindowStyle,
	pub resizable: bool,
	pub maximized: bool,
	/// Whether the window is shown at once.
	pub visible: bool,
	pub icon: Option<&'a WindowIcon>,
	pub app_id: Option<&'a str>,
}

/// The swapchain goes first: it uses the surface.
struct Output {
	swapchain: Box<dyn Swapchain>,
	surface: Box<dyn Surface>,
}

impl Output {
	fn new(device: &dyn Device, window: &Window, width: u32, height: u32, vsync: bool) -> Result<Self, String> {
		let win_handle = window.window_handle().map_err(|e| format!("Failed to get window handle: {e}"))?;
		let disp_handle = window.display_handle().map_err(|e| format!("Failed to get display handle: {e}"))?;

		let surface = device
			.create_surface(win_handle, disp_handle)
			.map_err(|e| format!("Failed to create surface: {e}"))?;
		// A FIFO swapchain on Wayland can block for a second while the window is resized or hidden.
		// There the frames wait for the compositor in `try_present` instead.
		let fifo = vsync && !matches!(win_handle.as_raw(), RawWindowHandle::Wayland(_));
		let swapchain = device
			.create_swapchain(surface.as_ref(), width, height, fifo)
			.map_err(|e| format!("Failed to create swapchain: {e}"))?;
		Ok(Self { swapchain, surface })
	}
}

pub struct Display {
	/// None after the surface was lost and could not be made again.
	output: Option<Output>,
	color_format: Format,
	vsync: bool,
	window: Arc<Window>,
	width: u32,
	height: u32,
	scale_factor: f64,
}

#[cfg(target_arch = "wasm32")]
impl Drop for Display {
	fn drop(&mut self) {
		use winit::platform::web::WindowExtWebSys;
		if let Some(canvas) = self.window.canvas() {
			canvas.remove();
		}
	}
}

impl Display {
	pub fn new(event_loop: &ActiveEventLoop, device: &dyn Device, title: &str, width: u32, height: u32, vsync: bool) -> Result<Self, String> {
		Self::new_with_options(
			event_loop,
			device,
			DisplayOptions {
				title,
				width,
				height,
				vsync,
				style: WindowStyle::Native,
				resizable: true,
				maximized: false,
				visible: true,
				icon: None,
				app_id: None,
			},
		)
	}

	pub fn new_with_options(event_loop: &ActiveEventLoop, device: &dyn Device, options: DisplayOptions<'_>) -> Result<Self, String> {
		let mut attributes = WindowAttributes::default()
			.with_title(options.title)
			.with_resizable(options.resizable)
			.with_maximized(options.maximized)
			.with_visible(options.visible)
			.with_transparent(cfg!(target_os = "linux"));

		#[cfg(not(target_arch = "wasm32"))]
		let sized_by_page = false;
		#[cfg(target_arch = "wasm32")]
		let sized_by_page = {
			use winit::platform::web::WindowAttributesExtWebSys;
			let (canvas, sized_by_page) = crate::web::new_canvas()?;
			attributes = attributes.with_canvas(Some(canvas));
			sized_by_page
		};
		if !sized_by_page {
			attributes = attributes.with_inner_size(LogicalSize::new(options.width, options.height));
		}

		if let Some(icon) = options.icon {
			match icon.to_winit() {
				Ok(winit_icon) => attributes = attributes.with_window_icon(Some(winit_icon)),
				Err(e) => nimbus_log!("WindowIcon ignored: {e}"),
			}
		}

		#[cfg(target_os = "linux")]
		if let Some(app_id) = options.app_id {
			use winit::platform::wayland::WindowAttributesExtWayland;
			use winit::platform::x11::WindowAttributesExtX11;
			attributes = WindowAttributesExtWayland::with_name(attributes, app_id, "");
			attributes = WindowAttributesExtX11::with_name(attributes, app_id, app_id);
		}

		if options.style == WindowStyle::Frameless {
			#[cfg(target_os = "macos")]
			{
				use winit::platform::macos::WindowAttributesExtMacOS;
				attributes = attributes
					.with_titlebar_transparent(true)
					.with_fullsize_content_view(true)
					.with_title_hidden(true);
			}
			#[cfg(target_os = "windows")]
			{
				use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
				attributes = attributes
					.with_decorations(false)
					.with_undecorated_shadow(true)
					.with_corner_preference(CornerPreference::Round);
			}
			#[cfg(not(any(target_os = "macos", target_os = "windows")))]
			{
				attributes = attributes.with_decorations(false);
			}
		}

		let window = Arc::new(
			event_loop
				.create_window(attributes)
				.map_err(|e| format!("Failed to create window: {e}"))?,
		);

		let scale_factor = window.scale_factor();
		let physical_size = window.inner_size();
		let phys_width = physical_size.width.max(1);
		let phys_height = physical_size.height.max(1);

		let output = Output::new(device, &window, phys_width, phys_height, options.vsync)?;
		let swapchain = &output.swapchain;
		let (actual_width, actual_height) = swapchain.extent();

		nimbus_log!(
			"Platform window created: \"{}\" (logical: {}x{}, physical: {}x{}, scale: {:.2}, style: {:?}) with swapchain ({} images)",
			options.title,
			options.width,
			options.height,
			actual_width,
			actual_height,
			scale_factor,
			options.style,
			swapchain.image_count()
		);

		Ok(Self {
			color_format: swapchain.color_format(),
			vsync: options.vsync,
			output: Some(output),
			window,
			width: actual_width,
			height: actual_height,
			scale_factor,
		})
	}

	/// Also call this when a frame could not be shown: a lost surface is made again here. The GPU must not be using the window.
	pub fn resize(&mut self, device: &dyn Device, width: u32, height: u32) -> Result<(), String> {
		if width == 0 || height == 0 {
			return Ok(());
		}

		if let Some(output) = &mut self.output
			&& let Err(e) = output.swapchain.try_resize(width, height)
		{
			nimbus_log!("Making the surface of the window again: {e}");
			self.output = None;
		}
		if self.output.is_none() {
			let output = Output::new(device, &self.window, width, height, self.vsync)?;
			if output.swapchain.color_format() != self.color_format {
				return Err("the new surface has another color format".into());
			}
			self.output = Some(output);
		}
		if let Some(output) = &self.output {
			(self.width, self.height) = output.swapchain.extent();
		}
		Ok(())
	}

	/// Gives back what the window holds of a lost device, until [`restore`](Self::restore).
	pub fn release(&mut self) {
		self.output = None;
	}

	/// Draws with another device. The color format may be another one, too.
	pub fn restore(&mut self, device: &dyn Device) -> Result<(), String> {
		let size = self.window.inner_size();
		let output = Output::new(device, &self.window, size.width.max(1), size.height.max(1), self.vsync)?;
		self.color_format = output.swapchain.color_format();
		(self.width, self.height) = output.swapchain.extent();
		self.output = Some(output);
		Ok(())
	}

	pub fn update_scale_factor(&mut self, scale_factor: f64) {
		self.scale_factor = scale_factor;
	}

	pub fn try_acquire_next_image(&mut self) -> RhiResult<u32> {
		match &mut self.output {
			Some(output) => output.swapchain.try_acquire_next_image(),
			None => Err(RhiError::SwapchainLost),
		}
	}

	pub fn try_present(&mut self, cmd: &dyn Command, image_index: u32) -> RhiResult<()> {
		match &mut self.output {
			Some(output) => {
				if self.vsync {
					self.window.pre_present_notify();
				}
				output.swapchain.try_present(cmd, image_index)
			}
			None => Err(RhiError::SwapchainLost),
		}
	}

	pub fn render_target(&self, index: u32) -> Option<&dyn RenderTarget> {
		self.output.as_ref()?.swapchain.render_target(index)
	}

	pub fn set_cursor_icon(&self, icon: CursorIcon) {
		self.window.set_cursor(icon);
	}

	pub fn set_title(&self, title: &str) {
		self.window.set_title(title);
	}

	pub fn set_content_protected(&self, protected: bool) {
		// winit does nothing on Android.
		#[cfg(target_os = "android")]
		crate::dialog::android::set_secure(protected);
		#[cfg(not(target_os = "android"))]
		self.window.set_content_protected(protected);
	}

	pub fn set_window_icon(&self, icon: Option<&WindowIcon>) {
		let winit_icon = icon.and_then(|i| i.to_winit().ok());
		self.window.set_window_icon(winit_icon);
	}

	pub fn drag_window(&self) {
		let _ = self.window.drag_window();
	}

	pub fn drag_resize_window(&self, direction: ResizeDirection) {
		let _ = self.window.drag_resize_window(direction);
	}

	pub fn set_minimized(&self, minimized: bool) {
		self.window.set_minimized(minimized);
	}

	pub fn set_maximized(&self, maximized: bool) {
		self.window.set_maximized(maximized);
	}

	/// A canvas counts as maximized: its edges cannot be dragged.
	pub fn is_maximized(&self) -> bool {
		cfg!(target_arch = "wasm32") || self.window.is_maximized()
	}

	pub fn is_fullscreen(&self) -> bool {
		self.window.fullscreen().is_some()
	}

	pub fn is_tiled(&self) -> bool {
		#[cfg(target_os = "linux")]
		{
			use winit::platform::wayland::WindowExtWayland;
			self.window.is_tiled()
		}
		#[cfg(not(target_os = "linux"))]
		{
			false
		}
	}

	pub fn set_window_geometry_inset(&self, inset: u32) {
		#[cfg(target_os = "linux")]
		{
			use winit::platform::wayland::WindowExtWayland;
			self.window.set_window_geometry_inset(inset);
		}
		#[cfg(not(target_os = "linux"))]
		{
			let _ = inset;
		}
	}

	pub fn toggle_maximize(&self) {
		self.window.set_maximized(!self.window.is_maximized());
	}

	pub fn set_style(&self, style: WindowStyle) {
		#[cfg(target_os = "windows")]
		{
			use winit::platform::windows::{CornerPreference, WindowExtWindows};
			let frameless = style == WindowStyle::Frameless;
			self.window.set_decorations(!frameless);
			self.window.set_undecorated_shadow(frameless);
			self.window.set_corner_preference(if frameless {
				CornerPreference::Round
			} else {
				CornerPreference::Default
			});
		}
		#[cfg(not(target_os = "windows"))]
		{
			self.window.set_decorations(style == WindowStyle::Native);
		}
	}

	pub fn set_resizable(&self, resizable: bool) {
		self.window.set_resizable(resizable);
	}

	pub fn set_ime_mode(&self, mode: Option<crate::ime::ImeInputType>) {
		#[cfg(not(target_os = "android"))]
		self.window.set_ime_allowed(mode.is_some());
		#[cfg(target_os = "android")]
		match mode {
			Some(t) => crate::ime::show_soft_keyboard(t),
			None => crate::ime::hide_soft_keyboard(),
		}
	}

	/// Where the caret is, for the list of an input method, in points.
	pub fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32, scale: f32) {
		let [x, y, width, height] = [x, y, width, height].map(|v| f64::from(v * scale));
		self
			.window
			.set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(width, height));
	}

	pub fn update_ime_state(&self, text: &str, sel_start: usize, sel_end: usize) {
		crate::ime::update_ime_state(text, sel_start, sel_end);
	}

	pub fn set_ime_allowed(&self, allowed: bool) {
		self.set_ime_mode(allowed.then_some(crate::ime::ImeInputType::Text));
	}

	pub fn request_redraw(&self) {
		self.window.request_redraw();
	}

	pub fn window(&self) -> &Window {
		&self.window
	}

	pub fn width(&self) -> u32 {
		self.width
	}

	pub fn height(&self) -> u32 {
		self.height
	}

	pub fn scale_factor(&self) -> f64 {
		self.scale_factor
	}

	pub fn vsync(&self) -> bool {
		self.vsync
	}

	pub fn color_format(&self) -> Format {
		self.color_format
	}

	pub fn swapchain(&self) -> Option<&dyn Swapchain> {
		self.output.as_ref().map(|o| o.swapchain.as_ref())
	}

	pub fn surface(&self) -> Option<&dyn Surface> {
		self.output.as_ref().map(|o| o.surface.as_ref())
	}
}
