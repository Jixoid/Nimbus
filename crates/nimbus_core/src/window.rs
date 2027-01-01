// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use nimbus_theme::Theme;
use winit::event::{ElementState, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{ResizeDirection, WindowId};

use nimbus_except::*;
use nimbus_math::{Color, Insets, Rect, Vec2, Vec4};
use nimbus_platform::insets::SystemInsets;
use nimbus_platform::{Display, DisplayOptions, WindowIcon, WindowStyle};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_rhi::{Allocator, Command, CommandManager, Device, PipelineManager, Uploader};

use crate::fling::{Fling, VelocityTracker};
use crate::preedit::{self, Preedit};
use crate::pen::{Pen, PenGesture, PenButtons, PenSample, PenTool};
use crate::anim::{Animated, Easing, Interpolate};
use crate::event::{ButtonState, Cursor, InputEvent, InputKind, MouseButton};
use crate::id::WindowHandle;
use crate::nav::GamepadInput;
use crate::task::{IntoTask, Task, TaskQueue};
use crate::shortcut::Modifiers;
use crate::text_touch::TextTools;
use crate::tree::UiTree;


const FRAMES_IN_FLIGHT: u32 = 2;
const DEFAULT_SHADOW_MARGIN: f32 = 16.0;

pub struct WindowBuilder {
	title: String,
	width: u32,
	height: u32,
	vsync: bool,
	style: WindowStyle,
	resizable: bool,
	maximized: bool,
	shadow_margin: f32,
	icon: Option<WindowIcon>,
	app_id: Option<String>,
	edge_to_edge: bool,
	transparent: bool,
}

impl WindowBuilder {
	pub fn new(title: impl Into<String>, width: u32, height: u32) -> Self {
		Self {
			title: title.into(),
			width,
			height,
			vsync: true,
			style: WindowStyle::Native,
			resizable: true,
			maximized: false,
			shadow_margin: DEFAULT_SHADOW_MARGIN,
			icon: None,
			app_id: None,
			edge_to_edge: false,
			transparent: false,
		}
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.title = title.into();
		self
	}

	pub fn size(mut self, width: u32, height: u32) -> Self {
		self.width = width;
		self.height = height;
		self
	}

	pub fn vsync(mut self, vsync: bool) -> Self {
		self.vsync = vsync;
		self
	}

	pub fn style(mut self, style: WindowStyle) -> Self {
		self.style = style;
		self
	}

	pub fn frameless(mut self) -> Self {
		self.style = WindowStyle::Frameless;
		self
	}

	pub fn resizable(mut self, resizable: bool) -> Self {
		self.resizable = resizable;
		self
	}

	/// Opens the window maximized; `size` is what it goes back to.
	pub fn maximized(mut self, maximized: bool) -> Self {
		self.maximized = maximized;
		self
	}

	pub fn shadow_margin(mut self, px: f32) -> Self {
		self.shadow_margin = px.max(0.0);
		self
	}

	pub fn icon(mut self, icon: WindowIcon) -> Self {
		self.icon = Some(icon);
		self
	}

	pub fn app_id(mut self, app_id: impl Into<String>) -> Self {
		self.app_id = Some(app_id.into());
		self
	}

	/// Lays the content out under the system bars and the keyboard of a phone too. The program keeps
	/// what matters clear of them with a `SafeArea` or [`Window::safe_insets`].
	pub fn edge_to_edge(mut self, edge_to_edge: bool) -> Self {
		self.edge_to_edge = edge_to_edge;
		self
	}

	/// Shows what is behind the window, such as the wallpaper behind a launcher, unless the page has a background color.
	/// On Android the theme of the activity and the format of its window have to allow it too.
	pub fn transparent(mut self, transparent: bool) -> Self {
		self.transparent = transparent;
		self
	}

	pub fn build(self) -> Window {
		let mut tree = UiTree::new();
		tree.set_clipboard(nimbus_platform::Clipboard::system());
		Window {
			handle: WindowHandle::default(),
			winit_id: None,
			title: self.title,
			width: self.width,
			height: self.height,
			vsync: self.vsync,
			style: self.style,
			resizable: self.resizable,
			maximized: self.maximized,
			shadow_margin: self.shadow_margin,
			icon: self.icon,
			app_id: self.app_id,
			edge_to_edge: self.edge_to_edge,
			transparent: self.transparent,
			content_protected: false,
			insets: SystemInsets::default(),
			dark_bar_icons: None,
			tree,
			display: None,
			canvas: None,
			cmd_buffers: Vec::new(),
			frame_index: 0,
			resize_pending: false,
			last_cursor: Vec2::ZERO,
			lone_cursor_moves: 0,
			last_cursor_icon: Cursor::Default,
			edge_resize_dir: None,
			last_csd_margin: 0.0,
			window_focused: true,
			focus_anim: Animated::new(1.0),
			last_ime_type: None,
			last_ime_snapshot: None,
			preedit: Preedit::default(),
			ime_caret: None,
			should_close: false,
			scale_override: None,
			touch: TouchGestureState::default(),
			pen: PenState::default(),
			text_tools: TextTools::default(),
			pending_app_tasks: Vec::new(),
			input_tap: None,
			on_back: None,
			back_enabled: false,
			on_close_request: None,
			back_gesture: BackGestureTracker::default(),
			cursor_captured: false,
			#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
			accessibility: None,
		}
	}
}

pub struct Window {
	pub(crate) handle: WindowHandle,
	pub(crate) winit_id: Option<WindowId>,
	pub title: String,
	pub width: u32,
	pub height: u32,
	pub vsync: bool,
	pub style: WindowStyle,
	pub resizable: bool,
	/// Whether it opens maximized.
	pub maximized: bool,
	pub shadow_margin: f32,
	pub icon: Option<WindowIcon>,
	pub app_id: Option<String>,
	pub(crate) edge_to_edge: bool,
	pub(crate) transparent: bool,
	content_protected: bool,
	pub(crate) insets: SystemInsets,
	pub(crate) dark_bar_icons: Option<bool>,
	pub tree: UiTree,
	pub(crate) display: Option<Display>,
	pub(crate) canvas: Option<Canvas2D>,
	pub(crate) cmd_buffers: Vec<Box<dyn Command>>,
	pub(crate) frame_index: usize,
	resize_pending: bool,
	pub(crate) last_cursor: Vec2<f32>,
	/// Without a touch in between.
	lone_cursor_moves: u8,
	pub(crate) last_cursor_icon: Cursor,
	pub(crate) edge_resize_dir: Option<ResizeDirection>,
	pub(crate) last_csd_margin: f32,
	pub(crate) window_focused: bool,
	pub(crate) focus_anim: Animated<f32>,
	pub(crate) last_ime_type: Option<nimbus_platform::ime::ImeInputType>,
	pub(crate) last_ime_snapshot: Option<(String, usize, usize)>,
	pub(crate) preedit: Preedit,
	/// The caret that the input method was told of.
	ime_caret: Option<Rect<f32>>,
	pub(crate) should_close: bool,
	pub(crate) scale_override: Option<f32>,
	pub(crate) touch: TouchGestureState,
	pub(crate) pen: PenState,
	pub(crate) text_tools: TextTools,
	pub(crate) pending_app_tasks: Vec<Task>,
	pub(crate) input_tap: Option<InputTap>,
	pub(crate) on_back: Option<BackCallback>,
	pub(crate) back_enabled: bool,
	pub(crate) on_close_request: Option<CloseRequestCallback>,
	pub(crate) back_gesture: BackGestureTracker,
	pub(crate) cursor_captured: bool,
	#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
	pub(crate) accessibility: Option<crate::accessibility::Accessibility>,
}

/// Decides whether a window that the user wants to close does so.
pub type CloseRequestCallback = Box<dyn FnMut(&mut UiTree) -> bool>;

/// Handles a system back navigation event after the widget tree declines it.
/// Return `true` if handled.
pub type BackCallback = Box<dyn FnMut(&mut UiTree, nimbus_platform::back::BackEvent) -> bool>;

/// Input as the system reports it, before any widget gets it.
pub enum RawInput<'a> {
	Window(&'a WindowEvent),
	Device(&'a winit::event::DeviceEvent),
}

/// Sees all input of a window first. What it returns `true` for does not reach the widgets.
pub type InputTap = Box<dyn FnMut(&mut Window, RawInput) -> bool>;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum TouchGesture {
	Undecided,
	Scrolling(crate::ObjectID),
	Pinching,
	DirectDrag,
	/// The finger rested on text, and now selects.
	Holding,
	/// It moves a handle of the selection.
	Handle,
	/// The system reads what the pen writes.
	Handwriting,
	/// A system predictive back gesture owns this touch stream.
	Back,
}

#[derive(Default)]
pub(crate) struct BackGestureTracker {
	pub active: bool,
	pub edge: nimbus_platform::back::BackEdge,
	pub start_x: Option<f32>,
	pub os_progress_active: bool,
	pub touch_progress_active: bool,
}

pub(crate) struct TouchGestureState {
	pub finger_id: Option<u64>,
	pub second_finger_id: Option<u64>,
	pub start_pos: Vec2<f32>,
	pub start_time: nimbus_except::Instant,
	pub last_pos: Vec2<f32>,
	pub second_last_pos: Vec2<f32>,
	pub last_time: nimbus_except::Instant,
	pub gesture: TouchGesture,
	/// Whether the finger already rested for long enough.
	pub was_held: bool,
	pub velocity: VelocityTracker,
	/// What moves on by itself, with `fling`.
	pub fling_target: Option<crate::ObjectID>,
	pub fling: Option<Fling>,
}

/// How long after the pen was seen last a finger is still taken for the palm of the hand.
const PALM_TIME: Duration = Duration::from_millis(500);

/// The finger id of the pen.
const PEN_ID: u64 = u64::MAX;

#[derive(Default)]
pub(crate) struct PenState {
	/// When it was on or near the screen last.
	pub seen: Option<nimbus_except::Instant>,
	/// Whether the tip is on the screen.
	pub is_touching: bool,
	/// Whether the tip acts as a finger.
	pub is_down: bool,
	/// Whether the button at its side is held.
	pub is_held: bool,
	/// Whether that button acts as the right mouse button.
	pub is_right: bool,
}

impl Default for TouchGestureState {
	fn default() -> Self {
		let now = nimbus_except::Instant::now();
		Self {
			finger_id: None,
			second_finger_id: None,
			start_pos: Vec2::ZERO,
			start_time: now,
			last_pos: Vec2::ZERO,
			second_last_pos: Vec2::ZERO,
			last_time: now,
			gesture: TouchGesture::Undecided,
			was_held: false,
			velocity: VelocityTracker::default(),
			fling_target: None,
			fling: None,
		}
	}
}

impl Window {
	pub fn new(title: impl Into<String>, width: u32, height: u32) -> Self {
		WindowBuilder::new(title, width, height).build()
	}

	pub fn builder(title: impl Into<String>, width: u32, height: u32) -> WindowBuilder {
		WindowBuilder::new(title, width, height)
	}

	pub fn start_drag(&self) {
		if let Some(display) = &self.display {
			display.drag_window();
		}
	}

	pub fn start_resize(&self, direction: ResizeDirection) {
		if let Some(display) = &self.display {
			display.drag_resize_window(direction);
		}
	}

	pub fn minimize(&self) {
		if let Some(display) = &self.display {
			display.set_minimized(true);
		}
	}

	pub fn set_maximized(&self, maximized: bool) {
		if let Some(display) = &self.display {
			display.set_maximized(maximized);
		}
	}

	pub fn toggle_maximize(&self) {
		if let Some(display) = &self.display {
			display.toggle_maximize();
		}
	}

	pub fn is_maximized(&self) -> bool {
		self.display.as_ref().is_some_and(|d| d.is_maximized())
	}

	pub fn is_fullscreen(&self) -> bool {
		self.display.as_ref().is_some_and(|d| d.is_fullscreen())
	}

	pub fn is_tiled(&self) -> bool {
		self.display.as_ref().is_some_and(|d| d.is_tiled())
	}

	pub fn is_focused(&self) -> bool {
		self.window_focused
	}

	pub fn set_style(&mut self, style: WindowStyle) {
		self.style = style;
		self.edge_resize_dir = None;
		if let Some(display) = &self.display {
			display.set_style(style);
			let inset = if style == WindowStyle::Frameless {
				self.shadow_margin.round() as u32
			} else {
				0
			};
			display.set_window_geometry_inset(inset);
		}
		self.tree.needs_layout = true;
		self.tree.needs_redraw = true;
		self.request_redraw();
		self.sync_cursor();
	}

	pub fn set_resizable(&mut self, resizable: bool) {
		self.resizable = resizable;
		if !resizable {
			self.edge_resize_dir = None;
		}
		if let Some(display) = &self.display {
			display.set_resizable(resizable);
		}
		self.sync_cursor();
	}

	pub fn handle(&self) -> WindowHandle {
		self.handle
	}

	pub fn winit_id(&self) -> Option<WindowId> {
		self.winit_id
	}


	pub fn tree(&self) -> &UiTree {
		&self.tree
	}

	pub fn tree_mut(&mut self) -> &mut UiTree {
		&mut self.tree
	}

	pub fn task_queue(&self) -> TaskQueue {
		self.tree.task_queue()
	}

	pub fn push_task<M, F: IntoTask<M>>(&self, task: F) {
		self.tree.push_task(task);
	}

	pub(crate) fn take_app_tasks(&mut self) -> Vec<Task> {
		std::mem::take(&mut self.pending_app_tasks)
	}

	pub fn process_tasks(&mut self) -> bool {
		let mut executed = false;
		for _ in 0..64 {
			let tasks = self.tree.task_queue.drain_all();
			if tasks.is_empty() {
				break;
			}
			for task in tasks {
				match task {
					Task::Plain(f) => {
						f();
						executed = true;
					}
					Task::Tree(f) => {
						f(&mut self.tree);
						self.tree.needs_redraw = true;
						executed = true;
					}
					Task::Window(f) => {
						f(self);
						self.tree.needs_redraw = true;
						executed = true;
					}
					other @ (Task::Theme(_) | Task::App(_)) => {
						self.pending_app_tasks.push(other);
					}
				}
			}
		}

		let ime_events = nimbus_platform::ime::drain_ime_events();
		let had_ime_events = !ime_events.is_empty();
		for ev in ime_events {
			use nimbus_platform::ime::{ImeEvent, PenGestureKind};
			if let ImeEvent::TextPanel(action) = ev {
				self.run_text_action(action);
				executed = true;
				continue;
			}
			if let ImeEvent::Paste = ev {
				let held = std::mem::replace(&mut self.tree.modifiers, Modifiers::only_command());
				self.tree.needs_redraw |= self.tree.dispatch_key(&InputEvent::Key { key_name: "v".into(), text: None, pressed: true });
				self.tree.modifiers = held;
				executed = true;
				continue;
			}
			let selects = matches!(ev, ImeEvent::Gesture { kind: PenGestureKind::Select, .. });
			let input = match ev {
				ImeEvent::Commit(text) => InputEvent::Key {
					key_name: "Ime".to_string(),
					text: Some(text),
					pressed: true,
				},
				ImeEvent::Key(key_name) => InputEvent::Key {
					key_name,
					text: None,
					pressed: true,
				},
				ImeEvent::Gesture { kind, area, by_word, text } => {
					let [left, top, right, bottom, left2, top2, right2, bottom2] = area.map(|v| v / self.scale_factor());
					InputEvent::PenGesture(PenGesture {
						kind,
						from: Rect::new(left, top, right - left, bottom - top),
						to: Rect::new(left2, top2, right2 - left2, bottom2 - top2),
						by_word,
						text,
					})
				}
				ImeEvent::TextPanel(_) | ImeEvent::Paste => continue,
				ImeEvent::SetSelection { start, end } => InputEvent::ImeSetSelection {
					start_utf16: start,
					end_utf16: end,
				},
			};
			if self.tree.dispatch_key(&input) {
				self.tree.needs_redraw = true;
			}
			if selects {
				self.show_text_tools(self.tree.focused_node, None, false, true);
			} else {
				self.text_tools.hide();
			}
			executed = true;
		}
		if had_ime_events {
			self.sync_ime(false);
		}

		executed
	}


	pub fn request_redraw(&self) {
		if let Some(display) = &self.display {
			display.request_redraw();
		}
	}

	pub fn set_title(&mut self, title: &str) {
		self.title = title.to_string();
		if let Some(display) = &self.display {
			display.set_title(title);
		}
	}

	pub fn set_icon(&mut self, icon: Option<WindowIcon>) {
		self.icon = icon;
		if let Some(display) = &self.display {
			display.set_window_icon(self.icon.as_ref());
		}
	}

	/// Keeps what the window shows out of screenshots, recordings and shared screens, for content such as passwords. It may change
	/// at any time. For Android, Windows and macOS; other systems have nothing like it.
	pub fn set_content_protected(&mut self, protected: bool) {
		if self.content_protected != protected {
			self.content_protected = protected;
			if let Some(display) = &self.display {
				display.set_content_protected(protected);
			}
		}
	}

	pub fn is_content_protected(&self) -> bool {
		self.content_protected
	}

	/// For content that reads the keyboard and mouse itself, such as a game that runs in a viewport.
	pub fn set_input_tap(&mut self, tap: Option<InputTap>) {
		self.input_tap = tap;
	}

	/// Runs when the user closes the window, such as with its title bar. The window stays open if `callback` returns `false`,
	/// which then may ask what to do and [`close`](Self::close) it later.
	pub fn set_on_close_request<F: FnMut(&mut UiTree) -> bool + 'static>(&mut self, callback: F) {
		self.on_close_request = Some(Box::new(callback));
	}

	pub fn set_on_back<F: FnMut(&mut UiTree, nimbus_platform::back::BackEvent) -> bool + 'static>(&mut self, callback: F) {
		self.on_back = Some(Box::new(callback));
		self.back_enabled = true;
	}

	pub fn clear_on_back(&mut self) {
		self.on_back = None;
		self.back_enabled = false;
	}

	pub fn set_back_enabled(&mut self, enabled: bool) {
		self.back_enabled = enabled;
	}

	pub fn wants_back(&self) -> bool {
		self.tree.wants_back() || (self.back_enabled && self.on_back.is_some())
	}

	/// Whether something changed. The `gamepad` feature calls it for the window that has the focus of the system.
	pub fn dispatch_gamepad(&mut self, input: GamepadInput) -> bool {
		self.text_tools.hide();
		let is_used = self.tree.dispatch_gamepad(input)
			|| (input == GamepadInput::Back && self.wants_back() && self.dispatch_back(nimbus_platform::back::BackEvent::Committed));
		self.sync_cursor();
		is_used
	}

	fn dispatch_back_to_targets(&mut self, event: nimbus_platform::back::BackEvent) -> bool {
		if self.tree.dispatch_back(event) {
			return true;
		}
		if let Some(mut cb) = self.on_back.take() {
			let handled = cb(&mut self.tree, event);
			self.on_back = Some(cb);
			if handled {
				self.tree.needs_redraw = true;
			}
			return handled;
		}
		false
	}

	pub fn dispatch_back(&mut self, event: nimbus_platform::back::BackEvent) -> bool {
		use nimbus_platform::back::BackEvent;
		match event {
			BackEvent::Started { progress, edge, .. } => {
				self.back_gesture = BackGestureTracker {
					active: true,
					edge,
					start_x: self.touch.finger_id.map(|_| self.touch.last_pos.x),
					os_progress_active: progress > 0.001,
					touch_progress_active: false,
				};
				if let TouchGesture::Scrolling(target) = self.touch.gesture {
					self.tree.dispatch_touch_scroll_end(target);
				} else if self.touch.gesture == TouchGesture::Handle {
					self.drop_handle();
				}
				self.tree.cancel_pressed();
				self.touch.fling_target = None;
				if self.touch.finger_id.is_some() {
					self.touch.gesture = TouchGesture::Back;
				}
				self.dispatch_back_to_targets(event)
			}
			BackEvent::Progressed { progress, .. } => {
				if progress > 0.001 {
					self.back_gesture.os_progress_active = true;
					self.dispatch_back_to_targets(event)
				} else if self.back_gesture.touch_progress_active && !self.back_gesture.os_progress_active {
					// On Android 15/16+ NativeActivity, BackProgressAnimator can emit stale p=0.0
					// ticks while local touch progress is driving the transition.
					true
				} else {
					self.dispatch_back_to_targets(event)
				}
			}
			BackEvent::Committed | BackEvent::Cancelled => {
				self.back_gesture = BackGestureTracker::default();
				if self.touch.gesture == TouchGesture::Back {
					self.touch.finger_id = None;
					self.touch.gesture = TouchGesture::Undecided;
				}
				self.dispatch_back_to_targets(event)
			}
		}
	}

	pub(crate) fn tap_input(&mut self, input: RawInput) -> bool {
		let Some(mut tap) = self.input_tap.take() else { return false };
		let taken = tap(self, input);
		self.input_tap = Some(tap);
		taken
	}

	pub fn is_cursor_captured(&self) -> bool {
		self.cursor_captured
	}

	/// Hides the cursor and keeps it in place; its motion still arrives as [`RawInput::Device`].
	pub fn set_cursor_captured(&mut self, captured: bool) {
		use winit::window::CursorGrabMode;
		let Some(display) = &self.display else { return };
		let window = display.window();
		if captured {
			let locked = window.set_cursor_grab(CursorGrabMode::Locked);
			if let Err(e) = locked.or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined)) {
				nimbus_warn!("Cannot capture the cursor: {e}");
			}
		} else {
			let _ = window.set_cursor_grab(CursorGrabMode::None);
		}
		window.set_cursor_visible(!captured);
		self.cursor_captured = captured;
	}

	/// Closes the window as the user does: [`set_on_close_request`](Self::set_on_close_request) may keep it open.
	pub fn request_close(&mut self) {
		self.should_close |= self.on_close_request.as_mut().is_none_or(|ask| ask(&mut self.tree));
	}

	/// Closes the window without asking.
	pub fn close(&mut self) {
		self.should_close = true;
	}

	pub fn is_open(&self) -> bool {
		self.display.is_some() && !self.should_close
	}

	pub(crate) fn check_size_changed(&self) -> bool {
		if let Some(display) = &self.display {
			let inner_sz = display.window().inner_size();
			inner_sz.width > 0 && inner_sz.height > 0 && (inner_sz.width != display.width() || inner_sz.height != display.height())
		} else {
			false
		}
	}

	pub fn width(&self) -> u32 {
		self.display.as_ref().map(|d| d.width()).unwrap_or(self.width)
	}

	pub fn height(&self) -> u32 {
		self.display.as_ref().map(|d| d.height()).unwrap_or(self.height)
	}

	pub fn scale_factor(&self) -> f32 {
		self
			.scale_override
			.unwrap_or_else(|| self.display.as_ref().map(|d| d.scale_factor() as f32).unwrap_or(1.0))
			.max(0.5)
	}

	pub fn set_scale_override(&mut self, scale: Option<f32>) {
		self.scale_override = scale.map(|s| s.clamp(0.5, 4.0));
		let effective = self.scale_factor();
		if let Some(canvas) = &mut self.canvas {
			canvas.set_scale_factor(effective);
		}
		if let Some(display) = &self.display {
			display.request_redraw();
			self.relayout();
		}
	}

	pub fn set_edge_to_edge(&mut self, edge_to_edge: bool) {
		if self.edge_to_edge != edge_to_edge {
			self.edge_to_edge = edge_to_edge;
			self.relayout();
			self.request_redraw();
		}
	}

	/// What the system bars, the camera cutout and the keyboard cover, in logical pixels. Zero on desktops.
	pub fn safe_insets(&self) -> Insets {
		self.insets.total().scaled(1.0 / self.scale_factor())
	}

	pub(crate) fn set_system_insets(&mut self, insets: SystemInsets) {
		if self.insets == insets {
			return;
		}
		let keyboard_grew = insets.keyboard > self.insets.keyboard;
		self.insets = insets;
		self.relayout();
		if keyboard_grew && let Some(focused) = self.tree.focused_node {
			self.tree.reveal(focused);
			self.tree.needs_layout = true;
		}
		self.request_redraw();
	}

	fn relayout(&mut self) {
		let logical = Self::logical_size(self.width(), self.height(), self.scale_factor());
		let window = Self::window_rect(logical, self.active_csd_margin());
		let scale = self.scale_factor();
		self.tree.set_window_corners(self.insets.corners.map(|r| r / scale));
		self.tree.layout_in_window(window, self.safe_insets(), self.edge_to_edge);
		self.tree.needs_layout = false;
		self.tree.needs_redraw = true;
	}

	fn logical_size(phys_w: u32, phys_h: u32, scale: f32) -> Vec2<f32> {
		let s = scale.max(0.5);
		Vec2::new(phys_w as f32 / s, phys_h as f32 / s)
	}

	fn compute_csd_margin(style: WindowStyle, shadow_margin: f32, display: Option<&Display>) -> f32 {
		#[cfg(target_os = "linux")]
		{
			if style == WindowStyle::Frameless && !display.is_some_and(|d| d.is_maximized() || d.is_fullscreen() || d.is_tiled()) {
				shadow_margin
			} else {
				0.0
			}
		}
		#[cfg(not(target_os = "linux"))]
		{
			// Windows (DWM) and macOS (AppKit) provide native drop shadows and snapping without transparent margins.
			let _ = (style, shadow_margin, display);
			0.0
		}
	}

	fn active_csd_margin(&self) -> f32 {
		Self::compute_csd_margin(self.style, self.shadow_margin, self.display.as_ref())
	}

	/// The window without the margin that holds its shadow.
	fn window_rect(logical: Vec2<f32>, csd_margin: f32) -> Rect<f32> {
		Insets::new(csd_margin, csd_margin, csd_margin, csd_margin).shrink(Rect::new(0.0, 0.0, logical.x, logical.y))
	}

	fn allocate_commands(cmd_manager: &dyn CommandManager) -> Result<Vec<Box<dyn Command>>, String> {
		(0..FRAMES_IN_FLIGHT)
			.map(|_| cmd_manager.allocate_graphics_command())
			.collect::<Result<_, _>>()
			.map_err(|e| format!("Failed to allocate command buffer: {e}"))
	}

	/// Lets go of everything from a lost device, and keeps the window itself.
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn release_graphics(&mut self) {
		self.canvas = None;
		self.cmd_buffers.clear();
		if let Some(display) = &mut self.display {
			display.release();
		}
	}

	/// Draws with another device after [`release_graphics`](Self::release_graphics).
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn restore_graphics(
		&mut self,
		device: &dyn Device,
		allocator: &dyn Allocator,
		pipeline_manager: &dyn PipelineManager,
		cmd_manager: &dyn CommandManager,
	) -> Result<(), String> {
		let Some(display) = &mut self.display else { return Ok(()) };
		display.restore(device)?;
		let scale = self.scale_override.unwrap_or(display.scale_factor() as f32).max(0.5);
		let mut canvas = Canvas2D::new(device, allocator, pipeline_manager, display.color_format());
		canvas.set_scale_factor(scale);
		self.canvas = Some(canvas);
		self.cmd_buffers = Self::allocate_commands(cmd_manager)?;
		self.frame_index = 0;
		self.relayout();
		self.request_redraw();
		Ok(())
	}

	pub(crate) fn init_graphics(
		&mut self,
		event_loop: &ActiveEventLoop,
		device: &dyn Device,
		allocator: &dyn Allocator,
		pipeline_manager: &dyn PipelineManager,
		cmd_manager: &dyn CommandManager,
		_waker: Option<Arc<dyn Fn() + Send + Sync>>,
	) -> Result<WindowId, String> {
		let display = Display::new_with_options(
			event_loop,
			device,
			DisplayOptions {
				title: &self.title,
				width: self.width,
				height: self.height,
				vsync: self.vsync,
				style: self.style,
				resizable: self.resizable,
				maximized: self.maximized,
				// A screen reader has to hear of the window before it is shown.
				visible: !cfg!(all(feature = "accessibility", any(target_os = "linux", target_os = "windows"))),
				icon: self.icon.as_ref(),
				app_id: self.app_id.as_deref(),
			},
		)?;
		if self.style == WindowStyle::Frameless {
			display.set_window_geometry_inset(self.shadow_margin.round() as u32);
		}

		#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
		if let Some(waker) = _waker {
			self.accessibility = Some(crate::accessibility::Accessibility::new(event_loop, display.window(), waker));
			display.window().set_visible(true);
		}

		let winit_id = display.window().id();
		let scale = self.scale_override.unwrap_or(display.scale_factor() as f32).max(0.5);
		let mut canvas = Canvas2D::new(device, allocator, pipeline_manager, display.color_format());
		canvas.set_scale_factor(scale);
		let cmd_buffers = Self::allocate_commands(cmd_manager)?;

		self.winit_id = Some(winit_id);
		if self.content_protected {
			display.set_content_protected(true);
		}
		self.display = Some(display);
		self.canvas = Some(canvas);
		self.cmd_buffers = cmd_buffers;
		self.frame_index = 0;
		self.insets = nimbus_platform::insets::system_insets();
		self.relayout();

		nimbus_log!("Window graphics initialized successfully!");

		Ok(winit_id)
	}

	fn resize_direction_at(&self, pos: Vec2<f32>) -> Option<ResizeDirection> {
		if self.style != WindowStyle::Frameless || !self.resizable || self.is_maximized() || self.is_fullscreen() {
			return None;
		}
		let m = self.active_csd_margin();
		let edge = if m > 0.0 {
			// Wayland CSD: strictly in the outer shadow margin — never overlapping the inner content rect
			m
		} else if cfg!(target_os = "windows") {
			// Windows DWM frameless: no transparent margin, use a slim 5px edge band for 8-way resize
			5.0
		} else {
			return None;
		};
		let display = self.display.as_ref()?;
		let logical = Self::logical_size(display.width(), display.height(), self.scale_factor());

		let left = pos.x < edge;
		let right = pos.x >= logical.x - edge;
		let top = pos.y < edge;
		let bottom = pos.y >= logical.y - edge;

		match (left, right, top, bottom) {
			(true, _, true, _) => Some(ResizeDirection::NorthWest),
			(_, true, true, _) => Some(ResizeDirection::NorthEast),
			(true, _, _, true) => Some(ResizeDirection::SouthWest),
			(_, true, _, true) => Some(ResizeDirection::SouthEast),
			(true, _, _, _) => Some(ResizeDirection::West),
			(_, true, _, _) => Some(ResizeDirection::East),
			(_, _, true, _) => Some(ResizeDirection::North),
			(_, _, _, true) => Some(ResizeDirection::South),
			_ => None,
		}
	}

	fn resize_cursor(dir: ResizeDirection) -> Cursor {
		match dir {
			ResizeDirection::NorthWest | ResizeDirection::SouthEast => Cursor::NwseResize,
			ResizeDirection::NorthEast | ResizeDirection::SouthWest => Cursor::NeswResize,
			ResizeDirection::East | ResizeDirection::West => Cursor::EwResize,
			ResizeDirection::North | ResizeDirection::South => Cursor::NsResize,
		}
	}

	fn sync_cursor(&mut self) {
		let next = self
			.edge_resize_dir
			.map(Self::resize_cursor)
			.unwrap_or_else(|| self.tree.active_cursor());
		if next != self.last_cursor_icon {
			self.last_cursor_icon = next;
			if let Some(display) = &self.display {
				display.set_cursor_icon(next.to_winit());
			}
		}
	}

	/// Shows or hides the keyboard of a phone for the widget that has the focus now. Needed after everything that may move the focus.
	pub(crate) fn follow_focus(&mut self, force_show: bool) {
		// The keyboard would move the text away under the finger.
		if !matches!(self.touch.gesture, TouchGesture::Holding | TouchGesture::Handle) {
			self.sync_ime(force_show);
		}
	}

	fn sync_ime(&mut self, force_show: bool) {
		let state = self.tree.focused_ime_state();
		let next_type = state.as_ref().map(|s| s.input_type);
		if let Some(s) = &state {
			let snap = (s.text.clone(), s.sel_start, s.sel_end);
			if self.last_ime_snapshot.as_ref() != Some(&snap) {
				if let Some(display) = &self.display {
					display.update_ime_state(&snap.0, snap.1, snap.2);
				}
				self.last_ime_snapshot = Some(snap);
			}
		} else {
			self.last_ime_snapshot = None;
		}
		if next_type.is_none() && self.preedit.set("", None) {
			self.tree.needs_redraw = true;
		}
		if next_type != self.last_ime_type || (next_type.is_some() && force_show) {
			self.last_ime_type = next_type;
			if let Some(display) = &self.display {
				display.set_ime_mode(next_type);
			}
		}
	}

	pub(crate) fn handle_event(&mut self, event: &WindowEvent) -> bool {
		let mut redraw_needed = false;
		let mut retrigger_ime = false;
		if self.tap_input(RawInput::Window(event)) {
			return false;
		}

		match event {
			WindowEvent::CloseRequested => self.request_close(),

			WindowEvent::ModifiersChanged(modifiers) => {
				let state = modifiers.state();
				self.tree.modifiers = Modifiers {
					ctrl: state.control_key(),
					shift: state.shift_key(),
					alt: state.alt_key(),
					super_key: state.super_key(),
				};
			}

			WindowEvent::Focused(focused) => {
				if !*focused {
					self.tree.modifiers = Modifiers::default();
				}
				if self.window_focused != *focused {
					self.window_focused = *focused;
					self
						.focus_anim
						.set_target(if *focused { 1.0 } else { 0.0 }, Duration::from_millis(180), Easing::EaseOut);
					self.tree.needs_redraw = true;
					redraw_needed = true;
				}
			}

			// The next frame resizes the swapchain, so that many sizes at once cost only one.
			WindowEvent::Resized(size) => {
				if size.width > 0 && size.height > 0 && self.display.is_some() {
					self.resize_pending = true;
					self.tree.needs_redraw = true;
					// Windows does not get to `about_to_wait` while an edge is dragged.
					self.request_redraw();
					redraw_needed = true;
				}
			}

			WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
				if let Some(display) = &mut self.display {
					display.update_scale_factor(*scale_factor);
					let scale = self.scale_override.unwrap_or(*scale_factor as f32).max(0.5);
					if let Some(canvas) = &mut self.canvas {
						canvas.set_scale_factor(scale);
					}
					self.relayout();
					redraw_needed = true;
				}
			}

			WindowEvent::CursorMoved { position, .. } => {
				let scale = self.scale_factor();
				let pos = Vec2::new(position.x as f32 / scale, position.y as f32 / scale);
				self.last_cursor = pos;
				self.tree.without_pen(false);
				// X11 also moves the cursor to a finger, right before each of its events.
				self.lone_cursor_moves = self.lone_cursor_moves.saturating_add(1);
				if self.lone_cursor_moves > 1 && self.touch.finger_id.is_none() {
					self.tree.set_input_kind(InputKind::Mouse);
				}
				self.edge_resize_dir = self.resize_direction_at(pos);
				if self.tree.dispatch_pointer_move(pos) {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::MouseInput { state, button, .. } => {
				self.tree.without_pen(false);
				self.tree.set_input_kind(InputKind::Mouse);
				self.text_tools.hide();
				if *button == WinitMouseButton::Left
					&& *state == ElementState::Pressed
					&& let Some(dir) = self.resize_direction_at(self.last_cursor)
				{
					self.start_resize(dir);
					return false;
				}

				let btn = match button {
					WinitMouseButton::Left => MouseButton::Left,
					WinitMouseButton::Right => MouseButton::Right,
					WinitMouseButton::Middle => MouseButton::Middle,
					WinitMouseButton::Back => MouseButton::Back,
					WinitMouseButton::Forward => MouseButton::Forward,
					WinitMouseButton::Other(_) => return false, // MouseButton::Other(*c),
				};
				let btn_state = match state {
					ElementState::Pressed => {
						retrigger_ime = true;
						ButtonState::Pressed
					}
					ElementState::Released => ButtonState::Released,
				};

				if self.tree.dispatch_pointer_button(btn, btn_state, self.last_cursor)
					|| (btn == MouseButton::Back
						&& btn_state == ButtonState::Pressed
						&& self.wants_back()
						&& self.dispatch_back(nimbus_platform::back::BackEvent::Committed))
				{
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::MouseWheel { delta, .. } => {
				self.tree.without_pen(false);
				self.tree.set_input_kind(InputKind::Mouse);
				let scale = self.scale_factor();
				let scroll_delta = match delta {
					MouseScrollDelta::LineDelta(x, y) => Vec2::new(*x * 32.0, *y * 32.0),
					MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32 / scale, p.y as f32 / scale),
				};

				if self.tree.dispatch_pointer_scroll(self.last_cursor, scroll_delta) {
					redraw_needed = true;
				}
			}

			WindowEvent::KeyboardInput { event, .. } => {
				use winit::keyboard::Key;
				let key_name = match &event.logical_key {
					Key::Named(named) => format!("{:?}", named),
					Key::Character(s) => s.as_str().to_string(),
					Key::Unidentified(_) => "Unidentified".to_string(),
					Key::Dead(c) => format!("Dead({:?})", c),
				};

				let text = event.text.as_ref().map(|s| s.as_str().to_string());
				let pressed = event.state == ElementState::Pressed;

				let input_event = InputEvent::Key { key_name, text, pressed };
				self.text_tools.hide();

				if self.tree.dispatch_key(&input_event) {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::Ime(winit::event::Ime::Preedit(text, marked)) => {
				redraw_needed |= self.preedit.set(text, *marked);
			}

			WindowEvent::Ime(winit::event::Ime::Disabled) => {
				redraw_needed |= self.preedit.set("", None);
			}

			WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
				self.preedit.set("", None);
				let input_event = InputEvent::Key {
					key_name: "Ime".to_string(),
					text: Some(text.clone()),
					pressed: true,
				};

				if self.tree.dispatch_key(&input_event) {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::HoveredFile(path) => {
				if self.tree.dispatch_os_file_hover(path.clone(), self.last_cursor) {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::DroppedFile(path) => {
				if self.tree.dispatch_os_file_drop(path.clone(), self.last_cursor) {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::HoveredFileCancelled => {
				if self.tree.dispatch_os_file_cancel() {
					redraw_needed = true;
				}
				self.sync_cursor();
			}

			WindowEvent::Touch(touch) => {
				let (redraw, ended) = self.handle_touch(touch);
				redraw_needed |= redraw;
				retrigger_ime |= ended;
			}

			WindowEvent::PinchGesture { delta, .. } => {
				let scale_delta = (1.0 + *delta as f32).clamp(0.5, 2.0);
				if self.tree.dispatch_touch_pinch(self.last_cursor, scale_delta, 0.0, Vec2::ZERO) {
					redraw_needed = true;
				}
			}

			WindowEvent::Pen(pen) => {
				let (redraw, ended) = self.handle_pen(pen);
				if !self.pen.is_down {
					self.tree.set_input_kind(InputKind::Pen);
				}
				redraw_needed |= redraw;
				retrigger_ime |= ended;
				self.sync_cursor();
			}

			_ => {}
		}

		if self.process_tasks() {
			redraw_needed = true;
		}
		self.follow_focus(retrigger_ime);

		if redraw_needed || self.tree.needs_redraw || self.tree.wants_layout() {
			self.request_redraw();
		}

		redraw_needed
	}

	fn handle_touch(&mut self, touch: &winit::event::Touch) -> (bool, bool) {
		self.lone_cursor_moves = 0;
		let is_palm = self.pen.is_down || self.pen.seen.is_some_and(|seen| seen.elapsed() < PALM_TIME);
		if is_palm && self.touch.finger_id != Some(touch.id) {
			return (false, false);
		}
		let released = self.pen.is_right && self.release_pen_button();
		self.tree.without_pen(true);
		let (redraw, ended) = self.handle_contact(touch);
		if self.touch.finger_id.is_none() {
			self.tree.set_input_kind(InputKind::Touch);
		}
		(redraw | released, ended)
	}

	fn start_handwriting(&mut self) -> bool {
		let Some(id) = self.tree.take_handwriting() else { return false };
		let Some(state) = self.tree.focused_ime_state() else { return false };
		// The keyboard itself stays away.
		self.last_ime_type = Some(state.input_type);
		self.sync_ime(false);
		let (bounds, scale) = (self.tree.bounds(id), self.scale_factor());
		let area = [bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y].map(|v| (v * scale).round() as i32);
		nimbus_platform::ime::start_handwriting(state.input_type, area);
		true
	}

	fn release_pen_button(&mut self) -> bool {
		(self.pen.is_right, self.pen.is_held) = (false, false);
		self.tree.dispatch_pointer_button(MouseButton::Right, ButtonState::Released, self.last_cursor)
	}

	/// The tip acts as a finger, a pen that hovers as a mouse, and the button at its side as the right mouse button.
	fn handle_pen(&mut self, pen: &winit::event::Pen) -> (bool, bool) {
		use winit::event::{PenPhase, TouchPhase};
		let Some(last) = pen.samples.last() else { return (false, false) };
		let scale = self.scale_factor();
		let samples: Rc<[PenSample]> = pen.samples.iter().map(|sample| PenSample::new(sample, scale)).collect();
		let now = samples[samples.len() - 1];
		self.pen.seen = Some(nimbus_except::Instant::now());
		if pen.phase == PenPhase::Started && self.touch.finger_id.take().is_some() {
			self.touch.gesture = TouchGesture::Undecided;
			self.tree.cancel_pressed();
		}
		self.pen.is_touching = match pen.phase {
			PenPhase::Started | PenPhase::Moved => true,
			PenPhase::Buttons => self.pen.is_touching,
			_ => false,
		};
		self.tree.has_pen = true;
		self.tree.pen = Some(Pen {
			is_touching: self.pen.is_touching,
			tool: if pen.is_eraser { PenTool::Eraser } else { PenTool::Pen },
			pressure: now.pressure,
			tilt: now.tilt,
			distance: last.distance,
			buttons: PenButtons { primary: pen.buttons.primary, secondary: pen.buttons.secondary },
		});
		self.tree.samples = samples;
		(self.tree.is_touch, self.tree.pressure) = (self.pen.is_down, Some(now.pressure));

		let mut redraw = false;
		// `Left` also comes right before the tip touches the screen, and the button is still held then.
		let is_held = pen.buttons.primary && pen.phase != PenPhase::Cancelled;
		if is_held != std::mem::replace(&mut self.pen.is_held, is_held) && !self.pen.is_down && self.pen.is_right != is_held {
			self.pen.is_right = is_held;
			self.last_cursor = now.position;
			redraw |= self.tree.dispatch_pointer_move(now.position);
			let state = if is_held { ButtonState::Pressed } else { ButtonState::Released };
			redraw |= self.tree.dispatch_pointer_button(MouseButton::Right, state, now.position);
		}

		self.pen.is_down |= pen.phase == PenPhase::Started && !self.pen.is_right;
		let phase = match pen.phase {
			PenPhase::Left if !self.pen.is_down && !self.pen.is_right => {
				redraw |= self.tree.dispatch_pointer_move(Vec2::new(-1.0, -1.0));
				self.tree.without_pen(false);
				return (redraw, false);
			}
			PenPhase::Buttons | PenPhase::Left => return (redraw, false),
			_ if !self.pen.is_down => {
				self.last_cursor = now.position;
				return (redraw | self.tree.dispatch_pointer_move(now.position), false);
			}
			PenPhase::Started => TouchPhase::Started,
			PenPhase::Moved | PenPhase::Hovered => TouchPhase::Moved,
			PenPhase::Ended => TouchPhase::Ended,
			PenPhase::Cancelled => TouchPhase::Cancelled,
		};
		self.tree.is_touch = true;
		let force = Some(winit::event::Force::Normalized(f64::from(last.pressure)));
		let contact = winit::event::Touch { device_id: pen.device_id, phase, location: last.location, force, id: PEN_ID };
		let (moved, ended) = self.handle_contact(&contact);
		self.pen.is_down = !matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
		(redraw | moved, ended)
	}

	/// Whether to draw again, and whether a tap ended, which shows the keyboard again.
	fn handle_contact(&mut self, touch: &winit::event::Touch) -> (bool, bool) {
		let (mut redraw_needed, mut retrigger_ime) = (false, false);
		use winit::event::TouchPhase;
		let scale = self.scale_factor();
		let pos = Vec2::new(touch.location.x as f32 / scale, touch.location.y as f32 / scale);
		let now = nimbus_except::Instant::now();
		self.last_cursor = pos;
		if self.touch.finger_id.is_none_or(|id| id == touch.id) {
			self.tree.pressure = touch.force.map(|force| force.normalized().clamp(0.0, 1.0) as f32);
		}
		match touch.phase {
			TouchPhase::Started => {
				if self.back_gesture.active {
					return (false, false);
				}
				if self.touch.fling_target.take().is_none() {
					self.touch.fling = None;
				}
				if self.touch.finger_id.is_none() {
					self.touch.start_time = now;
					self.touch.finger_id = Some(touch.id);
					self.touch.start_pos = pos;
					self.touch.last_pos = pos;
					self.touch.last_time = now;
					self.touch.gesture = TouchGesture::Undecided;
					self.touch.velocity.clear();
					self.touch.velocity.add(now, pos);
					self.touch.was_held = false;
					if self.grab_handle(pos) {
						self.touch.gesture = TouchGesture::Handle;
						self.tree.needs_redraw = true;
						return (true, false);
					}
				} else if self.touch.finger_id != Some(touch.id) && self.touch.second_finger_id.is_none() && touch.id != PEN_ID {
					self.touch.second_finger_id = Some(touch.id);
					self.touch.second_last_pos = pos;
					self.touch.gesture = TouchGesture::Pinching;
					self.tree.cancel_pressed();
					return (true, false);
				}
				if self.tree.dispatch_pointer_move(pos) {
					redraw_needed = true;
				}
				if self.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, pos) {
					redraw_needed = true;
				}
			}
			TouchPhase::Moved => {
				if self.back_gesture.active {
					if self.touch.finger_id == Some(touch.id) {
						self.touch.gesture = TouchGesture::Back;
						self.touch.last_pos = pos;
						self.touch.last_time = now;
						if !self.back_gesture.os_progress_active {
							let start_x = *self.back_gesture.start_x.get_or_insert(pos.x);
							let dx = match self.back_gesture.edge {
								nimbus_platform::back::BackEdge::Left => (pos.x - start_x).max(0.0),
								nimbus_platform::back::BackEdge::Right => (start_x - pos.x).max(0.0),
							};
							let max_dist = (self.width as f32 / scale).clamp(1.0, 400.0);
							let t = (dx / max_dist).clamp(0.0, 1.0);
							let progress = 1.0 - (1.0 - t) * (1.0 - t);
							self.back_gesture.touch_progress_active = true;
							let ev = nimbus_platform::back::BackEvent::Progressed {
								progress,
								y: pos.y,
								edge: self.back_gesture.edge,
							};
							if self.dispatch_back_to_targets(ev) {
								redraw_needed = true;
							}
						}
					}
					return (redraw_needed, false);
				}
				if self.touch.gesture == TouchGesture::Pinching
					&& (self.touch.finger_id == Some(touch.id) || self.touch.second_finger_id == Some(touch.id))
				{
					let p1 = self.touch.last_pos;
					let p2 = self.touch.second_last_pos;
					if self.touch.finger_id == Some(touch.id) {
						self.touch.last_pos = pos;
					} else {
						self.touch.second_last_pos = pos;
					}
					let q1 = self.touch.last_pos;
					let q2 = self.touch.second_last_pos;
					let prev_dist = p1.dist(&p2);
					let new_dist = q1.dist(&q2);
					let prev_center = (p1 + p2) * 0.5;
					let new_center = (q1 + q2) * 0.5;
					if prev_dist > 8.0 && new_dist > 8.0 {
						let scale_delta = (new_dist / prev_dist).clamp(0.5, 2.0);
						let pan_delta = new_center - prev_center;
						let (before, after) = (p2 - p1, q2 - q1);
						let cross = before.x * after.y - before.y * after.x;
						let rotation_delta = cross.atan2(before.x * after.x + before.y * after.y);
						if self.tree.dispatch_touch_pinch(new_center, scale_delta, rotation_delta, pan_delta) {
							redraw_needed = true;
						}
					}
					return (redraw_needed, false);
				}
				if self.touch.finger_id == Some(touch.id) {
					let delta = pos - self.touch.last_pos;
					self.touch.velocity.add(now, pos);
					self.touch.last_pos = pos;
					self.touch.last_time = now;

					match self.touch.gesture {
						TouchGesture::Scrolling(target) => {
							if self.tree.dispatch_touch_scroll_to(target, delta) {
								redraw_needed = true;
							}
						}
						TouchGesture::Handwriting | TouchGesture::Back | TouchGesture::Pinching => {}
						TouchGesture::Handle => redraw_needed |= self.drag_handle(pos),
						TouchGesture::DirectDrag | TouchGesture::Holding => {
							if self.tree.dispatch_pointer_move(pos) {
								redraw_needed = true;
							}
						}
						TouchGesture::Undecided => {
							let total = pos - self.touch.start_pos;
							let dist = (total.x * total.x + total.y * total.y).sqrt();
							if dist >= 8.0 {
								if touch.id == PEN_ID && nimbus_platform::ime::can_handwrite() && self.start_handwriting() {
									self.touch.gesture = TouchGesture::Handwriting;
									redraw_needed = true;
								} else if self.tree.touch_drags(now.duration_since(self.touch.start_time)) {
									self.touch.gesture = TouchGesture::DirectDrag;
									if self.tree.dispatch_pointer_move(pos) {
										redraw_needed = true;
									}
								} else if let Some(target) = self.tree.dispatch_touch_scroll(self.touch.start_pos, total) {
									self.touch.gesture = TouchGesture::Scrolling(target);
									self.tree.cancel_pressed();
									if touch.id != PEN_ID {
										self.leave_touched();
									}
									redraw_needed = true;
								} else {
									self.touch.gesture = TouchGesture::DirectDrag;
									if self.tree.dispatch_pointer_move(pos) {
										redraw_needed = true;
									}
								}
							} else if self.tree.drag_session.is_none() && self.tree.dispatch_pointer_move(pos) {
								redraw_needed = true;
							}
						}
					}
				}
			}
			TouchPhase::Ended | TouchPhase::Cancelled => {
				if self.touch.gesture == TouchGesture::Pinching {
					if self.touch.second_finger_id == Some(touch.id) {
						self.touch.second_finger_id = None;
						self.touch.gesture = TouchGesture::Undecided;
						self.touch.start_pos = self.touch.last_pos;
						self.touch.velocity.clear();
						return (true, false);
					}
					if self.touch.finger_id == Some(touch.id) {
						self.touch.finger_id = self.touch.second_finger_id.take();
						self.touch.last_pos = self.touch.second_last_pos;
						self.touch.start_pos = self.touch.second_last_pos;
						self.touch.velocity.clear();
						self.touch.gesture = TouchGesture::Undecided;
						return (true, false);
					}
				}
				if self.touch.finger_id == Some(touch.id) {
					self.touch.finger_id = None;
					let prev = std::mem::replace(&mut self.touch.gesture, TouchGesture::Undecided);
					if let TouchGesture::Scrolling(target) = prev {
						if self.tree.dispatch_touch_scroll_end(target) {
							redraw_needed = true;
						}
						let velocity = self.touch.velocity.velocity(now);
						// From the last movement on, or the content would rest for a frame.
						let fling = Fling::new(self.touch.last_time, velocity, self.touch.fling.take(), self.touch.start_time);
						if touch.phase == TouchPhase::Ended && !fling.is_over(now) {
							self.touch.fling_target = Some(target);
							self.touch.fling = Some(fling);
							redraw_needed = true;
						}
					} else if prev == TouchGesture::Handle {
						self.drop_handle();
						redraw_needed = true;
					} else if prev == TouchGesture::Handwriting || prev == TouchGesture::Back {
						redraw_needed = true;
					} else if touch.phase == TouchPhase::Cancelled {
						self.tree.cancel_pressed();
						redraw_needed = true;
					} else {
						retrigger_ime = true;
						let target = self.tree.pressed_node;
						if self.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, pos) {
							redraw_needed = true;
						}
						let has_panel = prev == TouchGesture::Holding || self.tree.click_count() > 1;
						self.show_text_tools(target, Some(self.touch.start_pos), touch.id != PEN_ID, has_panel);
					}
					// A finger does not hover, unlike a pen: what it touched must not stay highlighted.
					if touch.id != PEN_ID {
						redraw_needed |= self.leave_touched();
					}
				}
			}
		}
		(redraw_needed, retrigger_ime)
	}

	/// Ends the hover of what a finger touched.
	fn leave_touched(&mut self) -> bool {
		self.tree.dispatch_pointer_move(Vec2::new(-1.0, -1.0))
	}

	fn advance_fling(&mut self, now: nimbus_except::Instant) {
		let (Some(target), Some(fling)) = (self.touch.fling_target, &mut self.touch.fling) else { return };
		let is_over = fling.is_over(now);
		let velocity = fling.velocity(now);
		let delta = fling.step(now);
		// The first frame may come at once, when there is no way to go yet.
		let handled = if delta == Vec2::ZERO {
			true
		} else {
			// A pen that is lifted hovers, which is no touch.
			let was_touch = std::mem::replace(&mut self.tree.is_touch, true);
			self.tree.fling_velocity = Some(velocity);
			let handled = self.tree.dispatch_pointer_scroll_to(target, delta);
			self.tree.fling_velocity = None;
			self.tree.is_touch = was_touch;
			handled
		};
		if is_over || !handled {
			self.touch.fling_target = None;
			self.touch.fling = None;
		} else {
			self.tree.needs_redraw = true;
		}
	}

	pub(crate) fn render_frame(&mut self, device: &dyn Device, allocator: &dyn Allocator, uploader: &dyn Uploader, theme: &Theme) {
		self.process_tasks();

		self.advance_fling(nimbus_except::Instant::now());

		let (display, canvas) = match (&mut self.display, &mut self.canvas) {
			(Some(d), Some(c)) => (d, c),
			_ => return,
		};

		let scale = self.scale_override.unwrap_or(display.scale_factor() as f32).max(0.5);
		canvas.set_scale_factor(scale);

		let inner_sz = display.window().inner_size();
		let resized = self.resize_pending || inner_sz.width != display.width() || inner_sz.height != display.height();
		if inner_sz.width > 0 && inner_sz.height > 0 && resized {
			self.resize_pending = false;
			device.wait_idle();
			if let Err(e) = display.resize(device, inner_sz.width, inner_sz.height) {
				nimbus_warn!("The window cannot be drawn: {e}");
				return;
			}
			self.width = display.width();
			self.height = display.height();
			self.tree.needs_layout = true;
		}

		let image_index = match display.try_acquire_next_image() {
			Ok(idx) => idx,
			Err(_) => {
				device.wait_idle();
				if device.is_lost() {
					return;
				}
				let inner_sz = display.window().inner_size();
				if inner_sz.width > 0 && inner_sz.height > 0 {
					// Not asking for another frame: the next event of the window tries again.
					if let Err(e) = display.resize(device, inner_sz.width, inner_sz.height) {
						nimbus_warn!("The window cannot be drawn: {e}");
						return;
					}
					self.width = display.width();
					self.height = display.height();
				}
				self.tree.needs_layout = true;
				self.tree.needs_redraw = true;
				display.request_redraw();
				return;
			}
		};
		let target = match display.render_target(image_index) {
			Some(t) => t,
			None => return,
		};

		let width = display.width();
		let height = display.height();
		let csd_margin = Self::compute_csd_margin(self.style, self.shadow_margin, Some(display));
		let logical = Self::logical_size(width, height, scale);
		let window_rect = Self::window_rect(logical, csd_margin);

		if width != self.width || height != self.height || (csd_margin - self.last_csd_margin).abs() > f32::EPSILON {
			self.width = width;
			self.height = height;
			self.last_csd_margin = csd_margin;
			self.tree.needs_layout = true;
		}

		// Layout pass if tree layout was invalidated
		if self.tree.wants_layout() {
			let insets = self.insets.total().scaled(1.0 / scale);
			self.tree.update_layout(window_rect, insets, self.edge_to_edge);
		}

		let own_color = self.tree.page_color(theme);
		let is_see_through = csd_margin > 0.0 || (self.transparent && own_color.is_none());
		let page_color = own_color.unwrap_or(theme.monet.surface.container_lowest);
		let dark_bar_icons = page_color.to_oklch().0 > 0.6;
		if self.dark_bar_icons != Some(dark_bar_icons) {
			self.dark_bar_icons = Some(dark_bar_icons);
			nimbus_platform::insets::set_dark_bar_icons(dark_bar_icons);
		}

		// Build UI frame on canvas
		canvas.clear_batches();
		let focus_t = self.focus_anim.value().clamp(0.0, 1.0);
		let focus_animating = self.focus_anim.is_animating();
		let (anim_active, anim_layout_needed) = if csd_margin > 0.0 {
			let bg = theme.monet.surface.container_lowest;
			let border_col = theme.monet.surface.outline_variant;
			let border = Color::new(
				border_col.r,
				border_col.g,
				border_col.b,
				border_col.a * (0.45_f32.interpolate(&1.0, focus_t)),
			);
			let radius = theme.radius.medium;
			let shadow_alpha = 0.20_f32.interpolate(&0.60, focus_t);
			let shadow_offset_y = 2.0_f32.interpolate(&5.0, focus_t);
			let shadow_blur = csd_margin * (0.42_f32.interpolate(&0.70, focus_t));
			let shadow_color = Color::new(0.0, 0.0, 0.0, shadow_alpha);
			canvas.draw(
				RectShape::new(window_rect, bg)
					.radius(radius)
					.border(border, theme.stroke.thin)
					.shadow(shadow_color, Vec2::new(0.0, shadow_offset_y), shadow_blur),
			);
			canvas.push_clip(window_rect);
			let res = self.tree.draw(canvas, theme);
			canvas.pop_clip();
			res
		} else {
			self.tree.draw(canvas, theme)
		};
		self.text_tools.draw(&self.tree, canvas, theme);
		self.preedit.draw(&self.tree, canvas, theme);
		let caret = preedit::caret(&self.tree).map(|(caret, _)| caret);
		if caret != self.ime_caret {
			self.ime_caret = caret;
			if let Some(caret) = caret.filter(|_| cfg!(not(target_os = "android"))) {
				display.set_ime_cursor_area(caret.x(), caret.y(), caret.width(), caret.height(), scale);
			}
		}
		let anim_active = anim_active || focus_animating;
		if anim_layout_needed {
			self.tree.take_drawn_wishes();
		}

		#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
		if let Some(accessibility) = &mut self.accessibility {
			accessibility.update(&self.tree, &self.title, scale);
		}

		// Record graphics pass
		let frame = self.frame_index;
		let cmd = &mut self.cmd_buffers[frame];
		let clear_color = if is_see_through {
			Vec4::new(0.0, 0.0, 0.0, 0.0)
		} else {
			Vec4::new(page_color.r, page_color.g, page_color.b, 1.0)
		};

		cmd.record(|c| {
			c.record_graphics(target, Some(clear_color), |r| {
				canvas.render(r, width, height, allocator, uploader);
			});
		});

		if display.try_present(cmd.as_ref(), image_index).is_err() {
			device.wait_idle();
			if device.is_lost() {
				return;
			}
			let inner_sz = display.window().inner_size();
			if inner_sz.width > 0 && inner_sz.height > 0 {
				// Not asking for another frame: the next event of the window tries again.
				if let Err(e) = display.resize(device, inner_sz.width, inner_sz.height) {
					nimbus_warn!("The window cannot be drawn: {e}");
					return;
				}
				self.width = display.width();
				self.height = display.height();
			}
			self.tree.needs_layout = true;
			self.tree.needs_redraw = true;
			display.request_redraw();
		}

		self.frame_index = (self.frame_index + 1) % self.cmd_buffers.len();

		self.tree.needs_redraw |= canvas.wants_frame();

		// If any animation is actively running or layout/redraw was requested, queue next frame
		if anim_active || self.tree.needs_redraw || self.tree.wants_layout() {
			self.tree.needs_redraw = false;
			self.request_redraw();
		}
	}
}


#[cfg(test)]
mod tests {
	use winit::event::{PenPhase, TouchPhase};

	use super::*;
	use crate::ObjectID;
	use crate::draw::DrawCtx;
	use crate::event::{EventCtx, EventResponse};
	use crate::layout::{BoxConstraints, LayoutCtx};
	use crate::widget::Widget;

	#[derive(Default)]
	struct Page {
		revealed: Option<Rect<f32>>,
		pressed_at: Option<Vec2<f32>>,
	}

	impl Widget for Page {
		fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			for child in ctx.children() {
				ctx.layout_child(child, BoxConstraints::tight(Vec2::new(100.0, 40.0)));
				ctx.set_child_position(child, Vec2::new(0.0, 500.0));
			}
			constraints.max_size()
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn handle_event(&mut self, _ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			if let InputEvent::PointerButton { position, .. } = event {
				self.pressed_at = Some(*position);
			}
			EventResponse::Handled
		}

		fn reveal(&mut self, _ctx: &mut EventCtx, _bounds: Rect<f32>, target: Rect<f32>) {
			self.revealed = Some(target);
		}
	}

	const PHONE: SystemInsets = SystemInsets {
		bars: Insets::new(0.0, 80.0, 0.0, 40.0),
		keyboard: 0.0,
		corners: [60.0, 60.0, 50.0, 50.0],
	};

	fn phone() -> Window {
		let mut window = WindowBuilder::new("test", 1000, 2000).build();
		window.set_scale_override(Some(2.0));
		window.set_system_insets(PHONE);
		window
	}

	#[test]
	fn a_window_stays_open_until_its_owner_agrees() {
		let mut window = Window::new("test", 100, 100);
		let answers = std::rc::Rc::new(std::cell::Cell::new(false));
		let answer = answers.clone();
		window.set_on_close_request(move |_| answer.get());
		window.handle_event(&WindowEvent::CloseRequested);
		assert!(!window.should_close);
		answers.set(true);
		window.handle_event(&WindowEvent::CloseRequested);
		assert!(window.should_close);
	}

	#[test]
	fn content_stays_out_of_the_system_bars() {
		let mut window = phone();
		let page = window.tree.insert_root(Page::default());
		window.relayout();
		assert_eq!(window.tree.bounds(page), Rect::new(0.0, 40.0, 500.0, 940.0));
		assert_eq!(window.tree.window_rect(), Rect::new(0.0, 0.0, 500.0, 1000.0));
		assert_eq!(window.tree.safe_insets(), Insets::ZERO);

		window.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(50.0, 20.0));
		assert_eq!(window.tree.get_widget::<Page>(page).unwrap().pressed_at, None);
		window.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(50.0, 60.0));
		assert_eq!(window.tree.get_widget::<Page>(page).unwrap().pressed_at, Some(Vec2::new(50.0, 60.0)));
	}

	#[test]
	fn a_turned_phone_has_its_bars_elsewhere() {
		let mut window = phone();
		let page = window.tree.insert_root(Page::default());
		(window.width, window.height) = (2000, 1000);
		window.set_system_insets(SystemInsets {
			bars: Insets::new(80.0, 0.0, 40.0, 0.0),
			keyboard: 0.0,
			..PHONE
		});
		assert_eq!(window.tree.bounds(page), Rect::new(40.0, 0.0, 940.0, 500.0));
	}

	#[test]
	fn the_keyboard_takes_the_bottom_and_shows_the_focused_widget() {
		let mut window = phone();
		let page = window.tree.insert_root(Page::default());
		let field = window.tree.insert_child(page, Page::default());
		window.tree.set_focus(Some(field));
		window.set_system_insets(SystemInsets { keyboard: 800.0, ..PHONE });
		assert_eq!(window.tree.bounds(page), Rect::new(0.0, 40.0, 500.0, 560.0));
		let revealed = window.tree.get_widget::<Page>(page).unwrap().revealed;
		assert_eq!(revealed, Some(Rect::new(0.0, 540.0, 100.0, 40.0)));

		window.set_system_insets(PHONE);
		assert_eq!(window.tree.bounds(page).height(), 940.0);
	}

	#[test]
	fn an_edge_to_edge_window_only_tells_what_is_covered() {
		let mut window = phone();
		let page = window.tree.insert_root(Page::default());
		window.set_edge_to_edge(true);
		assert_eq!(window.tree.bounds(page), Rect::new(0.0, 0.0, 500.0, 1000.0));
		assert_eq!(window.tree.safe_insets(), Insets::new(0.0, 40.0, 0.0, 20.0));
	}

	#[test]
	fn the_widgets_know_the_corners_of_the_screen() {
		let mut window = phone();
		assert_eq!(window.tree.window_corners(), [30.0, 30.0, 25.0, 25.0]);
		// In split screen none of them may lie in the window.
		window.set_system_insets(SystemInsets { corners: [0.0; 4], ..PHONE });
		assert_eq!(window.tree.window_corners(), [0.0; 4]);
	}

	/// Takes presses and the focus, and scrolls.
	#[derive(Default)]
	struct Field {
		events: Vec<(&'static str, Option<f32>)>,
		selection: Option<crate::TextSelection>,
	}

	impl Widget for Field {
		fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			constraints.max_size()
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn focusable(&self) -> bool {
			true
		}

		fn accepts_text_input(&self) -> bool {
			true
		}

		fn text_selection(&self) -> Option<crate::TextSelection> {
			self.selection
		}

		fn takes_handwriting(&self) -> bool {
			true
		}

		fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			let name = match event {
				InputEvent::PointerButton { button: MouseButton::Right, state: ButtonState::Pressed, .. } => "right press",
				InputEvent::PointerButton { button: MouseButton::Right, .. } => "right release",
				InputEvent::PointerButton { state: ButtonState::Pressed, .. } => "press",
				InputEvent::PointerButton { .. } => "release",
				InputEvent::PointerCancel => "cancel",
				InputEvent::TouchScroll { .. } => "scroll",
				InputEvent::LongPress { .. } if self.selection.is_some() => "hold",
				InputEvent::MoveTextHandle { .. } => "handle",
				_ => return EventResponse::Ignored,
			};
			self.events.push((name, ctx.pressure()));
			EventResponse::Handled
		}
	}

	fn touch(window: &mut Window, phase: TouchPhase, y: f64, force: Option<f64>) {
		window.handle_touch(&winit::event::Touch {
			device_id: winit::event::DeviceId::dummy(),
			phase,
			location: winit::dpi::PhysicalPosition::new(400.0, y),
			force: force.map(winit::event::Force::Normalized),
			id: 1,
		});
	}

	fn phone_with_field() -> (Window, ObjectID) {
		let mut window = phone();
		let field = window.tree.insert_root(Field::default());
		window.relayout();
		(window, field)
	}

	#[test]
	fn a_touch_gives_the_focus_when_it_ends() {
		let (mut window, field) = phone_with_field();
		touch(&mut window, TouchPhase::Started, 600.0, Some(0.25));
		assert_eq!(window.tree.focused_node, None);
		touch(&mut window, TouchPhase::Ended, 600.0, None);
		assert_eq!(window.tree.focused_node, Some(field));
		let events = &window.tree.get_widget::<Field>(field).unwrap().events;
		assert_eq!(*events, [("press", Some(0.25)), ("release", None)]);
	}

	#[test]
	fn a_scroll_gives_no_focus() {
		let (mut window, field) = phone_with_field();
		touch(&mut window, TouchPhase::Started, 600.0, None);
		touch(&mut window, TouchPhase::Moved, 500.0, None);
		touch(&mut window, TouchPhase::Ended, 500.0, None);
		assert_eq!(window.tree.focused_node, None);
		let events: Vec<_> = window.tree.get_widget::<Field>(field).unwrap().events.iter().map(|e| e.0).collect();
		assert_eq!(events, ["press", "scroll", "cancel"]);
	}

	#[test]
	fn only_a_finger_that_still_moves_sets_content_in_motion() {
		for (pause, moves_on) in [(0, true), (80, false)] {
			let (mut window, field) = phone_with_field();
			touch(&mut window, TouchPhase::Started, 1000.0, None);
			for step in 1..=5 {
				std::thread::sleep(Duration::from_millis(8));
				touch(&mut window, TouchPhase::Moved, 1000.0 - 60.0 * step as f64, None);
			}
			std::thread::sleep(Duration::from_millis(pause));
			touch(&mut window, TouchPhase::Ended, 700.0, None);
			assert_eq!(window.touch.fling_target, moves_on.then_some(field), "after {pause} ms");
		}
	}

	#[test]
	fn a_finger_leaves_no_hover_behind() {
		let (mut window, field) = phone_with_field();
		touch(&mut window, TouchPhase::Started, 600.0, None);
		assert_eq!(window.tree.hovered_node, Some(field));
		touch(&mut window, TouchPhase::Ended, 600.0, None);
		assert_eq!(window.tree.hovered_node, None);
		touch(&mut window, TouchPhase::Started, 600.0, None);
		touch(&mut window, TouchPhase::Moved, 500.0, None);
		assert_eq!(window.tree.hovered_node, None, "a scroll already ends it");
	}

	#[test]
	fn a_finger_that_rested_drags_instead_of_scrolling() {
		let (mut window, field) = phone_with_field();
		touch(&mut window, TouchPhase::Started, 600.0, None);
		window.touch.start_time -= crate::TOUCH_HOLD_TIME;
		touch(&mut window, TouchPhase::Moved, 500.0, None);
		touch(&mut window, TouchPhase::Ended, 500.0, None);
		let events: Vec<_> = window.tree.get_widget::<Field>(field).unwrap().events.iter().map(|e| e.0).collect();
		assert_eq!(events, ["press", "release"]);
	}

	fn pen(window: &mut Window, phase: PenPhase, ys: &[f64], primary: bool) {
		let sample = |y: &f64| winit::event::PenSample {
			location: winit::dpi::PhysicalPosition::new(400.0, *y),
			pressure: 0.5,
			tilt: 0.4,
			orientation: std::f32::consts::FRAC_PI_2,
			distance: 0.0,
			time: Duration::ZERO,
		};
		window.handle_pen(&winit::event::Pen {
			device_id: winit::event::DeviceId::dummy(),
			phase,
			is_eraser: false,
			buttons: winit::event::PenButtons { primary, secondary: false },
			samples: ys.iter().map(sample).collect(),
			id: 0,
		});
	}

	fn names(window: &Window, field: ObjectID) -> Vec<&'static str> {
		window.tree.get_widget::<Field>(field).unwrap().events.iter().map(|e| e.0).collect()
	}

	#[test]
	fn a_pen_hovers_presses_and_tells_all_of_its_places() {
		let (mut window, field) = phone_with_field();
		pen(&mut window, PenPhase::Hovered, &[600.0], false);
		assert_eq!((window.tree.hovered_node, window.tree.is_touch), (Some(field), false));
		pen(&mut window, PenPhase::Left, &[600.0], false);
		assert_eq!((window.tree.hovered_node, window.tree.pen), (None, None));
		pen(&mut window, PenPhase::Started, &[600.0], false);
		pen(&mut window, PenPhase::Moved, &[601.0, 602.0, 603.0], false);
		let ys: Vec<_> = window.tree.samples.iter().map(|s| (s.position.y * window.scale_factor()).round()).collect();
		assert_eq!(ys, [601.0, 602.0, 603.0]);
		let tilt = window.tree.pen.unwrap().tilt;
		assert!((tilt.x + 0.4).abs() < 1e-5 && tilt.y.abs() < 1e-5, "a tip that points right leans left");
		pen(&mut window, PenPhase::Ended, &[603.0], false);
		assert_eq!(names(&window, field), ["press", "release"]);
	}

	#[test]
	fn the_button_of_a_pen_is_the_right_one() {
		let (mut window, field) = phone_with_field();
		pen(&mut window, PenPhase::Hovered, &[600.0], true);
		pen(&mut window, PenPhase::Left, &[600.0], true);
		pen(&mut window, PenPhase::Started, &[600.0], true);
		pen(&mut window, PenPhase::Moved, &[610.0], true);
		assert!(window.tree.pen.unwrap().is_touching);
		pen(&mut window, PenPhase::Ended, &[600.0], true);
		assert!(!window.tree.pen.unwrap().is_touching);
		pen(&mut window, PenPhase::Hovered, &[600.0], false);
		assert_eq!(names(&window, field), ["right press", "right release"]);
		pen(&mut window, PenPhase::Started, &[600.0], false);
		pen(&mut window, PenPhase::Buttons, &[600.0], true);
		pen(&mut window, PenPhase::Ended, &[600.0], true);
		pen(&mut window, PenPhase::Hovered, &[600.0], true);
		assert_eq!(names(&window, field)[2..], ["press", "release"], "in the middle of a line it is only told");
	}

	#[test]
	fn a_field_that_is_written_into_has_the_focus_but_not_the_pen() {
		let (mut window, field) = phone_with_field();
		assert_eq!(window.tree.take_handwriting(), None);
		pen(&mut window, PenPhase::Started, &[600.0], false);
		assert_eq!(window.tree.take_handwriting(), Some(field));
		assert_eq!((window.tree.focused_node, names(&window, field)), (Some(field), vec!["press", "cancel"]));
	}

	#[test]
	fn a_palm_beside_the_pen_is_left_out() {
		let (mut window, field) = phone_with_field();
		touch(&mut window, TouchPhase::Started, 700.0, None);
		pen(&mut window, PenPhase::Started, &[600.0], false);
		touch(&mut window, TouchPhase::Moved, 500.0, None);
		touch(&mut window, TouchPhase::Ended, 500.0, None);
		touch(&mut window, TouchPhase::Started, 700.0, None);
		pen(&mut window, PenPhase::Ended, &[600.0], false);
		assert_eq!(names(&window, field), ["press", "cancel", "press", "release"]);
		window.pen.seen = window.pen.seen.map(|seen| seen - PALM_TIME);
		touch(&mut window, TouchPhase::Started, 700.0, None);
		assert_eq!(names(&window, field).len(), 5);
		assert!(window.tree.has_pen && window.tree.pen.is_none());
	}

	#[test]
	fn a_pen_that_goes_away_with_its_button_held_lets_go() {
		let (mut window, field) = phone_with_field();
		pen(&mut window, PenPhase::Hovered, &[600.0], true);
		pen(&mut window, PenPhase::Left, &[600.0], true);
		window.pen.seen = window.pen.seen.map(|seen| seen - PALM_TIME);
		touch(&mut window, TouchPhase::Started, 700.0, None);
		assert_eq!(names(&window, field), ["right press", "right release", "press"]);
	}

	/// The scale is 1, and "word" is selected at the left of the field.
	fn phone_with_text() -> (Window, ObjectID) {
		let (mut window, field) = phone_with_field();
		window.set_scale_override(Some(1.0));
		let area = window.tree.bounds(field);
		window.tree.get_widget_mut::<Field>(field).unwrap().selection = Some(crate::TextSelection {
			start: Rect::new(300.0, 500.0, 0.0, 20.0),
			end: Rect::new(400.0, 500.0, 0.0, 20.0),
			area,
			is_caret: false,
			is_all: false,
			is_empty: false,
			can_copy: true,
			can_edit: true,
		});
		(window, field)
	}

	#[test]
	fn a_finger_that_rests_on_text_selects_until_it_is_lifted() {
		let (mut window, field) = phone_with_text();
		touch(&mut window, TouchPhase::Started, 510.0, None);
		let at = window.next_tick().unwrap();
		window.tick(at - Duration::from_millis(1));
		assert_eq!(names(&window, field), ["press"]);
		window.tick(at);
		assert_eq!(window.tree.focused_node, Some(field));
		touch(&mut window, TouchPhase::Moved, 600.0, None);
		touch(&mut window, TouchPhase::Ended, 600.0, None);
		assert_eq!(names(&window, field), ["press", "hold", "release"], "it does not scroll");
	}

	#[test]
	fn a_handle_moves_the_selection_and_the_field_sees_no_press() {
		let (mut window, field) = phone_with_text();
		touch(&mut window, TouchPhase::Started, 510.0, None);
		touch(&mut window, TouchPhase::Ended, 510.0, None);
		touch(&mut window, TouchPhase::Started, 530.0, None);
		assert_eq!(window.touch.gesture, TouchGesture::Handle);
		touch(&mut window, TouchPhase::Moved, 533.0, None);
		touch(&mut window, TouchPhase::Moved, 560.0, None);
		touch(&mut window, TouchPhase::Ended, 560.0, None);
		assert_eq!(names(&window, field), ["press", "release", "handle"]);
		window.text_tools.hide();
		touch(&mut window, TouchPhase::Started, 530.0, None);
		assert_eq!(names(&window, field).last(), Some(&"press"), "a hidden handle takes nothing");
	}

	#[test]
	fn the_keyboard_shows_the_line_that_is_typed_in_a_tall_widget() {
		let mut window = phone();
		let page = window.tree.insert_root(Page::default());
		let field = window.tree.insert_child(page, Field::default());
		window.relayout();
		window.tree.set_focus(Some(field));
		let bounds = window.tree.bounds(field);
		let line = Rect::new(bounds.x() + 10.0, bounds.max.y - 10.0, 1.0, 8.0);
		let selection = crate::TextSelection {
			start: line,
			end: line,
			area: bounds,
			is_caret: true,
			is_all: false,
			is_empty: false,
			can_copy: true,
			can_edit: true,
		};
		let revealed = |window: &mut Window| {
			window.tree.reveal(field);
			window.tree.get_widget::<Page>(page).unwrap().revealed
		};
		assert_eq!(revealed(&mut window), Some(bounds));
		window.tree.get_widget_mut::<Field>(field).unwrap().selection = Some(selection);
		assert_eq!(revealed(&mut window), Some(line));
	}

	#[test]
	fn a_tap_beside_the_text_of_a_field_shows_no_handles() {
		let (mut window, field) = phone_with_text();
		window.tree.get_widget_mut::<Field>(field).unwrap().selection.as_mut().unwrap().area = Rect::new(300.0, 500.0, 200.0, 20.0);
		touch(&mut window, TouchPhase::Started, 700.0, None);
		touch(&mut window, TouchPhase::Ended, 700.0, None);
		touch(&mut window, TouchPhase::Started, 530.0, None);
		assert_eq!(names(&window, field), ["press", "release", "press"]);
	}

	#[test]
	fn back_gesture_uses_touch_progress_and_ignores_stale_zero_os_ticks() {
		use nimbus_platform::back::{BackEdge, BackEvent};
		use std::cell::RefCell;
		use std::rc::Rc;

		let mut window = phone();
		let seen = Rc::new(RefCell::new(Vec::<f32>::new()));
		let seen_cb = Rc::clone(&seen);
		window.set_on_back(move |_tree, ev| {
			if let BackEvent::Started { progress, .. } | BackEvent::Progressed { progress, .. } = ev {
				seen_cb.borrow_mut().push(progress);
			}
			true
		});

		let touch_at = |window: &mut Window, phase, x, y| {
			window.handle_touch(&winit::event::Touch {
				device_id: winit::event::DeviceId::dummy(),
				phase,
				location: winit::dpi::PhysicalPosition::new(x, y),
				id: 0,
				force: None,
			});
		};

		touch_at(&mut window, TouchPhase::Started, 5.0, 500.0);
		window.dispatch_back(BackEvent::Started { progress: 0.0, y: 500.0, edge: BackEdge::Left });
		touch_at(&mut window, TouchPhase::Moved, 205.0, 500.0);
		let after_move = *seen.borrow().last().unwrap();
		assert!(after_move > 0.2, "touch move should drive live progress, got {after_move}");

		// Stale OS p=0.0 tick must not snap progress back to 0.0.
		window.dispatch_back(BackEvent::Progressed { progress: 0.0, y: 500.0, edge: BackEdge::Left });
		assert_eq!(*seen.borrow().last().unwrap(), after_move);

		// Real OS progress (> 0.001) takes precedence over touch progress.
		window.dispatch_back(BackEvent::Progressed { progress: 0.35, y: 500.0, edge: BackEdge::Left });
		assert!((seen.borrow().last().unwrap() - 0.35).abs() < 1e-5);
		assert!(window.back_gesture.os_progress_active);

		window.dispatch_back(BackEvent::Cancelled);
		assert!(!window.back_gesture.active);
	}

	#[test]
	fn the_input_kind_changes_once_nothing_is_pressed() {
		let mut window = phone();
		let device_id = winit::event::DeviceId::dummy();
		let position = winit::dpi::PhysicalPosition::new(150.0, 300.0);
		let touch = |phase| WindowEvent::Touch(winit::event::Touch { device_id, phase, location: position, id: 1, force: None });
		let cursor = WindowEvent::CursorMoved { device_id, position };
		let mut send = |event: &WindowEvent| {
			window.handle_event(event);
			window.tree.input_kind()
		};

		assert_eq!(send(&cursor), InputKind::Mouse);
		assert_eq!(send(&touch(TouchPhase::Started)), InputKind::Mouse);
		assert_eq!(send(&touch(TouchPhase::Ended)), InputKind::Touch);
		// What X11 sends for a finger
		for phase in [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Moved, TouchPhase::Ended] {
			assert_eq!(send(&cursor), InputKind::Touch);
			assert_eq!(send(&touch(phase)), InputKind::Touch);
		}
		send(&cursor);
		assert_eq!(send(&cursor), InputKind::Mouse);

		let sample = winit::event::PenSample {
			location: position,
			pressure: 0.0,
			tilt: 0.0,
			orientation: 0.0,
			distance: 1.0,
			time: Duration::ZERO,
		};
		let hover = WindowEvent::Pen(winit::event::Pen {
			device_id,
			phase: PenPhase::Hovered,
			is_eraser: false,
			buttons: winit::event::PenButtons { primary: false, secondary: false },
			samples: vec![sample],
			id: 0,
		});
		assert_eq!(send(&hover), InputKind::Pen);
	}

	#[test]
	fn test_two_finger_touch_pinch_dispatches() {
		use std::cell::RefCell;
		use std::rc::Rc;

		type PinchLog = Rc<RefCell<Vec<(f32, f32, Vec2<f32>)>>>;
		struct PinchSpy(PinchLog);
		impl crate::Widget for PinchSpy {
			fn layout(&mut self, _ctx: &mut crate::LayoutCtx, constraints: crate::BoxConstraints) -> Vec2<f32> {
				constraints.max_size()
			}
			fn draw(&self, _ctx: &crate::DrawCtx, _canvas: &mut crate::Canvas2D) {}
			fn handle_event(&mut self, _ctx: &mut crate::EventCtx, event: &InputEvent) -> crate::EventResponse {
				if let InputEvent::TouchPinch {
					scale_delta,
					rotation_delta,
					pan_delta,
					..
				} = event
				{
					self.0.borrow_mut().push((*scale_delta, *rotation_delta, *pan_delta));
					crate::EventResponse::Handled
				} else {
					crate::EventResponse::Ignored
				}
			}
		}

		let mut window = phone();
		let seen = Rc::new(RefCell::new(Vec::new()));
		let root = window.tree.insert_root(PinchSpy(Rc::clone(&seen)));
		window.tree.layout_node(root, crate::BoxConstraints::tight(Vec2::new(400.0, 800.0)));

		let touch_at = |window: &mut Window, id, phase, x, y| {
			window.handle_touch(&winit::event::Touch {
				device_id: winit::event::DeviceId::dummy(),
				phase,
				location: winit::dpi::PhysicalPosition::new(x, y),
				id,
				force: None,
			});
		};

		// `phone()` uses scale_factor() (2.0), so physical delta 50 px moves center by 25 px / scale.
		let expected_pan_x = 25.0 / window.scale_factor();
		touch_at(&mut window, 1, TouchPhase::Started, 150.0, 300.0);
		touch_at(&mut window, 2, TouchPhase::Started, 250.0, 300.0);
		assert_eq!(window.touch.gesture, TouchGesture::Pinching);

		touch_at(&mut window, 2, TouchPhase::Moved, 300.0, 300.0);
		let events = seen.borrow();
		assert_eq!(events.len(), 1);
		assert!((events[0].0 - 1.5).abs() < 1e-4);
		assert!(events[0].1.abs() < 1e-4);
		assert!((events[0].2.x - expected_pan_x).abs() < 1e-4);
		drop(events);

		// From right of the other finger to below it: a quarter turn clockwise.
		touch_at(&mut window, 2, TouchPhase::Moved, 150.0, 450.0);
		assert!((seen.borrow()[1].1 - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

		touch_at(&mut window, 2, TouchPhase::Ended, 150.0, 450.0);
		assert_eq!(window.touch.gesture, TouchGesture::Undecided);
		assert!(window.touch.second_finger_id.is_none());
	}
}
