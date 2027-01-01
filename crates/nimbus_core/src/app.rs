// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::path::PathBuf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use nimbus_except::Instant;
use nimbus_theme::{Monet, Theme, ThemeSubscription};
use slotmap::SlotMap;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use nimbus_except::*;
use nimbus_rhi::{Allocator, CommandManager, Device, PipelineManager, Uploader};

use crate::pipeline_cache::PipelineCacheFile;
use crate::anim::{Animated, Easing};
use crate::gpu::Gpu;
use crate::id::WindowHandle;
use crate::task::{IntoTask, Task, TaskQueue};
use crate::window::Window;


pub type PreRenderCallback = Box<dyn FnMut(&dyn Device, &dyn CommandManager, &mut Window) + 'static>;
pub type PreRenderResourcesCallback = Box<dyn FnMut(&dyn Device, &dyn Allocator, &dyn CommandManager, &dyn Uploader, &mut Window) + 'static>;

pub struct PreRenderRhi<'a> {
	pub device: &'a dyn Device,
	pub allocator: &'a dyn Allocator,
	pub pipeline_manager: &'a dyn PipelineManager,
	pub cmd_manager: &'a dyn CommandManager,
	pub uploader: &'a dyn Uploader,
}

pub type PreRenderRhiCallback = Box<dyn FnMut(&PreRenderRhi<'_>, &mut Window) + 'static>;


type LanguageCallback = Box<dyn FnMut(&mut AppContext)>;

pub struct AppContext<'a> {
	windows: &'a mut SlotMap<WindowHandle, Window>,
	theme: &'a mut Animated<Theme>,
	theme_anim_duration: Duration,
	reduced_motion: &'a AtomicBool,
	task_queue: &'a TaskQueue,
}

impl<'a> AppContext<'a> {
	pub fn create_window(&mut self, mut window: Window) -> WindowHandle {
		self.windows.insert_with_key(|k| {
			window.handle = k;
			window
		})
	}

	pub fn add_window(&mut self, title: impl Into<String>, width: u32, height: u32) -> WindowHandle {
		self.create_window(Window::new(title, width, height))
	}

	pub fn window(&self, handle: WindowHandle) -> Option<&Window> {
		self.windows.get(handle)
	}

	pub fn window_mut(&mut self, handle: WindowHandle) -> Option<&mut Window> {
		self.windows.get_mut(handle)
	}

	pub fn windows(&self) -> &SlotMap<WindowHandle, Window> {
		self.windows
	}

	pub fn windows_mut(&mut self) -> &mut SlotMap<WindowHandle, Window> {
		self.windows
	}

	pub fn close_window(&mut self, handle: WindowHandle) {
		if let Some(win) = self.windows.get_mut(handle) {
			win.close();
		}
	}

	pub fn task_queue(&self) -> TaskQueue {
		self.task_queue.clone()
	}

	pub fn push_task<M, F: IntoTask<M>>(&self, task: F) {
		self.task_queue.push(task);
	}

	pub fn window_task_queue(&self, handle: WindowHandle) -> Option<TaskQueue> {
		self.windows.get(handle).map(|w| w.task_queue())
	}

	pub fn theme(&self) -> Theme {
		self.theme.value()
	}

	pub fn target_theme(&self) -> &Theme {
		self.theme.target()
	}

	pub fn update_theme<F: FnOnce(&mut Theme)>(&mut self, f: F) {
		apply_theme_update(self.theme, self.theme_anim_duration, self.reduced_motion, self.windows, f);
	}
}

fn apply_theme_update(
	theme: &mut Animated<Theme>,
	theme_anim_duration: Duration,
	reduced_motion: &AtomicBool,
	windows: &mut SlotMap<WindowHandle, Window>,
	f: impl FnOnce(&mut Theme),
) {
	let mut next = *theme.target();
	f(&mut next);
	if next != *theme.target() {
		let instant = reduced_motion.load(Ordering::Relaxed) || theme_anim_duration.is_zero();
		if instant {
			theme.snap_to(next);
		} else {
			theme.set_target(next, theme_anim_duration, Easing::EaseOut);
		}
		for window in windows.values_mut() {
			window.tree.needs_redraw = true;
		}
	}
}


pub struct Application {
	pub theme: Theme,
	pub windows: SlotMap<WindowHandle, Window>,
	pub task_queue: TaskQueue,
	on_pre_render: Option<PreRenderCallback>,
	on_pre_render_resources: Option<PreRenderResourcesCallback>,
	on_pre_render_rhi: Option<PreRenderRhiCallback>,
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	on_device_restored: Option<PreRenderRhiCallback>,
	on_suspend: Option<Box<dyn FnMut()>>,
	on_language_changed: Option<LanguageCallback>,
	follow_system_theme: bool,
	theme_transition_duration: Duration,
	pipeline_cache_dir: Option<PathBuf>,
	#[cfg(not(target_arch = "wasm32"))]
	vulkan: Option<ash::vk::PFN_vkGetInstanceProcAddr>,
}

impl Application {
	pub fn new(theme: Theme) -> Self {
		Self {
			theme,
			windows: SlotMap::with_key(),
			task_queue: TaskQueue::new(),
			on_pre_render: None,
			on_pre_render_resources: None,
			on_pre_render_rhi: None,
			on_device_restored: None,
			on_suspend: None,
			on_language_changed: None,
			follow_system_theme: false,
			theme_transition_duration: Duration::from_millis(220),
			pipeline_cache_dir: None,
			#[cfg(not(target_arch = "wasm32"))]
			vulkan: None,
		}
	}

	pub fn follow_system_theme(&mut self) -> &mut Self {
		self.follow_system_theme = true;
		self
	}

	pub fn set_follow_system_theme(&mut self, enabled: bool) -> &mut Self {
		self.follow_system_theme = enabled;
		self
	}

	pub fn set_theme_transition_duration(&mut self, duration: Duration) -> &mut Self {
		self.theme_transition_duration = duration;
		self
	}

	/// Keeps compiled GPU pipelines in this folder, so that later starts are faster. On Android the folder of the app is the default.
	/// Browsers do this on their own.
	pub fn set_pipeline_cache_dir(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
		self.pipeline_cache_dir = Some(dir.into());
		self
	}

	/// Draws with the Vulkan behind this function instead of the one of the system. An application that shows the images of
	/// another Vulkan device needs the same driver for both.
	#[cfg(not(target_arch = "wasm32"))]
	pub fn set_vulkan(&mut self, get_instance_proc_addr: ash::vk::PFN_vkGetInstanceProcAddr) -> &mut Self {
		self.vulkan = Some(get_instance_proc_addr);
		self
	}

	pub fn set_on_pre_render<F>(&mut self, callback: F)
	where
		F: FnMut(&dyn Device, &dyn CommandManager, &mut Window) + 'static,
	{
		self.on_pre_render = Some(Box::new(callback));
	}

	/// Like [`set_on_pre_render`](Self::set_on_pre_render), with what is needed to create and fill textures.
	pub fn set_on_pre_render_with_resources<F>(&mut self, callback: F)
	where
		F: FnMut(&dyn Device, &dyn Allocator, &dyn CommandManager, &dyn Uploader, &mut Window) + 'static,
	{
		self.on_pre_render_resources = Some(Box::new(callback));
	}

	/// Like [`set_on_pre_render_with_resources`](Self::set_on_pre_render_with_resources),
	/// also exposing the [`PipelineManager`] so custom GPU pipelines can be created on the shared device.
	pub fn set_on_pre_render_rhi<F>(&mut self, callback: F)
	where
		F: FnMut(&PreRenderRhi<'_>, &mut Window) + 'static,
	{
		self.on_pre_render_rhi = Some(Box::new(callback));
	}

	/// Runs for each window after the GPU was reset or taken away and another device was opened. Everything the application
	/// made with the old device, such as textures and pipelines, has to be made again here. Not called in browsers.
	pub fn set_on_device_restored<F>(&mut self, callback: F)
	where
		F: FnMut(&PreRenderRhi<'_>, &mut Window) + 'static,
	{
		self.on_device_restored = Some(Box::new(callback));
	}

	/// Runs when the application goes to the background on Android, which may end it there without any further notice. What
	/// is not saved yet has to be saved before `callback` returns.
	pub fn set_on_suspend<F: FnMut() + 'static>(&mut self, callback: F) {
		self.on_suspend = Some(Box::new(callback));
	}

	/// Adds the texts of a language, in the format of Fluent; see [`nimbus_i18n::add_language`].
	#[cfg(feature = "i18n")]
	pub fn add_language(&mut self, tag: &str, source: &str) -> Result<&mut Self, String> {
		nimbus_i18n::add_language(tag, source)?;
		Ok(self)
	}

	/// The language of the system is the default. [`nimbus_i18n::set_language`] changes it while the application runs.
	#[cfg(feature = "i18n")]
	pub fn set_language(&mut self, language: impl Into<nimbus_i18n::Language>) -> Result<&mut Self, String> {
		nimbus_i18n::set_language(language)?;
		Ok(self)
	}

	/// Runs after the language changed and the widgets with bound texts got theirs. Texts that the application puts
	/// together itself, such as the title of a window, are made again here.
	#[cfg(feature = "i18n")]
	pub fn set_on_language_changed<F: FnMut(&mut AppContext) + 'static>(&mut self, callback: F) {
		self.on_language_changed = Some(Box::new(callback));
	}

	pub fn task_queue(&self) -> TaskQueue {
		self.task_queue.clone()
	}

	pub fn push_task<M, F: IntoTask<M>>(&self, task: F) {
		self.task_queue.push(task);
	}

	pub fn window_task_queue(&self, handle: WindowHandle) -> Option<TaskQueue> {
		self.windows.get(handle).map(|w| w.task_queue())
	}


	pub fn create_window(&mut self, mut window: Window) -> WindowHandle {
		self.windows.insert_with_key(|k| {
			window.handle = k;
			window
		})
	}

	pub fn add_window(&mut self, title: impl Into<String>, width: u32, height: u32) -> WindowHandle {
		self.create_window(Window::new(title, width, height))
	}


	pub fn window(&self, handle: WindowHandle) -> Option<&Window> {
		self.windows.get(handle)
	}

	pub fn window_mut(&mut self, handle: WindowHandle) -> Option<&mut Window> {
		self.windows.get_mut(handle)
	}

	pub fn close_window(&mut self, handle: WindowHandle) {
		if let Some(win) = self.windows.get_mut(handle) {
			win.close();
		}
	}


	/// Returns after the last window was closed. In a browser it returns at once, and the application goes on with the page.
	/// There the first window fills the canvas with the id `nimbus`, or the whole page if there is none.
	pub fn run(self) -> Result<(), String> {
		let event_loop = EventLoop::new().map_err(|e| format!("Failed to create EventLoop: {e}"))?;
		self.run_with_event_loop(event_loop)
	}

	#[cfg(target_os = "android")]
	pub fn run_android(mut self, android_app: winit::platform::android::activity::AndroidApp) -> Result<(), String> {
		use winit::platform::android::EventLoopBuilderExtAndroid;
		nimbus_platform::dialog::init_android(android_app.vm_as_ptr(), android_app.activity_as_ptr());
		if self.pipeline_cache_dir.is_none() {
			self.pipeline_cache_dir = android_app.internal_data_path().map(|dir| dir.join("pipelines"));
		}
		let event_loop = EventLoop::builder()
			.with_android_app(android_app)
			.build()
			.map_err(|e| format!("Failed to create Android EventLoop: {e}"))?;
		self.run_with_event_loop(event_loop)
	}

	fn run_with_event_loop(self, event_loop: EventLoop<()>) -> Result<(), String> {
		event_loop.set_control_flow(ControlFlow::Wait);
		let proxy = event_loop.create_proxy();
		let waker = move || {
			let _ = proxy.send_event(());
		};
		self.task_queue.set_waker(waker.clone());
		nimbus_platform::ime::set_ime_waker(waker.clone());
		#[cfg(feature = "i18n")]
		nimbus_i18n::set_waker(waker.clone());

		nimbus_platform::watch_animation_scale();
		let reduced_motion = Arc::new(AtomicBool::new(false));
		let theme_sub = if self.follow_system_theme {
			let queue = self.task_queue.clone();
			let rm = reduced_motion.clone();
			Some(Monet::subscribe(move |monet, is_reduced_motion| {
				rm.store(is_reduced_motion, Ordering::Relaxed);
				crate::anim::set_reduced_motion(is_reduced_motion);
				queue.push_theme(move |theme| {
					theme.monet = monet;
				});
			}))
		} else {
			None
		};

		let mut runner = AppRunner {
			#[cfg(all(feature = "gamepad", any(target_os = "linux", target_os = "windows")))]
			gamepads: Some(crate::gamepad::Gamepads::open(Arc::new(waker.clone()))),
			waker: Some(Arc::new(waker)),
			theme: Animated::new(self.theme),
			theme_was_animating: false,
			theme_anim_duration: self.theme_transition_duration,
			reduced_motion,
			_theme_sub: theme_sub,
			windows: self.windows,
			task_queue: self.task_queue,
			on_pre_render: self.on_pre_render,
			on_pre_render_resources: self.on_pre_render_resources,
			on_pre_render_rhi: self.on_pre_render_rhi,
			on_suspend: self.on_suspend,
			on_language_changed: self.on_language_changed,
			texts_revision: None,
			winit_map: HashMap::new(),
			is_resumed: false,
			gpu: None,
			start_error: None,
			pipeline_cache_dir: self.pipeline_cache_dir,
			pipeline_cache: None,
			on_device_restored: self.on_device_restored,
			recovery: None,
			#[cfg(not(target_arch = "wasm32"))]
			vulkan: self.vulkan,
		};

		#[cfg(not(target_arch = "wasm32"))]
		{
			event_loop
				.run_app(&mut runner)
				.map_err(|e| format!("Event loop exited with error: {e}"))?;
			runner.start_error.take().map_or(Ok(()), Err)
		}
		#[cfg(target_arch = "wasm32")]
		{
			use winit::platform::web::EventLoopExtWebSys;
			nimbus_except::show_panics();
			wasm_bindgen_futures::spawn_local(async move {
				match Gpu::open().await {
					Ok(gpu) => {
						runner.set_gpu(gpu);
						event_loop.spawn_app(runner);
					}
					Err(e) => nimbus_platform::web::show_error(&e),
				}
			});
			Ok(())
		}
	}
}


/// For a driver that is reset or replaced, 30 seconds in all.
#[cfg(not(target_arch = "wasm32"))]
const RECOVERY_TRIES: u32 = 30;
#[cfg(not(target_arch = "wasm32"))]
const RECOVERY_DELAY: Duration = Duration::from_secs(1);

struct AppRunner {
	#[cfg(all(feature = "gamepad", any(target_os = "linux", target_os = "windows")))]
	gamepads: Option<crate::gamepad::Gamepads>,
	waker: Option<Arc<dyn Fn() + Send + Sync>>,
	theme: Animated<Theme>,
	theme_was_animating: bool,
	theme_anim_duration: Duration,
	reduced_motion: Arc<AtomicBool>,
	_theme_sub: Option<ThemeSubscription>,
	windows: SlotMap<WindowHandle, Window>,
	task_queue: TaskQueue,
	on_pre_render: Option<PreRenderCallback>,
	on_pre_render_resources: Option<PreRenderResourcesCallback>,
	on_pre_render_rhi: Option<PreRenderRhiCallback>,
	on_suspend: Option<Box<dyn FnMut()>>,
	on_language_changed: Option<LanguageCallback>,
	/// Of the texts that the widgets have. `None` before the first frame.
	texts_revision: Option<u64>,
	winit_map: HashMap<WindowId, WindowHandle>,
	is_resumed: bool,
	gpu: Option<Gpu>,
	/// Why the application could not open; `run` returns it.
	start_error: Option<String>,
	pipeline_cache_dir: Option<PathBuf>,
	pipeline_cache: Option<PipelineCacheFile>,
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	on_device_restored: Option<PreRenderRhiCallback>,
	/// How often a lost device was tried to be replaced, and when to try again.
	recovery: Option<(u32, Instant)>,
	#[cfg(not(target_arch = "wasm32"))]
	vulkan: Option<ash::vk::PFN_vkGetInstanceProcAddr>,
}

impl AppRunner {
	/// A browser opens its GPU before the event loop starts.
	#[cfg(not(target_arch = "wasm32"))]
	fn init_device(&mut self) -> Result<(), String> {
		let gpu = Gpu::open(self.vulkan)?;
		self.set_gpu(gpu);
		Ok(())
	}

	fn set_gpu(&mut self, gpu: Gpu) {
		self.pipeline_cache = self.pipeline_cache_dir.as_deref().and_then(|dir| PipelineCacheFile::open(gpu.device.as_ref(), dir));
		self.gpu = Some(gpu);
	}

	fn init_pending_windows(&mut self, event_loop: &ActiveEventLoop) {
		let Some(gpu) = &self.gpu else { return };
		let device = gpu.device.as_ref();
		let allocator = gpu.allocator.as_ref();
		let pipeline_manager = gpu.pipeline_manager.as_ref();
		let cmd_manager = gpu.cmd_manager.as_ref();

		let mut opened = false;
		for (handle, window) in self.windows.iter_mut() {
			if window.display.is_none() && !window.should_close {
				if let Some(waker) = &self.waker {
					let waker = Arc::clone(waker);
					window.tree.task_queue.set_waker(move || waker());
				}
				match window.init_graphics(event_loop, device, allocator, pipeline_manager, cmd_manager, self.waker.clone()) {
					Ok(winit_id) => {
						self.winit_map.insert(winit_id, handle);
						opened = true;
						window.request_redraw();
					}
					Err(e) => {
						nimbus_error!("Failed to create window \"{}\": {}", window.title, e);
						window.should_close = true;
						#[cfg(target_arch = "wasm32")]
						nimbus_platform::web::show_error(&e);
						if self.winit_map.is_empty() {
							self.start_error = Some(format!("Failed to create window \"{}\": {e}", window.title));
						}
					}
				}
			}
		}
		if opened && let Some(cache) = &mut self.pipeline_cache {
			cache.save(device);
		}
	}

	/// Opens another device if the GPU was reset or taken away, and gives it to every window.
	#[cfg(not(target_arch = "wasm32"))]
	fn recover_device(&mut self, event_loop: &ActiveEventLoop) {
		let is_lost = self.gpu.as_ref().is_some_and(|gpu| gpu.device.is_lost());
		if !is_lost && self.recovery.is_none() {
			return;
		}
		let (tries, at) = self.recovery.unwrap_or((0, Instant::now()));
		if Instant::now() < at {
			return;
		}
		for window in self.windows.values_mut() {
			window.release_graphics();
		}
		self.pipeline_cache = None;
		self.gpu = None;

		let opened = self.init_device().and_then(|()| {
			let Some(gpu) = &self.gpu else { return Ok(()) };
			for window in self.windows.values_mut() {
				window.restore_graphics(
					gpu.device.as_ref(),
					gpu.allocator.as_ref(),
					gpu.pipeline_manager.as_ref(),
					gpu.cmd_manager.as_ref(),
				)?;
				if let Some(restored) = &mut self.on_device_restored {
					restored(&gpu.pre_render(), window);
				}
			}
			Ok(())
		});
		match opened {
			Ok(()) => {
				nimbus_log!("Drawing goes on with a new GPU device");
				self.recovery = None;
			}
			// A driver that is just being installed or reset takes a while.
			Err(e) if tries < RECOVERY_TRIES => {
				nimbus_warn!("The GPU cannot be used yet: {e}");
				self.recovery = Some((tries + 1, Instant::now() + RECOVERY_DELAY));
			}
			Err(e) => {
				self.start_error = Some(format!("The GPU was lost and did not come back: {e}"));
				event_loop.exit();
			}
		}
	}

	fn drop_closed_windows(&mut self, event_loop: &ActiveEventLoop) {
		let closed_windows: Vec<_> = self.windows.iter().filter(|(_, w)| w.should_close).map(|(handle, w)| (handle, w.winit_id)).collect();
		if !closed_windows.is_empty() {
			if let Some(gpu) = &self.gpu {
				gpu.device.wait_idle();
			}
			for (handle, winit_id) in closed_windows {
				if let Some(wid) = winit_id {
					self.winit_map.remove(&wid);
				}
				self.windows.remove(handle);
			}
			if self.windows.is_empty() {
				nimbus_log!("All windows closed. Exiting Nimbus Application.");
				event_loop.exit();
			}
		}
	}

	fn collect_window_app_tasks(&mut self) {
		for window in self.windows.values_mut() {
			for task in window.take_app_tasks() {
				self.task_queue.push_raw(task);
			}
		}
	}

	/// Gives the windows their texts again if the language changed.
	fn update_language(&mut self) {
		let revision = nimbus_i18n::revision();
		let before = self.texts_revision.replace(revision);
		let is_changed = before != Some(revision);
		let theme = self.theme.value();
		for window in self.windows.values_mut() {
			if is_changed || window.tree.has_pending_texts() {
				window.tree.translate(&theme);
			}
		}
		// The first time, the application only made its texts.
		if is_changed
			&& before.is_some()
			&& let Some(changed) = &mut self.on_language_changed
		{
			changed(&mut AppContext {
				windows: &mut self.windows,
				theme: &mut self.theme,
				theme_anim_duration: self.theme_anim_duration,
				reduced_motion: self.reduced_motion.as_ref(),
				task_queue: &self.task_queue,
			});
		}
	}

	fn process_app_tasks(&mut self) {
		for _ in 0..64 {
			let tasks = self.task_queue.drain_all();
			if tasks.is_empty() {
				break;
			}
			for task in tasks {
				match task {
					Task::Plain(f) => f(),
					Task::Tree(f) => {
						if let Some(window) = self.windows.values_mut().next() {
							f(&mut window.tree);
							window.tree.needs_redraw = true;
						}
					}
					Task::Window(f) => {
						if let Some(window) = self.windows.values_mut().next() {
							f(window);
							window.tree.needs_redraw = true;
						}
					}
					Task::Theme(f) => {
						apply_theme_update(
							&mut self.theme,
							self.theme_anim_duration,
							self.reduced_motion.as_ref(),
							&mut self.windows,
							f,
						);
					}
					Task::App(f) => {
						let mut ctx = AppContext {
							windows: &mut self.windows,
							theme: &mut self.theme,
							theme_anim_duration: self.theme_anim_duration,
							reduced_motion: self.reduced_motion.as_ref(),
							task_queue: &self.task_queue,
						};
						f(&mut ctx);
					}
				}
			}
		}
	}
}

impl Drop for AppRunner {
	fn drop(&mut self) {
		if let Some(gpu) = &self.gpu {
			gpu.device.wait_idle();
		}
		self.on_pre_render = None;
		self.on_pre_render_resources = None;
		self.on_pre_render_rhi = None;
		self.windows.clear();
		self.winit_map.clear();
		self.gpu = None;
	}
}

impl ApplicationHandler for AppRunner {
	fn resumed(&mut self, event_loop: &ActiveEventLoop) {
		#[cfg(not(target_arch = "wasm32"))]
		if self.gpu.is_none() {
			nimbus_log!("Initializing Application shared RHI Device");
			if let Err(e) = self.init_device() {
				self.start_error = Some(e);
				event_loop.exit();
				return;
			}
		}

		self.is_resumed = true;
		#[cfg(feature = "i18n")]
		nimbus_i18n::check_system();
		self.update_language();
		self.init_pending_windows(event_loop);
	}

	fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
		// A page that the user left keeps its canvas.
		if cfg!(target_arch = "wasm32") {
			return;
		}
		if let Some(save) = &mut self.on_suspend {
			save();
		}
		self.is_resumed = false;
		if let Some(gpu) = &self.gpu {
			gpu.device.wait_idle();
		}
		self.winit_map.clear();
		for window in self.windows.values_mut() {
			window.display = None;
			window.winit_id = None;
		}
	}

	fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
		let handle = match self.winit_map.get(&window_id).copied() {
			Some(h) => h,
			None => return,
		};

		let Some(gpu) = &self.gpu else { return };
		let device = gpu.device.as_ref();

		let mut should_destroy = false;

		if let Some(window) = self.windows.get_mut(handle) {
			#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
			if let (Some(accessibility), Some(display)) = (&mut window.accessibility, &window.display) {
				accessibility.process_event(display.window(), &event);
			}
			match &event {
				WindowEvent::CloseRequested => {
					nimbus_log!("Close requested for window \"{}\"", window.title);
					window.handle_event(&event);
					if window.should_close {
						should_destroy = true;
					}
				}

				WindowEvent::RedrawRequested => {
					if let Some(cb) = &mut self.on_pre_render {
						cb(device, gpu.cmd_manager.as_ref(), window);
					}
					if let Some(cb) = &mut self.on_pre_render_resources {
						cb(device, gpu.allocator.as_ref(), gpu.cmd_manager.as_ref(), gpu.uploader.as_ref(), window);
					}
					if let Some(cb) = &mut self.on_pre_render_rhi {
						cb(&gpu.pre_render(), window);
					}
					let current_theme = self.theme.value();
					window.render_frame(device, gpu.allocator.as_ref(), gpu.uploader.as_ref(), &current_theme);
				}

				_ => {
					window.handle_event(&event);
				}
			}
		}

		if should_destroy {
			device.wait_idle();
			self.winit_map.remove(&window_id);
			self.windows.remove(handle);

			if self.windows.is_empty() {
				nimbus_log!("All windows closed. Exiting Nimbus Application.");
				event_loop.exit();
			}
		}
	}

	fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device: winit::event::DeviceId, event: winit::event::DeviceEvent) {
		for (_, window) in &mut self.windows {
			if window.window_focused {
				window.tap_input(crate::window::RawInput::Device(&event));
			}
		}
	}

	fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
		self.collect_window_app_tasks();
		self.process_app_tasks();

		// One frame more than the animation, for its end value.
		let theme_animating = self.theme.is_animating();
		if theme_animating || self.theme_was_animating {
			for window in self.windows.values_mut() {
				window.tree.needs_redraw = true;
			}
		}
		self.theme_was_animating = theme_animating;

		#[cfg(all(feature = "gamepad", any(target_os = "linux", target_os = "windows")))]
		if let Some(gamepads) = &self.gamepads {
			let inputs = gamepads.take();
			if let Some(window) = self.windows.values_mut().find(|window| window.window_focused) {
				for input in inputs {
					window.dispatch_gamepad(input);
				}
			}
		}

		let has_ime = nimbus_platform::ime::has_pending_ime_events();
		let back_events = if nimbus_platform::back::has_pending_back_events() {
			nimbus_platform::back::drain_back_events()
		} else {
			Vec::new()
		};
		let insets = nimbus_platform::insets::system_insets();
		let mut any_wants_back = false;
		for window in self.windows.values_mut() {
			window.set_system_insets(insets);
			let has_tasks = !window.tree.task_queue.is_empty() || has_ime;
			if has_tasks {
				window.process_tasks();
			}
			let scale = window.scale_factor().max(1.0);
			for ev in &back_events {
				let ev = match *ev {
					nimbus_platform::back::BackEvent::Started { progress, y, edge } => {
						nimbus_platform::back::BackEvent::Started { progress, y: y / scale, edge }
					}
					nimbus_platform::back::BackEvent::Progressed { progress, y, edge } => {
						nimbus_platform::back::BackEvent::Progressed { progress, y: y / scale, edge }
					}
					other => other,
				};
				window.dispatch_back(ev);
			}
			// No event of the window follows, which would do this.
			if has_tasks || !back_events.is_empty() {
				window.follow_focus(false);
			}
			if window.wants_back() {
				any_wants_back = true;
			}
		}
		nimbus_platform::back::set_back_intercept(any_wants_back);

		self.collect_window_app_tasks();
		if !self.task_queue.is_empty() {
			self.process_app_tasks();
		}

		// The windows of an Android app share the one surface that its activity has.
		if cfg!(target_os = "android") {
			self.drop_closed_windows(event_loop);
		}
		self.update_language();
		if self.is_resumed {
			self.init_pending_windows(event_loop);
		}

		self.drop_closed_windows(event_loop);
		#[cfg(not(target_arch = "wasm32"))]
		if self.is_resumed {
			self.recover_device(event_loop);
		}
		for window in self.windows.values_mut() {
			window.tick(Instant::now());
			#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
			if let Some(accessibility) = &mut window.accessibility {
				accessibility.run_requests(&mut window.tree);
			}
			if window.tree.wake_up(Instant::now()) || window.tree.needs_redraw || window.tree.wants_layout() || window.check_size_changed() {
				window.request_redraw();
			}
		}
		let wake_at = self.windows.values().flat_map(|w| [w.tree.wake_at(), w.next_tick()]).flatten().chain(self.recovery.map(|(_, at)| at)).min();
		event_loop.set_control_flow(wake_at.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_theme::{ElevationTokens, Monet, RadiusTokens, StrokeTokens};

	fn test_theme() -> Theme {
		Theme {
			elevation: ElevationTokens::default(),
			radius: RadiusTokens::default(),
			stroke: StrokeTokens::default(),
			monet: Monet::from_seed(nimbus_math::Color::from_oklch(0.65, 0.14, 245.0), true),
		}
	}

	fn make_runner(app: Application) -> AppRunner {
		AppRunner {
			#[cfg(all(feature = "gamepad", any(target_os = "linux", target_os = "windows")))]
			gamepads: None,
			waker: None,
			theme: Animated::new(app.theme),
			theme_was_animating: false,
			theme_anim_duration: app.theme_transition_duration,
			reduced_motion: Arc::new(AtomicBool::new(false)),
			_theme_sub: None,
			windows: app.windows,
			task_queue: app.task_queue,
			on_pre_render: app.on_pre_render,
			on_pre_render_resources: app.on_pre_render_resources,
			on_pre_render_rhi: app.on_pre_render_rhi,
			on_suspend: app.on_suspend,
			on_language_changed: app.on_language_changed,
			texts_revision: None,
			winit_map: HashMap::new(),
			is_resumed: false,
			gpu: None,
			start_error: None,
			pipeline_cache_dir: app.pipeline_cache_dir,
			pipeline_cache: None,
			on_device_restored: app.on_device_restored,
			recovery: None,
			vulkan: app.vulkan,
		}
	}

	#[cfg(feature = "i18n")]
	#[test]
	fn windows_change_with_the_language() {
		let mut app = Application::new(test_theme());
		app.add_language("en", "title = Notes").unwrap().add_language("tr", "title = Notlar").unwrap().set_language("en").unwrap();
		let handle = app.add_window("", 800, 600);
		app.set_on_language_changed(move |ctx| {
			let title = nimbus_i18n::tr("title");
			ctx.window_mut(handle).unwrap().set_title(&title);
		});
		let mut runner = make_runner(app);
		runner.update_language();
		assert_eq!(runner.windows[handle].title, "", "nothing changed yet");
		nimbus_i18n::set_language("tr").unwrap();
		runner.update_language();
		assert_eq!(runner.windows[handle].title, "Notlar");
	}

	#[test]
	fn test_runtime_window_creation_via_app_task_queue() {
		let mut app = Application::new(test_theme());
		let main_handle = app.add_window("Main", 800, 600);
		let app_tasks = app.task_queue();

		let created = Arc::new(std::sync::Mutex::new(None::<WindowHandle>));
		let created_cb = created.clone();
		app_tasks.push_app(move |ctx| {
			let h = ctx.add_window("Secondary", 480, 320);
			*created_cb.lock().unwrap() = Some(h);
		});

		let mut runner = make_runner(app);
		runner.process_app_tasks();

		let sub_handle = created.lock().unwrap().expect("secondary window should be created");
		assert_ne!(main_handle, sub_handle);
		assert_eq!(runner.windows.len(), 2);
		let sub = runner.windows.get(sub_handle).expect("window should exist in runner");
		assert_eq!(sub.title, "Secondary");
		assert_eq!(sub.handle(), sub_handle);
		assert_eq!(sub.width(), 480);
		assert_eq!(sub.height(), 320);
	}

	#[test]
	fn test_window_task_queue_forwards_app_tasks() {
		let mut app = Application::new(test_theme());
		let main_handle = app.add_window("Main", 800, 600);
		let win_tasks = app.window_task_queue(main_handle).unwrap();

		win_tasks.push(|ctx: &mut AppContext<'_>| {
			ctx.create_window(Window::new("From Widget", 320, 240));
		});

		let mut runner = make_runner(app);
		// UiTree::process_tasks defers App tasks back to the queue
		runner.windows.get_mut(main_handle).unwrap().tree.process_tasks();
		// Window::process_tasks moves App tasks into pending_app_tasks
		runner.windows.get_mut(main_handle).unwrap().process_tasks();
		// AppRunner collects and executes them
		runner.collect_window_app_tasks();
		runner.process_app_tasks();

		assert_eq!(runner.windows.len(), 2);
		assert!(runner.windows.values().any(|w| w.title == "From Widget"));
	}

	#[test]
	fn test_set_on_pre_render_rhi_registers_and_drops() {
		struct DropGuard(Arc<AtomicBool>);
		impl Drop for DropGuard {
			fn drop(&mut self) {
				self.0.store(true, Ordering::SeqCst);
			}
		}

		let dropped = Arc::new(AtomicBool::new(false));
		let guard = DropGuard(dropped.clone());

		let mut app = Application::new(test_theme());
		app.set_on_pre_render_rhi(move |_rhi, _window| {
			let _keep = &guard;
		});

		let runner = make_runner(app);
		assert!(runner.on_pre_render_rhi.is_some());
		assert!(!dropped.load(Ordering::SeqCst));

		drop(runner);
		assert!(dropped.load(Ordering::SeqCst));
	}
}
