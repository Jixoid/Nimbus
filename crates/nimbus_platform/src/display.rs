/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


use std::sync::Arc;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowAttributes};

use nimbus_except::*;
use nimbus_rhi::{Command, Device, RenderTarget, RhiResult, Surface, Swapchain};


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum WindowStyle {
	#[default]
	Native,
	Frameless,
}

#[derive(Clone, Debug)]
pub struct DisplayOptions<'a> {
	pub title: &'a str,
	pub width: u32,
	pub height: u32,
	pub vsync: bool,
	pub style: WindowStyle,
	pub resizable: bool,
}

pub struct Display {
	swapchain: Box<dyn Swapchain>,
	surface: Box<dyn Surface>,
	window: Arc<Window>,
	width: u32,
	height: u32,
	scale_factor: f64,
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
			},
		)
	}

	pub fn new_with_options(event_loop: &ActiveEventLoop, device: &dyn Device, options: DisplayOptions<'_>) -> Result<Self, String> {
		let mut attributes = WindowAttributes::default()
			.with_title(options.title)
			.with_inner_size(LogicalSize::new(options.width, options.height))
			.with_resizable(options.resizable)
			.with_transparent(cfg!(target_os = "linux"));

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

		let win_handle = window.window_handle().map_err(|e| format!("Failed to get window handle: {e}"))?;
		let disp_handle = window.display_handle().map_err(|e| format!("Failed to get display handle: {e}"))?;

		let surface = device
			.create_surface(win_handle, disp_handle)
			.map_err(|e| format!("Failed to create surface: {e}"))?;
		let swapchain = device
			.create_swapchain(surface.as_ref(), phys_width, phys_height, options.vsync)
			.map_err(|e| format!("Failed to create swapchain: {e}"))?;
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
			swapchain,
			surface,
			window,
			width: actual_width,
			height: actual_height,
			scale_factor,
		})
	}

	pub fn resize(&mut self, width: u32, height: u32) {
		if width == 0 || height == 0 {
			return;
		}

		self.swapchain.resize(width, height);
		let (actual_width, actual_height) = self.swapchain.extent();
		self.width = actual_width;
		self.height = actual_height;
	}

	pub fn update_scale_factor(&mut self, scale_factor: f64) {
		self.scale_factor = scale_factor;
	}

	pub fn acquire_next_image(&mut self) -> u32 {
		self.swapchain.acquire_next_image()
	}

	pub fn try_acquire_next_image(&mut self) -> RhiResult<u32> {
		self.swapchain.try_acquire_next_image()
	}

	pub fn present(&mut self, cmd: &dyn Command, image_index: u32) {
		self.swapchain.present(cmd, image_index);
	}

	pub fn try_present(&mut self, cmd: &dyn Command, image_index: u32) -> RhiResult<()> {
		self.swapchain.try_present(cmd, image_index)
	}

	pub fn render_target(&self, index: u32) -> Option<&dyn RenderTarget> {
		self.swapchain.render_target(index)
	}

	pub fn set_cursor_icon(&self, icon: CursorIcon) {
		self.window.set_cursor(icon);
	}

	pub fn set_title(&self, title: &str) {
		self.window.set_title(title);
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

	pub fn is_maximized(&self) -> bool {
		self.window.is_maximized()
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
		self.swapchain.vsync()
	}

	pub fn swapchain(&self) -> &dyn Swapchain {
		self.swapchain.as_ref()
	}

	pub fn surface(&self) -> &dyn Surface {
		self.surface.as_ref()
	}
}
