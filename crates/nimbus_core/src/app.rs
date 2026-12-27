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
use std::time::{Duration, Instant};
use nimbus_theme::{Monet, Theme, ThemeSubscription};
use ash::vk;
use slotmap::SlotMap;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use nimbus_except::*;
use nimbus_rhi::{Allocator, CommandManager, Device, PipelineManager, Uploader};
use nimbus_rhi_vk::VkDevice;

use crate::pipeline_cache::PipelineCacheFile;
use crate::anim::{Animated, Easing};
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
	follow_system_theme: bool,
	theme_transition_duration: Duration,
	pipeline_cache_dir: Option<PathBuf>,
	vulkan: Option<vk::PFN_vkGetInstanceProcAddr>,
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
			follow_system_theme: false,
			theme_transition_duration: Duration::from_millis(220),
			pipeline_cache_dir: None,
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
	pub fn set_pipeline_cache_dir(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
		self.pipeline_cache_dir = Some(dir.into());
		self
	}

	/// Draws with the Vulkan behind this function instead of the one of the system. An application that shows the images of
	/// another Vulkan device needs the same driver for both.
	pub fn set_vulkan(&mut self, get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr) -> &mut Self {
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

		let reduced_motion = Arc::new(AtomicBool::new(false));
		let theme_sub = if self.follow_system_theme {
			let queue = self.task_queue.clone();
			let rm = reduced_motion.clone();
			Some(Monet::subscribe(move |monet, is_reduced_motion| {
				rm.store(is_reduced_motion, Ordering::Relaxed);
				queue.push_theme(move |theme| {
					theme.monet = monet;
				});
			}))
		} else {
			None
		};

		let mut runner = AppRunner {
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
			winit_map: HashMap::new(),
			is_resumed: false,
			device: None,
			allocator: None,
			pipeline_manager: None,
			cmd_manager: None,
			uploader: None,
			start_error: None,
			pipeline_cache_dir: self.pipeline_cache_dir,
			pipeline_cache: None,
			vulkan: self.vulkan,
		};

		event_loop
			.run_app(&mut runner)
			.map_err(|e| format!("Event loop exited with error: {e}"))?;

		runner.start_error.take().map_or(Ok(()), Err)
	}
}


struct AppRunner {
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
	winit_map: HashMap<WindowId, WindowHandle>,
	is_resumed: bool,
	uploader: Option<Arc<dyn Uploader>>,
	cmd_manager: Option<Arc<dyn CommandManager>>,
	pipeline_manager: Option<Arc<dyn PipelineManager>>,
	allocator: Option<Arc<dyn Allocator>>,
	device: Option<Arc<dyn Device>>,
	/// Why the application could not open; `run` returns it.
	start_error: Option<String>,
	pipeline_cache_dir: Option<PathBuf>,
	pipeline_cache: Option<PipelineCacheFile>,
	vulkan: Option<vk::PFN_vkGetInstanceProcAddr>,
}

impl AppRunner {
	fn init_device(&mut self) -> Result<(), String> {
		let entry = match self.vulkan {
			Some(get_instance_proc_addr) => unsafe { ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr }) },
			None => unsafe { ash::Entry::load() }.map_err(|e| format!("Failed to open Vulkan: {e}"))?,
		};
		let mut vk_device = VkDevice::new_with_entry(entry, "Nimbus Application", 0, 1, 0, 0, cfg!(debug_assertions))
			.map_err(|e| format!("Failed to initialize RHI device: {e}"))?;
		let allocator: Arc<dyn Allocator> = Arc::new(vk_device.create_allocator());
		let pipeline_manager: Arc<dyn PipelineManager> = Arc::new(vk_device.create_pipeline_manager());
		let cmd_manager: Arc<dyn CommandManager> = Arc::new(
			vk_device
				.create_command_manager()
				.map_err(|e| format!("Failed to create RHI command manager: {e}"))?,
		);
		let uploader: Arc<dyn Uploader> = Arc::new(vk_device.create_uploader(allocator.clone(), cmd_manager.clone()));
		vk_device.init_descriptor_heap(allocator.as_ref());

		self.pipeline_cache = self.pipeline_cache_dir.as_deref().and_then(|dir| PipelineCacheFile::open(&vk_device, dir));
		self.device = Some(Arc::new(vk_device));
		self.allocator = Some(allocator);
		self.pipeline_manager = Some(pipeline_manager);
		self.cmd_manager = Some(cmd_manager);
		self.uploader = Some(uploader);
		Ok(())
	}

	fn init_pending_windows(&mut self, event_loop: &ActiveEventLoop) {
		let (Some(device), Some(allocator), Some(pipeline_manager), Some(cmd_manager)) = (
			self.device.as_ref(),
			self.allocator.as_ref(),
			self.pipeline_manager.as_ref(),
			self.cmd_manager.as_ref(),
		) else {
			return;
		};

		let device = device.as_ref();
		let allocator = allocator.as_ref();
		let pipeline_manager = pipeline_manager.as_ref();
		let cmd_manager = cmd_manager.as_ref();

		let mut opened = false;
		for (handle, window) in self.windows.iter_mut() {
			if window.display.is_none() && !window.should_close {
				if let Some(waker) = &self.waker {
					let waker = Arc::clone(waker);
					window.tree.task_queue.set_waker(move || waker());
				}
				match window.init_graphics(event_loop, device, allocator, pipeline_manager, cmd_manager) {
					Ok(winit_id) => {
						self.winit_map.insert(winit_id, handle);
						opened = true;
						window.request_redraw();
					}
					Err(e) => {
						nimbus_error!("Failed to create window \"{}\": {}", window.title, e);
						window.should_close = true;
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

	fn drop_closed_windows(&mut self, event_loop: &ActiveEventLoop) {
		let closed_windows: Vec<_> = self.windows.iter().filter(|(_, w)| w.should_close).map(|(handle, w)| (handle, w.winit_id)).collect();
		if !closed_windows.is_empty() {
			if let Some(device) = &self.device {
				device.wait_idle();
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
		if let Some(device) = &self.device {
			device.wait_idle();
		}
		self.on_pre_render = None;
		self.on_pre_render_resources = None;
		self.on_pre_render_rhi = None;
		self.windows.clear();
		self.winit_map.clear();
		self.uploader = None;
		self.cmd_manager = None;
		self.pipeline_manager = None;
		self.allocator = None;
		self.device = None;
	}
}

impl ApplicationHandler for AppRunner {
	fn resumed(&mut self, event_loop: &ActiveEventLoop) {
		if self.device.is_none() {
			nimbus_log!("Initializing Application shared RHI Device");
			if let Err(e) = self.init_device() {
				self.start_error = Some(e);
				event_loop.exit();
				return;
			}
		}

		self.is_resumed = true;
		self.init_pending_windows(event_loop);
	}

	fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
		self.is_resumed = false;
		if let Some(device) = &self.device {
			device.wait_idle();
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

		let device = match &self.device {
			Some(d) => d.as_ref(),
			None => return,
		};

		let mut should_destroy = false;

		if let Some(window) = self.windows.get_mut(handle) {
			match &event {
				WindowEvent::CloseRequested => {
					nimbus_log!("Close requested for window \"{}\"", window.title);
					window.handle_event(&event);
					if window.should_close {
						should_destroy = true;
					}
				}

				WindowEvent::RedrawRequested => {
					if let (Some(allocator), Some(cmd_manager), Some(uploader)) = (&self.allocator, &self.cmd_manager, &self.uploader) {
						if let Some(cb) = &mut self.on_pre_render {
							cb(device, cmd_manager.as_ref(), window);
						}
						if let Some(cb) = &mut self.on_pre_render_resources {
							cb(device, allocator.as_ref(), cmd_manager.as_ref(), uploader.as_ref(), window);
						}
						if let (Some(cb), Some(pipeline_manager)) = (&mut self.on_pre_render_rhi, &self.pipeline_manager) {
							let rhi = PreRenderRhi {
								device,
								allocator: allocator.as_ref(),
								pipeline_manager: pipeline_manager.as_ref(),
								cmd_manager: cmd_manager.as_ref(),
								uploader: uploader.as_ref(),
							};
							cb(&rhi, window);
						}
						let current_theme = self.theme.value();
						window.render_frame(device, allocator.as_ref(), uploader.as_ref(), &current_theme);
					}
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
			if !window.tree.task_queue.is_empty() || has_ime {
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
		if self.is_resumed {
			self.init_pending_windows(event_loop);
		}

		self.drop_closed_windows(event_loop);
		for window in self.windows.values_mut() {
			window.tick(Instant::now());
			if window.tree.wake_up(Instant::now()) || window.tree.needs_redraw || window.tree.needs_layout || window.check_size_changed() {
				window.request_redraw();
			}
		}
		let wake_at = self.windows.values().flat_map(|w| [w.tree.wake_at(), w.next_tick()]).flatten().min();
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
			winit_map: HashMap::new(),
			is_resumed: false,
			uploader: None,
			cmd_manager: None,
			pipeline_manager: None,
			allocator: None,
			device: None,
			start_error: None,
			pipeline_cache_dir: app.pipeline_cache_dir,
			pipeline_cache: None,
			vulkan: app.vulkan,
		}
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
