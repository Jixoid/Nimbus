// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use nimbus_math::{Rect, Vec2};
use nimbus_platform::Clipboard;
use nimbus_platform::haptics::Haptic;

use crate::pen::{Pen, PenGesture, PenSample};
use crate::dnd::{DragPayload, DropEffect};
use crate::id::ObjectID;
use crate::shortcut::Modifiers;
use crate::property::PropertyValue;
use crate::text_touch::TextHandle;
use crate::task::{IntoTask, TaskQueue};


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MessageTarget {
	Siblings,
	Parent,
	Children,
	Root,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
	pub sender: ObjectID,
	pub target: MessageTarget,
	pub name: String,
	pub payload: PropertyValue,
}


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
	#[default]
	Default,
	Pointer,
	Text,
	EwResize,
	NsResize,
	NeswResize,
	NwseResize,
	Move,
	Grab,
	Grabbing,
	Crosshair,
	NotAllowed,
}

impl Cursor {
	pub fn to_winit(self) -> winit::window::CursorIcon {
		use winit::window::CursorIcon;
		match self {
			Self::Default => CursorIcon::Default,
			Self::Pointer => CursorIcon::Pointer,
			Self::Text => CursorIcon::Text,
			Self::EwResize => CursorIcon::EwResize,
			Self::NsResize => CursorIcon::NsResize,
			Self::NeswResize => CursorIcon::NeswResize,
			Self::NwseResize => CursorIcon::NwseResize,
			Self::Move => CursorIcon::Move,
			Self::Grab => CursorIcon::Grab,
			Self::Grabbing => CursorIcon::Grabbing,
			Self::Crosshair => CursorIcon::Crosshair,
			Self::NotAllowed => CursorIcon::NotAllowed,
		}
	}
}


/// What someone points with.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum InputKind {
	Mouse,
	Touch,
	Pen,
}

impl InputKind {
	/// The likely one before there was any input.
	pub(crate) const INITIAL: Self = if cfg!(any(target_os = "android", target_os = "ios")) { Self::Touch } else { Self::Mouse };
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MouseButton {
	Left,
	Right,
	Middle,
	Back,
	Forward,
	//Other(u16),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ButtonState {
	Pressed,
	Released,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
	PointerMoved {
		position: Vec2<f32>,
	},
	PointerButton {
		button: MouseButton,
		state: ButtonState,
		position: Vec2<f32>,
	},
	PointerScroll {
		delta: Vec2<f32>,
	},
	TouchScroll {
		delta: Vec2<f32>,
	},
	TouchScrollEnd,
	TouchPinch {
		center: Vec2<f32>,
		scale_delta: f32,
		/// How far the fingers turned around each other, in radians, clockwise on the screen.
		rotation_delta: f32,
		pan_delta: Vec2<f32>,
	},
	PointerEntered,
	PointerLeft,
	PointerCancel,
	FocusGained,
	FocusLost,
	/// A press ended on what it began on. It goes to who handled the press; else to the widget under the pointer and then to
	/// its parents, until one of them handles it. So a card that wants clicks on all that is in it, but not those of a button
	/// in it, leaves the press alone and handles this.
	Click {
		position: Vec2<f32>,
	},
	Key {
		key_name: String,
		text: Option<String>,
		pressed: bool,
	},
	PenGesture(PenGesture),
	/// A finger rests. It goes the same way as a click. Whoever handles it gets the focus and the moves that follow.
	LongPress {
		position: Vec2<f32>,
	},
	/// An end of the selection goes to `position`; see [`crate::Widget::text_selection`].
	MoveTextHandle {
		handle: TextHandle,
		position: Vec2<f32>,
	},
	ImeSetSelection {
		start_utf16: usize,
		end_utf16: usize,
	},
	DragEnter {
		position: Vec2<f32>,
		payload: Arc<DragPayload>,
	},
	DragOver {
		position: Vec2<f32>,
		payload: Arc<DragPayload>,
	},
	DragLeave,
	Drop {
		position: Vec2<f32>,
		payload: Arc<DragPayload>,
	},
	DragEnded {
		accepted: bool,
		effect: DropEffect,
	},
	/// System back navigation / predictive back gesture event.
	Back(nimbus_platform::back::BackEvent),
}

impl InputEvent {
	/// A click, or the keys that press a focused button.
	pub fn is_activation(&self) -> bool {
		match self {
			Self::Click { .. } => true,
			Self::Key {
				key_name, pressed: true, ..
			} => matches!(key_name.as_str(), "Enter" | "Space" | " "),
			_ => false,
		}
	}
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EventResponse {
	Ignored,
	Handled,
}

pub struct EventCtx<'a> {
	pub(crate) node_id: ObjectID,
	pub(crate) bounds: Rect<f32>,
	pub(crate) redraw_requested: &'a mut bool,
	pub(crate) layout_requested: &'a mut bool,
	pub(crate) messages: Vec<Message>,
	pub(crate) task_queue: TaskQueue,
	pub(crate) pending_drag: Option<(Vec2<f32>, DragPayload)>,
	pub(crate) drop_effect: Option<DropEffect>,
	pub(crate) modifiers: Modifiers,
	pub(crate) click_count: u32,
	pub(crate) focus_visible: bool,
	pub(crate) is_focused: bool,
	pub(crate) pressure: Option<f32>,
	pub(crate) is_touch: bool,
	pub(crate) fling_velocity: Option<Vec2<f32>>,
	pub(crate) pen: Option<Pen>,
	pub(crate) samples: Rc<[PenSample]>,
	pub(crate) has_pen: bool,
	pub(crate) clipboard: Rc<RefCell<Clipboard>>,
}

impl<'a> EventCtx<'a> {
	pub fn new(node_id: ObjectID, redraw_requested: &'a mut bool, layout_requested: &'a mut bool) -> Self {
		Self {
			node_id,
			bounds: Rect::ZERO,
			redraw_requested,
			layout_requested,
			messages: Vec::new(),
			task_queue: TaskQueue::new(),
			pending_drag: None,
			drop_effect: None,
			modifiers: Modifiers::default(),
			click_count: 1,
			focus_visible: false,
			is_focused: false,
			pressure: None,
			is_touch: false,
			fling_velocity: None,
			pen: None,
			samples: Rc::default(),
			has_pen: false,
			clipboard: Rc::default(),
		}
	}

	/// Where the last layout put the widget.
	pub fn bounds(&self) -> Rect<f32> {
		self.bounds
	}

	/// Whether the widget itself has the focus, and not one inside it.
	pub fn is_focused(&self) -> bool {
		self.is_focused
	}

	pub fn modifiers(&self) -> Modifiers {
		self.modifiers
	}

	/// 2 for the press and the click that end a double click, 3 for a triple click.
	pub fn click_count(&self) -> u32 {
		self.click_count
	}

	/// How hard the pen or finger presses, from 0 to 1. `None` for a mouse and devices that do not tell.
	pub fn pressure(&self) -> Option<f32> {
		self.pressure
	}

	/// Whether the event comes from a finger or pen on the screen, also the scrolling that goes on after it is lifted.
	pub fn is_touch(&self) -> bool {
		self.is_touch
	}

	/// How fast scrolling goes on after the finger was lifted, in points per second. `None` for all other events. Such
	/// scrolling is smooth already.
	pub fn fling_velocity(&self) -> Option<Vec2<f32>> {
		self.fling_velocity
	}

	/// The pen the event comes from, also when it only hovers. `None` for a mouse and fingers.
	pub fn pen(&self) -> Option<Pen> {
		self.pen
	}

	/// Whether a pen was ever used in the window. A place to draw may then leave fingers to scrolling, so that the palm of
	/// the hand draws nothing.
	pub fn has_pen(&self) -> bool {
		self.has_pen
	}

	/// Where the pen was since the last event, the oldest first and the current place last. A pen tells more places than
	/// there are frames; lines through all of them are smooth. Empty without a pen.
	pub fn samples(&self) -> &[PenSample] {
		&self.samples
	}

	/// Whether the focus came from the keyboard.
	pub fn focus_visible(&self) -> bool {
		self.focus_visible
	}

	pub fn clipboard_text(&self) -> Option<String> {
		self.clipboard.borrow_mut().text()
	}

	pub fn set_clipboard_text(&self, text: impl Into<String>) {
		self.clipboard.borrow_mut().set_text(text);
	}

	pub fn begin_drag(&mut self, origin: Vec2<f32>, payload: DragPayload) {
		self.pending_drag = Some((origin, payload));
	}

	pub fn set_drop_effect(&mut self, effect: DropEffect) {
		self.drop_effect = Some(effect);
	}

	pub fn accept_drop(&mut self) {
		self.drop_effect = Some(DropEffect::Move);
	}

	/// Vibrates shortly, for something that a finger did. See [`nimbus_platform::haptics`].
	pub fn vibrate(&self, haptic: Haptic) {
		nimbus_platform::haptics::play_haptic(haptic);
	}

	pub fn node_id(&self) -> ObjectID {
		self.node_id
	}

	pub fn request_redraw(&mut self) {
		*self.redraw_requested = true;
	}

	pub fn request_layout(&mut self) {
		*self.layout_requested = true;
	}

	pub fn task_queue(&self) -> TaskQueue {
		self.task_queue.clone()
	}

	pub fn push_task<M, F: IntoTask<M>>(&self, task: F) {
		self.task_queue.push(task);
	}

	pub fn dispatch_message(&mut self, target: MessageTarget, name: impl Into<String>, payload: PropertyValue) {
		self.messages.push(Message {
			sender: self.node_id,
			target,
			name: name.into(),
			payload,
		});
	}
}
