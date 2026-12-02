/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use nimbus_theme::{Monet, Theme, ThemeSubscription};
use slotmap::SlotMap;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use nimbus_except::*;
use nimbus_rhi::{Allocator, CommandManager, Device, PipelineManager, Uploader};
use nimbus_rhi_vk::VkDevice;

use crate::anim::{Animated, Easing};
use crate::id::WindowHandle;
use crate::task::{IntoTask, Task, TaskQueue};
use crate::window::Window;


pub type PreRenderCallback = Box<dyn FnMut(&dyn Device, &dyn CommandManager, &mut Window) + 'static>;


pub struct Application {
	pub theme: Theme,
	pub windows: SlotMap<WindowHandle, Window>,
	pub task_queue: TaskQueue,
	on_pre_render: Option<PreRenderCallback>,
	follow_system_theme: bool,
	theme_transition_duration: Duration,
}

impl Application {
	pub fn new(theme: Theme) -> Self {
		Self {
			theme,
			windows: SlotMap::with_key(),
			task_queue: TaskQueue::new(),
			on_pre_render: None,
			follow_system_theme: false,
			theme_transition_duration: Duration::from_millis(220),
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

	pub fn set_on_pre_render<F>(&mut self, callback: F)
	where
		F: FnMut(&dyn Device, &dyn CommandManager, &mut Window) + 'static,
	{
		self.on_pre_render = Some(Box::new(callback));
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
	pub fn run_android(self, android_app: winit::platform::android::activity::AndroidApp) -> Result<(), String> {
		use winit::platform::android::EventLoopBuilderExtAndroid;
		nimbus_platform::dialog::init_android(android_app.vm_as_ptr(), android_app.activity_as_ptr());
		let event_loop = EventLoop::builder()
			.with_android_app(android_app)
			.build()
			.map_err(|e| format!("Failed to create Android EventLoop: {e}"))?;
		self.run_with_event_loop(event_loop)
	}

	fn run_with_event_loop(self, event_loop: EventLoop<()>) -> Result<(), String> {
		event_loop.set_control_flow(ControlFlow::Poll);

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
			theme: Animated::new(self.theme),
			theme_anim_duration: self.theme_transition_duration,
			reduced_motion,
			_theme_sub: theme_sub,
			windows: self.windows,
			task_queue: self.task_queue,
			on_pre_render: self.on_pre_render,
			winit_map: HashMap::new(),
			device: None,
			allocator: None,
			pipeline_manager: None,
			cmd_manager: None,
			uploader: None,
		};

		event_loop
			.run_app(&mut runner)
			.map_err(|e| format!("Event loop exited with error: {e}"))?;

		Ok(())
	}
}


struct AppRunner {
	theme: Animated<Theme>,
	theme_anim_duration: Duration,
	reduced_motion: Arc<AtomicBool>,
	_theme_sub: Option<ThemeSubscription>,
	windows: SlotMap<WindowHandle, Window>,
	task_queue: TaskQueue,
	on_pre_render: Option<PreRenderCallback>,
	winit_map: HashMap<WindowId, WindowHandle>,
	uploader: Option<Arc<dyn Uploader>>,
	cmd_manager: Option<Arc<dyn CommandManager>>,
	pipeline_manager: Option<Arc<dyn PipelineManager>>,
	allocator: Option<Arc<dyn Allocator>>,
	device: Option<Arc<dyn Device>>,
}

impl Drop for AppRunner {
	fn drop(&mut self) {
		if let Some(device) = &self.device {
			device.wait_idle();
		}
		self.on_pre_render = None;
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

			let mut vk_device = VkDevice::new_with_options("Nimbus Application", 0, 1, 0, 0, true).expect("Failed to initialize RHI device");
			let allocator: Arc<dyn Allocator> = Arc::new(vk_device.create_allocator());
			let pipeline_manager: Arc<dyn PipelineManager> = Arc::new(vk_device.create_pipeline_manager());
			let cmd_manager: Arc<dyn CommandManager> =
				Arc::new(vk_device.create_command_manager().expect("Failed to create RHI command manager"));
			let uploader: Arc<dyn Uploader> = Arc::new(vk_device.create_uploader(allocator.clone(), cmd_manager.clone()));
			vk_device.init_descriptor_heap(allocator.as_ref());
			let device: Arc<dyn Device> = Arc::new(vk_device);

			self.device = Some(device);
			self.allocator = Some(allocator);
			self.pipeline_manager = Some(pipeline_manager);
			self.cmd_manager = Some(cmd_manager);
			self.uploader = Some(uploader);
		}

		let device = self.device.as_ref().unwrap().as_ref();
		let allocator = self.allocator.as_ref().unwrap().as_ref();
		let pipeline_manager = self.pipeline_manager.as_ref().unwrap().as_ref();
		let cmd_manager = self.cmd_manager.as_ref().unwrap().as_ref();

		for (handle, window) in self.windows.iter_mut() {
			if window.display.is_none() {
				match window.init_graphics(event_loop, device, allocator, pipeline_manager, cmd_manager) {
					Ok(winit_id) => {
						self.winit_map.insert(winit_id, handle);
					}
					Err(e) => {
						nimbus_error!("Failed to create window \"{}\": {}", window.title, e);
					}
				}
			}
		}
	}

	fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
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
					window.handle_event(&event, device);
					if window.should_close {
						should_destroy = true;
					}
				}

				WindowEvent::RedrawRequested => {
					if let (Some(allocator), Some(cmd_manager), Some(uploader)) = (&self.allocator, &self.cmd_manager, &self.uploader) {
						if let Some(cb) = &mut self.on_pre_render {
							cb(device, cmd_manager.as_ref(), window);
						}
						let current_theme = self.theme.value();
						window.render_frame(device, allocator.as_ref(), uploader.as_ref(), &current_theme);
					}
				}

				_ => {
					window.handle_event(&event, device);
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

	fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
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
						let mut next = *self.theme.target();
						f(&mut next);
						if next != *self.theme.target() {
							let instant = self.reduced_motion.load(Ordering::Relaxed)
								|| self.theme_anim_duration.is_zero();
							if instant {
								self.theme.snap_to(next);
							} else {
								self.theme.set_target(next, self.theme_anim_duration, Easing::EaseOut);
							}
							for window in self.windows.values_mut() {
								window.tree.needs_redraw = true;
							}
						}
					}
				}
			}
		}

		if self.theme.is_animating() {
			for window in self.windows.values_mut() {
				window.tree.needs_redraw = true;
			}
		}

		let mut closed_windows = Vec::new();
		let has_ime = nimbus_platform::ime::has_pending_ime_events();
		for (handle, window) in self.windows.iter_mut() {
			if !window.tree.task_queue.is_empty() || has_ime {
				window.process_tasks();
			}
			if window.should_close {
				closed_windows.push((handle, window.winit_id));
			} else if window.tree.needs_redraw || window.tree.needs_layout || window.check_size_changed() {
				window.request_redraw();
			}
		}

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
}
