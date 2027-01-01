// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use nimbus_except::{Instant, nimbus_warn};

use nimbus_platform::Clipboard;
use nimbus_platform::back::BackEvent;
use nimbus_theme::{MonetRole, Theme};
use slotmap::{SecondaryMap, SlotMap};
use nimbus_math::{Color, Insets, Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};

use crate::pen::{Pen, PenSample};
use crate::dnd::{DRAG_THRESHOLD_PX, DragPayload, DragSession, DropEffect};
use crate::draw::DrawCtx;
use crate::event::{ButtonState, Cursor, EventCtx, EventResponse, InputEvent, InputKind, Message, MessageTarget, MouseButton};
use crate::id::ObjectID;
use crate::layout::{BoxConstraints, LayoutCtx};
use crate::node::NodeData;
use crate::property::{PropertyCtx, PropertyValue};
use crate::text_touch::TextSelection;
use crate::shortcut::{Modifiers, Shortcut, ShortcutRegistry};
use crate::task::{IntoTask, Task, TaskQueue};
use crate::widget::Widget;


pub struct UiTree {
	pub nodes: SlotMap<ObjectID, NodeData>,
	pub widgets: SecondaryMap<ObjectID, Option<Box<dyn Widget>>>,
	pub roots: Vec<ObjectID>,
	pub hovered_node: Option<ObjectID>,
	pub pressed_node: Option<ObjectID>,
	/// Whether a widget handled the press, so that what follows is only for it.
	is_press_taken: bool,
	/// The controls that the pointer is on and that it presses, which look so wherever in them it is.
	hovered_control: Option<ObjectID>,
	pressed_control: Option<ObjectID>,
	pub focused_node: Option<ObjectID>,
	pub drag_session: Option<DragSession>,
	/// Which widget took the start of the back gesture that is going on.
	back_owner: Option<ObjectID>,
	/// Set this after a change, and everything is laid out again.
	pub needs_layout: bool,
	/// Whether widgets asked for a layout. Those that did not change keep theirs.
	wants_layout: bool,
	/// Whether there are bound texts that the widgets did not get yet.
	texts_pending: bool,
	/// The widgets that asked for a layout as they were drawn.
	drawn_wishes: RefCell<Vec<ObjectID>>,
	pub needs_redraw: bool,
	pub task_queue: TaskQueue,
	pub shortcuts: ShortcutRegistry,
	pub modifiers: Modifiers,
	/// Whether the focused node shows a ring: after Tab, not after a press.
	pub focus_visible: bool,
	/// How hard the pen or finger presses, from 0 to 1. `None` for a mouse and devices that do not tell.
	pub pressure: Option<f32>,
	/// Whether the pointer is a finger or pen on the screen. What it presses gets the focus when it is lifted, as the
	/// press may still become a scroll.
	pub is_touch: bool,
	/// How fast the content goes that moves on by itself, while it gets its scrolling.
	pub(crate) fling_velocity: Option<Vec2<f32>>,
	/// The pen that is on or near the screen, when the last input came from it.
	pub pen: Option<Pen>,
	/// Where the pen was since the last event.
	pub samples: Rc<[PenSample]>,
	input_kind: InputKind,
	/// Whether a pen was ever used.
	pub has_pen: bool,
	/// The focus at the time of a touch, and what it goes to.
	touch_focus: Option<(Option<ObjectID>, Option<ObjectID>)>,
	content_rect: Rect<f32>,
	window_rect: Rect<f32>,
	safe_insets: Insets,
	window_corners: [f32; 4],
	clipboard: Rc<RefCell<Clipboard>>,
	last_press: Option<Press>,
	wake_at: Cell<Option<Instant>>,
}

struct Press {
	button: MouseButton,
	at: Instant,
	position: Vec2<f32>,
	count: u32,
}

const FOCUS_RING_GAP: f32 = 3.0;
const MULTI_CLICK_TIME: Duration = Duration::from_millis(400);
/// How long a finger rests before it drags instead of scrolling.
pub const TOUCH_HOLD_TIME: Duration = Duration::from_millis(350);
const MULTI_CLICK_DISTANCE: f32 = 5.0;
const MULTI_TAP_DISTANCE: f32 = 24.0;

impl UiTree {
	pub fn new() -> Self {
		Self {
			nodes: SlotMap::with_key(),
			widgets: SecondaryMap::new(),
			roots: Vec::new(),
			hovered_node: None,
			pressed_node: None,
			is_press_taken: false,
			hovered_control: None,
			pressed_control: None,
			focused_node: None,
			drag_session: None,
			back_owner: None,
			needs_layout: true,
			wants_layout: false,
			texts_pending: false,
			drawn_wishes: RefCell::default(),
			needs_redraw: true,
			task_queue: TaskQueue::new(),
			shortcuts: ShortcutRegistry::new(),
			modifiers: Modifiers::default(),
			focus_visible: false,
			pressure: None,
			is_touch: false,
			fling_velocity: None,
			input_kind: InputKind::INITIAL,
			pen: None,
			samples: Rc::default(),
			has_pen: false,
			touch_focus: None,
			content_rect: Rect::ZERO,
			window_rect: Rect::ZERO,
			safe_insets: Insets::ZERO,
			window_corners: [0.0; 4],
			clipboard: Rc::new(RefCell::new(Clipboard::local())),
			last_press: None,
			wake_at: Cell::new(None),
		}
	}

	pub fn set_clipboard_text(&self, text: impl Into<String>) {
		self.clipboard.borrow_mut().set_text(text);
	}

	pub fn clipboard_text(&self) -> Option<String> {
		self.clipboard.borrow_mut().text()
	}

	pub fn set_clipboard(&mut self, clipboard: Clipboard) {
		*self.clipboard.borrow_mut() = clipboard;
	}

	/// Runs `task`, anything a task queue takes, when `shortcut` is pressed anywhere in the window.
	pub fn register_shortcut<M, F>(&mut self, shortcut: Shortcut, task: F)
	where
		F: IntoTask<M> + Clone + Send + Sync + 'static,
	{
		self.shortcuts.register(None, shortcut, task);
	}

	/// `false` if `spec` names no shortcut.
	pub fn register_shortcut_str<M, F>(&mut self, spec: &str, task: F) -> bool
	where
		F: IntoTask<M> + Clone + Send + Sync + 'static,
	{
		let shortcut = Shortcut::parse(spec);
		let parsed = shortcut.is_some();
		if let Some(shortcut) = shortcut {
			self.register_shortcut(shortcut, task);
		}
		parsed
	}

	/// A shortcut that works while the focus is in `owner`, before the ones of the window. It goes away with the node.
	pub fn register_shortcut_in<M, F>(&mut self, owner: ObjectID, shortcut: Shortcut, task: F)
	where
		F: IntoTask<M> + Clone + Send + Sync + 'static,
	{
		self.shortcuts.register(Some(owner), shortcut, task);
	}

	pub fn clear_shortcuts(&mut self) {
		self.shortcuts.clear();
	}


	pub fn insert_root<W: Widget>(&mut self, widget: W) -> ObjectID {
		let id = self.nodes.insert(NodeData::new());
		self.widgets.insert(id, Some(Box::new(widget)));
		self.roots.push(id);
		self.needs_layout = true;
		self.needs_redraw = true;
		id
	}

	pub fn insert_root_boxed(&mut self, widget: Box<dyn Widget>) -> ObjectID {
		let id = self.nodes.insert(NodeData::new());
		self.widgets.insert(id, Some(widget));
		self.roots.push(id);
		self.needs_layout = true;
		self.needs_redraw = true;
		id
	}

	pub fn insert_child<W: Widget>(&mut self, parent: ObjectID, widget: W) -> ObjectID {
		let mut node = NodeData::new();
		node.parent = Some(parent);
		let child_id = self.nodes.insert(node);
		self.widgets.insert(child_id, Some(Box::new(widget)));

		if let Some(parent_node) = self.nodes.get_mut(parent) {
			parent_node.children.push(child_id);
		}

		self.needs_layout = true;
		self.needs_redraw = true;
		child_id
	}

	pub fn insert_child_boxed(&mut self, parent: ObjectID, widget: Box<dyn Widget>) -> ObjectID {
		let mut node = NodeData::new();
		node.parent = Some(parent);
		let child_id = self.nodes.insert(node);
		self.widgets.insert(child_id, Some(widget));

		if let Some(parent_node) = self.nodes.get_mut(parent) {
			parent_node.children.push(child_id);
		}

		self.needs_layout = true;
		self.needs_redraw = true;
		child_id
	}

	pub fn insert_overlay<W: Widget>(&mut self, target: ObjectID, widget: W) -> ObjectID {
		self.insert_overlay_boxed(target, Box::new(widget))
	}

	pub fn insert_overlay_boxed(&mut self, target: ObjectID, widget: Box<dyn Widget>) -> ObjectID {
		let old_overlay = self.nodes.get(target).and_then(|n| n.overlay);
		if let Some(old_id) = old_overlay {
			self.remove(old_id);
		}

		let mut node = NodeData::new();
		node.parent = Some(target);
		let overlay_id = self.nodes.insert(node);
		self.widgets.insert(overlay_id, Some(widget));

		if let Some(target_node) = self.nodes.get_mut(target) {
			target_node.overlay = Some(overlay_id);
		}

		self.needs_layout = true;
		self.needs_redraw = true;
		overlay_id
	}

	/// Lays `overlay` over `target`, wherever it was before. The one that `target` had is removed.
	pub fn set_overlay(&mut self, target: ObjectID, overlay: Option<ObjectID>) {
		if let Some(ov_id) = overlay {
			if ov_id == target || !self.nodes.contains_key(ov_id) || !self.nodes.contains_key(target) {
				return;
			}

			if let Some(old) = self.overlay(target).filter(|&old| old != ov_id) {
				self.remove(old);
				// It may have been a part of the old one.
				if !self.nodes.contains_key(ov_id) {
					return;
				}
			}

			// Detach overlay from roots or any previous parent
			self.roots.retain(|&r| r != ov_id);
			if let Some(prev_parent) = self.nodes.get(ov_id).and_then(|n| n.parent)
				&& let Some(pnode) = self.nodes.get_mut(prev_parent)
			{
				pnode.children.retain(|&c| c != ov_id);
				if pnode.overlay == Some(ov_id) {
					pnode.overlay = None;
				}
			}

			if let Some(ov_node) = self.nodes.get_mut(ov_id) {
				ov_node.parent = Some(target);
			}
			if let Some(target_node) = self.nodes.get_mut(target) {
				target_node.overlay = Some(ov_id);
			}
		} else if let Some(old) = self.overlay(target) {
			self.remove(old);
		}

		self.needs_layout = true;
		self.needs_redraw = true;
	}

	/// Removes the overlay of `target`.
	pub fn clear_overlay(&mut self, target: ObjectID) {
		self.set_overlay(target, None);
	}

	pub fn overlay(&self, target: ObjectID) -> Option<ObjectID> {
		self.nodes.get(target).and_then(|n| n.overlay)
	}

	pub fn remove(&mut self, id: ObjectID) {
		let (children, overlay, parent) = match self.nodes.get(id) {
			Some(node) => (node.children.clone(), node.overlay, node.parent),
			None => return,
		};

		for child in children {
			self.remove(child);
		}

		if let Some(ov_id) = overlay {
			self.remove(ov_id);
		}

		if let Some(parent_id) = parent
			&& let Some(parent_node) = self.nodes.get_mut(parent_id)
		{
			parent_node.children.retain(|&c| c != id);
			if parent_node.overlay == Some(id) {
				parent_node.overlay = None;
			}
		}

		self.roots.retain(|&r| r != id);
		self.nodes.remove(id);
		self.widgets.remove(id);
		self.shortcuts.remove_owner(id);

		if self.hovered_node == Some(id) {
			self.hovered_node = None;
		}
		if self.hovered_control == Some(id) {
			self.hovered_control = None;
		}
		if self.pressed_node == Some(id) {
			self.pressed_node = None;
		}
		if self.focused_node == Some(id) {
			self.focused_node = None;
		}

		self.needs_layout = true;
		self.needs_redraw = true;
	}


	pub fn node(&self, id: ObjectID) -> Option<&NodeData> {
		self.nodes.get(id)
	}

	pub fn node_mut(&mut self, id: ObjectID) -> Option<&mut NodeData> {
		self.forget_layout(id);
		self.nodes.get_mut(id)
	}


	pub fn children(&self, id: ObjectID) -> &[ObjectID] {
		self.nodes.get(id).map(|n| n.children.as_slice()).unwrap_or(&[])
	}

	/// Draws `id` over its siblings, whatever the order they were inserted in.
	pub fn bring_to_front(&mut self, id: ObjectID) {
		let Some(parent) = self.parent(id).and_then(|parent| self.nodes.get_mut(parent)) else { return };
		if parent.children.last() != Some(&id) {
			parent.children.retain(|&child| child != id);
			parent.children.push(id);
			self.needs_layout = true;
			self.needs_redraw = true;
		}
	}

	pub fn parent(&self, id: ObjectID) -> Option<ObjectID> {
		self.nodes.get(id).and_then(|n| n.parent)
	}

	pub fn bounds(&self, id: ObjectID) -> Rect<f32> {
		self.nodes.get(id).map(|n| n.bounds).unwrap_or(Rect::ZERO)
	}

	pub fn set_bounds(&mut self, id: ObjectID, bounds: Rect<f32>) {
		self.forget_layout(id);
		if let Some(node) = self.nodes.get_mut(id) {
			node.bounds = bounds;
		}
	}

	pub fn is_visible(&self, id: ObjectID) -> bool {
		self.nodes.get(id).map(|n| n.visible).unwrap_or(false)
	}

	pub fn set_visible(&mut self, id: ObjectID, visible: bool) {
		let changed = if let Some(node) = self.nodes.get_mut(id) {
			if node.visible != visible {
				node.visible = visible;
				true
			} else {
				false
			}
		} else {
			false
		};

		if changed {
			self.forget_layout(id);
			if !visible {
				self.clear_interaction_in_subtree(id);
			}
			self.needs_layout = true;
			self.needs_redraw = true;
		}
	}

	pub fn is_enabled(&self, id: ObjectID) -> bool {
		self.nodes.get(id).map(|n| n.enabled).unwrap_or(false)
	}

	pub fn set_enabled(&mut self, id: ObjectID, enabled: bool) {
		let changed = if let Some(node) = self.nodes.get_mut(id) {
			if node.enabled != enabled {
				node.enabled = enabled;
				true
			} else {
				false
			}
		} else {
			false
		};

		if changed {
			if !enabled {
				self.clear_interaction_in_subtree(id);
			}
			self.needs_redraw = true;
		}
	}

	fn clear_interaction_in_subtree(&mut self, id: ObjectID) {
		let (children, overlay) = if let Some(node) = self.nodes.get_mut(id) {
			node.hovered = false;
			node.pressed = false;
			node.focused = false;
			(node.children.clone(), node.overlay)
		} else {
			return;
		};

		if self.hovered_node == Some(id) {
			self.hovered_node = None;
		}
		if self.hovered_control == Some(id) {
			self.hovered_control = None;
		}
		if self.pressed_node == Some(id) {
			self.pressed_node = None;
		}
		if self.focused_node == Some(id) {
			self.focused_node = None;
		}

		for child in children {
			self.clear_interaction_in_subtree(child);
		}
		if let Some(ov_id) = overlay {
			self.clear_interaction_in_subtree(ov_id);
		}
	}

	pub fn task_queue(&self) -> TaskQueue {
		self.task_queue.clone()
	}

	pub fn push_task<M, F: IntoTask<M>>(&self, task: F) {
		self.task_queue.push(task);
	}

	pub fn process_tasks(&mut self) -> bool {
		let mut executed = false;
		let mut deferred_window_tasks = Vec::new();

		for _ in 0..64 {
			let tasks = self.task_queue.drain_all();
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
						f(self);
						self.needs_redraw = true;
						executed = true;
					}
					other @ (Task::Window(_) | Task::Theme(_) | Task::App(_)) => {
						deferred_window_tasks.push(other);
					}
				}
			}
		}

		if !deferred_window_tasks.is_empty() {
			self.task_queue.push_front_all(deferred_window_tasks);
		}

		executed
	}


	pub fn get_widget<W: Widget>(&self, id: ObjectID) -> Option<&W> {
		self
			.widgets
			.get(id)
			.and_then(|w| w.as_ref())
			.and_then(|w| w.as_any().downcast_ref::<W>())
	}

	pub fn get_widget_mut<W: Widget>(&mut self, id: ObjectID) -> Option<&mut W> {
		self.forget_layout(id);
		self
			.widgets
			.get_mut(id)
			.and_then(|w| w.as_mut())
			.and_then(|w| w.as_any_mut().downcast_mut::<W>())
	}


	// Languages

	/// Gives the property the text with this key, now and after each change of the language. It is set before the next frame.
	pub fn bind_text(&mut self, id: ObjectID, property: impl Into<String>, key: impl Into<String>) {
		self.bind_translated(id, property, PropertyValue::Translated(key.into()));
		self.texts_pending = true;
		self.needs_redraw = true;
	}

	/// Sets `value`, which holds [`PropertyValue::Translated`], again after each change of the language.
	pub fn bind_translated(&mut self, id: ObjectID, property: impl Into<String>, value: PropertyValue) {
		let Some(node) = self.nodes.get_mut(id) else { return };
		let property = property.into();
		node.translated.retain(|(known, _)| *known != property);
		node.translated.push((property, value));
	}

	/// Leaves the property as it is from now on. Do this before setting another text than the translated one.
	pub fn unbind_text(&mut self, id: ObjectID, property: &str) {
		if let Some(node) = self.nodes.get_mut(id) {
			node.translated.retain(|(known, _)| known != property);
		}
	}

	pub(crate) fn has_pending_texts(&self) -> bool {
		self.texts_pending
	}

	/// Gives all widgets their texts in the current language.
	pub fn translate(&mut self, theme: &Theme) {
		self.texts_pending = false;
		let ids: Vec<_> = self.nodes.iter().filter(|(_, node)| !node.translated.is_empty()).map(|(id, _)| id).collect();
		for id in ids {
			let bound = std::mem::take(&mut self.nodes[id].translated);
			for (property, value) in &bound {
				let Some(value) = value.translated() else { continue };
				if property == "accessible_name" {
					self.set_accessible_name(id, value.as_str().unwrap_or_default());
				} else if let Some(Some(widget)) = self.widgets.get_mut(id)
					&& let Err(e) = widget.set_property(property, &value, &PropertyCtx { theme })
				{
					nimbus_warn!("The text of '{property}' on '{}' was not set: {e:?}", widget.name());
				}
			}
			if let Some(Some(widget)) = self.widgets.get_mut(id) {
				widget.finish_properties();
			}
			self.nodes[id].translated = bound;
		}
		// The widgets have texts of their own, too.
		self.needs_layout = true;
		self.needs_redraw = true;
	}


	// Layout Pass

	pub fn layout_all(&mut self, window_size: Vec2<f32>) {
		self.layout_in_rect(Rect::new(0.0, 0.0, window_size.x, window_size.y));
	}

	pub fn layout_in_rect(&mut self, rect: Rect<f32>) {
		self.layout_in_window(rect, Insets::ZERO, false);
	}

	/// Lays out inside of what `insets` leave of `window`. With `edge_to_edge` the content gets all of
	/// `window`, and [`Self::safe_insets`] tells it what to keep clear.
	pub fn layout_in_window(&mut self, window: Rect<f32>, insets: Insets, edge_to_edge: bool) {
		for node in self.nodes.values_mut() {
			node.laid_out = None;
		}
		self.lay_out(window, insets, edge_to_edge);
	}

	/// Whether something asked for a layout since the last one.
	pub fn wants_layout(&self) -> bool {
		self.needs_layout || self.wants_layout
	}

	/// Lays out what changed since the last time, and everything if the window or [`Self::needs_layout`] did.
	pub fn update_layout(&mut self, window: Rect<f32>, insets: Insets, edge_to_edge: bool) {
		let before = (self.window_rect, self.content_rect, self.safe_insets);
		self.place_content(window, insets, edge_to_edge);
		if self.needs_layout || before != (self.window_rect, self.content_rect, self.safe_insets) {
			self.layout_in_window(window, insets, edge_to_edge);
		} else {
			self.lay_out(window, insets, edge_to_edge);
		}
		self.needs_layout = false;
	}

	/// The widget has to be laid out again, and those that it is in.
	fn forget_layout(&mut self, id: ObjectID) {
		let mut next = Some(id);
		while let Some(node) = next.and_then(|id| self.nodes.get_mut(id)) {
			node.laid_out = None;
			next = node.parent;
			for follower in node.followers.clone() {
				// One that is forgotten already ends this, also when two follow each other.
				if self.nodes.get(follower).is_some_and(|node| node.laid_out.is_some()) {
					self.forget_layout(follower);
				}
			}
		}
	}

	/// The widgets that asked for a layout as they were drawn get it with the next frame.
	pub(crate) fn take_drawn_wishes(&mut self) {
		for id in std::mem::take(self.drawn_wishes.get_mut()) {
			self.forget_layout(id);
			self.wants_layout = true;
		}
	}

	fn lay_out(&mut self, window: Rect<f32>, insets: Insets, edge_to_edge: bool) {
		self.place_content(window, insets, edge_to_edge);
		self.wants_layout = false;
		self.layout_roots(self.content_rect);
	}

	fn place_content(&mut self, window: Rect<f32>, insets: Insets, edge_to_edge: bool) {
		self.window_rect = window;
		(self.content_rect, self.safe_insets) = if edge_to_edge {
			(window, insets)
		} else {
			(insets.shrink(window), Insets::ZERO)
		};
	}

	/// Where the widgets are laid out.
	pub fn content_rect(&self) -> Rect<f32> {
		self.content_rect
	}

	/// The whole window, also the part under the system bars.
	pub fn window_rect(&self) -> Rect<f32> {
		self.window_rect
	}

	/// Radii of the screen's round corners that lie in the window: top left, top right, bottom right and bottom left.
	/// Zero where the screen has none, and on desktops.
	pub fn window_corners(&self) -> [f32; 4] {
		self.window_corners
	}

	pub(crate) fn set_window_corners(&mut self, radii: [f32; 4]) {
		self.window_corners = radii;
	}

	/// What the system covers of [`Self::content_rect`]: zero unless the window is edge to edge. During the layout of a widget
	/// that does not reach all edges, such as the page beside a navigation rail, it may be less; see
	/// [`LayoutCtx::layout_child_with_insets`].
	pub fn safe_insets(&self) -> Insets {
		self.safe_insets
	}

	pub(crate) fn layout_node_with_insets(&mut self, id: ObjectID, constraints: BoxConstraints, insets: Insets) -> Vec2<f32> {
		let around = std::mem::replace(&mut self.safe_insets, insets);
		let size = self.layout_node(id, constraints);
		self.safe_insets = around;
		size
	}

	/// How far something may draw that covers `bounds`: under the system bars too when that is the whole page.
	pub fn reach(&self, bounds: Rect<f32>) -> Rect<f32> {
		let near = |a: Vec2<f32>, b: Vec2<f32>| (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5;
		if near(bounds.min, self.content_rect.min) && near(bounds.max, self.content_rect.max) {
			self.window_rect
		} else {
			bounds
		}
	}

	fn layout_roots(&mut self, rect: Rect<f32>) {
		let roots = self.roots.clone();
		let area_size = rect.size();
		let default_constraints = BoxConstraints::tight(area_size);
		for root_id in roots {
			let target_origin = if let Some(anchor) = self.anchor(root_id) {
				let constraints = anchor.child_constraints(area_size);
				let size = self.layout_node(root_id, constraints);
				rect.min + anchor.position(area_size, size)
			} else {
				self.layout_node(root_id, default_constraints);
				rect.min
			};
			let old_origin = self.nodes.get(root_id).map(|n| n.bounds.min).unwrap_or(Vec2::ZERO);
			let delta = target_origin - old_origin;
			if delta.x.abs() > f32::EPSILON || delta.y.abs() > f32::EPSILON {
				self.offset_subtree(root_id, delta);
			}
		}
	}

	pub fn layout_node(&mut self, id: ObjectID, constraints: BoxConstraints) -> Vec2<f32> {
		if !self.is_visible(id) {
			self.collapse(id);
			return Vec2::ZERO;
		}
		if let Some((before, insets, size)) = self.nodes[id].laid_out
			&& before == constraints
			&& insets == self.safe_insets
		{
			return size;
		}
		// What changes from here on, such as a child that this widget changes, counts for the next time.
		self.nodes[id].laid_out = Some((constraints, self.safe_insets, Vec2::ZERO));

		let all_children = self.children(id).to_vec();
		for child_id in all_children {
			if !self.is_visible(child_id) {
				self.collapse(child_id);
			}
		}

		let mut widget = match self.widgets.get_mut(id).and_then(|w| w.take()) {
			Some(w) => w,
			None => return Vec2::ZERO,
		};

		let mut ctx = LayoutCtx { tree: self, node_id: id };

		let desired_size = widget.layout(&mut ctx, constraints);
		let final_size = constraints.constrain(desired_size);

		if let Some(node) = self.nodes.get_mut(id) {
			node.bounds = Rect::new(node.bounds.x(), node.bounds.y(), final_size.x, final_size.y);
			if let Some((.., size)) = &mut node.laid_out {
				*size = final_size;
			}
		}

		self.widgets.insert(id, Some(widget));

		if let Some(ov_id) = self.nodes.get(id).and_then(|n| n.overlay) {
			if self.is_visible(ov_id) {
				if let Some(anchor) = self.anchor(ov_id) {
					let ov_constraints = anchor.child_constraints(final_size);
					let ov_size = self.layout_node(ov_id, ov_constraints);
					let ov_pos = anchor.position(final_size, ov_size);
					self.set_child_position(id, ov_id, ov_pos);
				} else {
					let ov_constraints = BoxConstraints::tight(final_size);
					self.layout_node(ov_id, ov_constraints);
					self.set_child_position(id, ov_id, Vec2::ZERO);
				}
			} else {
				self.collapse(ov_id);
			}
		}

		final_size
	}

	fn collapse(&mut self, id: ObjectID) {
		if let Some(node) = self.nodes.get_mut(id) {
			node.bounds = Rect::new(node.bounds.x(), node.bounds.y(), 0.0, 0.0);
			node.laid_out = None;
		}
	}

	pub fn set_child_position(&mut self, parent_id: ObjectID, child_id: ObjectID, local_pos: Vec2<f32>) {
		let parent_origin = self.nodes.get(parent_id).map(|p| p.bounds.min).unwrap_or(Vec2::ZERO);

		let new_origin = parent_origin + local_pos;
		let old_origin = self.nodes.get(child_id).map(|c| c.bounds.min).unwrap_or(Vec2::ZERO);

		let delta = new_origin - old_origin;
		self.offset_subtree(child_id, delta);
	}

	fn offset_subtree(&mut self, id: ObjectID, delta: Vec2<f32>) {
		if let Some(node) = self.nodes.get_mut(id) {
			node.bounds.min += delta;
			node.bounds.max += delta;
			let children = node.children.clone();
			let overlay = node.overlay;
			for child in children {
				self.offset_subtree(child, delta);
			}
			if let Some(ov_id) = overlay {
				self.offset_subtree(ov_id, delta);
			}
		}
	}


	pub fn set_clip_children(&mut self, id: ObjectID, clip: bool) {
		if let Some(node) = self.nodes.get_mut(id) {
			node.clip_children = clip;
		}
	}

	pub fn anchor(&self, id: ObjectID) -> Option<crate::node::Anchor> {
		self.nodes.get(id).and_then(|n| n.anchor)
	}

	pub fn set_anchor(&mut self, id: ObjectID, anchor: Option<crate::node::Anchor>) {
		let changed = if let Some(node) = self.nodes.get_mut(id) {
			if node.anchor != anchor {
				node.anchor = anchor;
				true
			} else {
				false
			}
		} else {
			false
		};

		if changed {
			self.needs_layout = true;
			self.needs_redraw = true;
		}
	}

	// Draw Pass

	/// The color of the first root that fills the window.
	pub(crate) fn page_color(&self, theme: &Theme) -> Option<Color> {
		self
			.roots
			.iter()
			.filter(|&&id| self.is_visible(id) && self.reach(self.bounds(id)) == self.window_rect)
			.find_map(|&id| self.widgets.get(id)?.as_ref()?.background_color(theme))
			.filter(|color| color.a >= 1.0)
	}

	pub fn draw(&self, canvas: &mut Canvas2D, theme: &Theme) -> (bool, bool) {
		self.wake_at.set(None);
		self.drawn_wishes.borrow_mut().clear();
		let redraw_requested = std::cell::Cell::new(false);
		let layout_requested = std::cell::Cell::new(false);
		for &root_id in &self.roots {
			self.draw_node(root_id, canvas, theme, &redraw_requested, &layout_requested);
		}
		if let Some(session) = &self.drag_session {
			session.draw_preview(canvas, theme);
		}
		(redraw_requested.get(), layout_requested.get())
	}

	fn draw_node(
		&self,
		id: ObjectID,
		canvas: &mut Canvas2D,
		theme: &Theme,
		redraw_requested: &std::cell::Cell<bool>,
		layout_requested: &std::cell::Cell<bool>,
	) {
		let node = match self.nodes.get(id) {
			Some(n) if n.visible => n,
			_ => return,
		};

		let wish = std::cell::Cell::new(false);
		let draw_children = if let Some(Some(widget)) = self.widgets.get(id) {
			let ctx = DrawCtx {
				node_id: id,
				bounds: node.bounds,
				theme,
				hovered: node.hovered,
				pressed: node.pressed,
				focused: node.focused,
				focus_visible: self.focus_visible,
				redraw_requested,
				layout_requested: &wish,
				wake_at: &self.wake_at,
			};
			widget.draw(&ctx, canvas);
			widget.should_draw_children()
		} else {
			true
		};

		if draw_children {
			if node.clip_children {
				canvas.push_clip(node.bounds);
			}
			let transform = self.widgets.get(id).and_then(|w| w.as_ref()).and_then(|w| w.children_transform());
			if let Some((origin, scale, offset)) = transform {
				canvas.push_transform(origin, scale, offset);
			}

			for &child_id in &node.children {
				let c_tf = self.widgets.get(id).and_then(|w| w.as_ref()).and_then(|w| w.child_transform(child_id));
				if let Some((origin, scale, offset)) = c_tf {
					canvas.push_transform(origin, scale, offset);
				}
				let corners = self.widgets.get(id).and_then(|w| w.as_ref()).and_then(|w| w.child_corners(child_id));
				if let Some(radii) = corners {
					canvas.push_round_clip(self.bounds(child_id), radii);
				}
				self.draw_node(child_id, canvas, theme, redraw_requested, layout_requested);
				if corners.is_some() {
					canvas.pop_round_clip();
				}
				if c_tf.is_some() {
					canvas.pop_transform();
				}
			}

			if transform.is_some() {
				canvas.pop_transform();
			}
			if node.clip_children {
				canvas.pop_clip();
			}
		}

		if let Some(Some(widget)) = self.widgets.get(id) {
			let ctx = DrawCtx {
				node_id: id,
				bounds: node.bounds,
				theme,
				hovered: node.hovered,
				pressed: node.pressed,
				focused: node.focused,
				focus_visible: self.focus_visible,
				redraw_requested,
				layout_requested: &wish,
				wake_at: &self.wake_at,
			};
			widget.draw_foreground(&ctx, canvas);
			if node.focused && self.focus_visible && !widget.draws_focus() {
				let b = node.bounds;
				let ring = Rect::new(
					b.x() - FOCUS_RING_GAP,
					b.y() - FOCUS_RING_GAP,
					b.width() + FOCUS_RING_GAP * 2.0,
					b.height() + FOCUS_RING_GAP * 2.0,
				);
				let ring = RectShape::new(ring, Color::TRANSPARENT)
					.border(theme.monet[MonetRole::OnSurface], theme.stroke.thick)
					.radius(theme.radius.large.min(ring.height() * 0.5));
				canvas.draw(ring);
			}
		}

		if wish.get() {
			layout_requested.set(true);
			self.drawn_wishes.borrow_mut().push(id);
		}

		if let Some(overlay_id) = node.overlay {
			canvas.push_clip(self.reach(node.bounds));
			self.draw_node(overlay_id, canvas, theme, redraw_requested, layout_requested);
			canvas.pop_clip();
		}
	}


	/// When to draw again although nothing happens.
	pub(crate) fn wake_at(&self) -> Option<Instant> {
		self.wake_at.get()
	}

	/// Takes the wake-up time if it has passed.
	pub(crate) fn wake_up(&mut self, now: Instant) -> bool {
		let due = self.wake_at.get().is_some_and(|at| at <= now);
		if due {
			self.wake_at.set(None);
		}
		due
	}


	// Focus

	pub fn set_focus(&mut self, id: Option<ObjectID>) {
		let mut redraw_requested = true;
		let mut layout_requested = false;
		self.move_focus(id, &mut redraw_requested, &mut layout_requested);
	}

	/// Moves the focus to the next or the previous widget that Tab stops at.
	pub fn focus_next(&mut self, forward: bool) -> bool {
		let order = self.reachable();
		let start = self.focused_node.and_then(|id| order.iter().position(|&n| n == id));
		let len = order.len();
		let next = (0..len)
			.map(|i| match (forward, start) {
				(true, Some(s)) => (s + 1 + i) % len,
				(true, None) => i,
				(false, Some(s)) => (s + len - 1 - i) % len,
				(false, None) => len - 1 - i,
			})
			.map(|i| order[i])
			.find(|&id| self.is_focusable(id));
		let Some(next) = next else {
			return false;
		};
		self.focus_visible = true;
		self.set_focus(Some(next));
		self.reveal(next);
		true
	}

	/// Scrolls the parents of `id` until it is in view, or the line with the caret of one with much more than a text field.
	pub fn reveal(&mut self, id: ObjectID) {
		let bounds = self.bounds(id);
		let caret = self.widgets.get(id).and_then(|w| w.as_ref()?.text_selection()).map(|s| s.end);
		let caret = caret.filter(|line| bounds.height() > line.height() * 4.0 && bounds.contains_point(line.center()));
		let target = caret.unwrap_or(bounds);
		let mut parent = self.parent(id);
		while let Some(p) = parent {
			let bounds = self.bounds(p);
			self.with_widget(p, &mut false, &mut false, |widget, ctx| widget.reveal(ctx, bounds, target));
			parent = self.parent(p);
		}
	}

	fn move_focus(&mut self, id: Option<ObjectID>, redraw_requested: &mut bool, layout_requested: &mut bool) {
		let previous = self.focused_node;
		if previous == id {
			return;
		}
		*redraw_requested = true;
		if let Some(previous) = previous {
			if let Some(node) = self.nodes.get_mut(previous) {
				node.focused = false;
			}
			self.focused_node = None;
			self.send_event(previous, &InputEvent::FocusLost, redraw_requested, layout_requested);
		}
		if let Some(id) = id
			&& let Some(node) = self.nodes.get_mut(id)
		{
			node.focused = true;
			self.focused_node = Some(id);
			self.send_event(id, &InputEvent::FocusGained, redraw_requested, layout_requested);
		}
	}

	pub(crate) fn is_focusable(&self, id: ObjectID) -> bool {
		self.widgets.get(id).and_then(|w| w.as_ref()).is_some_and(|w| w.focusable())
	}

	/// The nodes a user can get to, in the order of Tab.
	pub(crate) fn reachable(&self) -> Vec<ObjectID> {
		let mut order = Vec::new();
		for &root in &self.roots {
			self.collect_reachable(root, true, &mut order);
		}
		order
	}

	/// Like [`reachable`](Self::reachable), with those that are not enabled.
	#[cfg(all(feature = "accessibility", any(target_os = "linux", target_os = "windows")))]
	pub(crate) fn shown(&self) -> Vec<ObjectID> {
		let mut order = Vec::new();
		for &root in &self.roots {
			self.collect_reachable(root, false, &mut order);
		}
		order
	}

	/// The nodes a user can get to, parents first. An overlay hides what it covers.
	fn collect_reachable(&self, id: ObjectID, only_enabled: bool, out: &mut Vec<ObjectID>) {
		let Some(node) = self.nodes.get(id) else { return };
		if !node.visible || (only_enabled && !node.enabled) {
			return;
		}
		if let Some(overlay) = node.overlay
			&& self.nodes.get(overlay).is_some_and(|ov| ov.visible && ov.enabled)
		{
			self.collect_reachable(overlay, only_enabled, out);
			return;
		}
		out.push(id);
		// Such as those of a closed `Collapsible`.
		if self.widgets.get(id).and_then(|w| w.as_ref()).is_some_and(|w| !w.should_draw_children()) {
			return;
		}
		for &child in &node.children {
			self.collect_reachable(child, only_enabled, out);
		}
	}

	pub(crate) fn focus_path(&self) -> Vec<ObjectID> {
		std::iter::successors(self.focused_node, |&id| self.parent(id)).collect()
	}

	fn run_shortcut(&mut self, pressed: &Shortcut, redraw_requested: &mut bool, layout_requested: &mut bool) -> bool {
		if let Some(task) = self.shortcuts.find(pressed, &self.focus_path()) {
			self.task_queue.push_raw(task);
			return true;
		}
		let order = self.reachable();
		order.into_iter().any(|id| {
			let response = self.with_widget(id, redraw_requested, layout_requested, |widget, ctx| {
				widget.handle_shortcut(ctx, pressed)
			});
			response == Some(EventResponse::Handled)
		})
	}

	/// Presses `shortcut` in the focused text field, as a menu item that shows it does. `false` if there is no such
	/// field or it has no such command.
	pub fn command_text_input(&mut self, shortcut: &Shortcut) -> bool {
		if !shortcut.modifiers.blocks_text() || !self.focused_accepts_text_input() {
			return false;
		}
		let event = InputEvent::Key {
			key_name: shortcut.key.clone(),
			text: None,
			pressed: true,
		};
		let (mut redraw, mut layout) = (false, false);
		let held = std::mem::replace(&mut self.modifiers, shortcut.modifiers);
		let handled = self
			.focused_node
			.is_some_and(|id| self.send_event(id, &event, &mut redraw, &mut layout) == EventResponse::Handled);
		self.modifiers = held;
		self.needs_redraw |= redraw;
		self.wants_layout |= layout;
		handled
	}

	fn count_press(&mut self, button: MouseButton, position: Vec2<f32>) -> u32 {
		let at = Instant::now();
		let distance = if self.is_touch { MULTI_TAP_DISTANCE } else { MULTI_CLICK_DISTANCE };
		let count = match &self.last_press {
			Some(last)
				if last.button == button
					&& at.duration_since(last.at) < MULTI_CLICK_TIME
					&& (position - last.position).length() < distance =>
			{
				last.count % 3 + 1
			}
			_ => 1,
		};
		self.last_press = Some(Press {
			button,
			at,
			position,
			count,
		});
		count
	}


	// Event & Hit-Testing Pass

	pub fn active_cursor(&self) -> Cursor {
		if let Some(session) = &self.drag_session
			&& session.active
		{
			return if session.effect != DropEffect::None {
				Cursor::Grabbing
			} else {
				Cursor::NotAllowed
			};
		}

		if let Some(pressed_id) = self.pressed_node
			&& let Some(Some(widget)) = self.widgets.get(pressed_id)
		{
			let c = widget.cursor();
			if c != Cursor::Default {
				return c;
			}
		}

		let mut current = self.hovered_node;
		while let Some(id) = current {
			if let Some(Some(widget)) = self.widgets.get(id) {
				let c = widget.cursor();
				if c != Cursor::Default {
					return c;
				}
			}
			current = self.nodes.get(id).and_then(|n| n.parent);
		}

		Cursor::Default
	}

	pub fn hit_test(&self, pos: Vec2<f32>) -> Option<ObjectID> {
		for &root_id in self.roots.iter().rev() {
			if let Some(hit) = self.hit_test_node(root_id, pos) {
				return Some(hit);
			}
		}
		None
	}

	fn hit_test_node(&self, id: ObjectID, pos: Vec2<f32>) -> Option<ObjectID> {
		let node = self.nodes.get(id)?;
		if !node.visible || !node.enabled {
			return None;
		}

		if let Some(overlay_id) = node.overlay
			&& let Some(ov_node) = self.nodes.get(overlay_id)
			&& ov_node.visible
			&& ov_node.enabled
		{
			if !node.bounds.contains_point(pos) {
				return None;
			}
			return self.hit_test_node(overlay_id, pos).or(Some(overlay_id));
		}

		if node.clip_children && !node.bounds.contains_point(pos) {
			return None;
		}

		for &child_id in node.children.iter().rev() {
			if let Some(hit) = self.hit_test_node(child_id, pos) {
				return Some(hit);
			}
		}

		let widget = self.widgets.get(id).and_then(|w| w.as_ref());
		if node.bounds.contains_point(pos) && widget.is_none_or(|w| w.is_hit(node.bounds, pos)) {
			return Some(id);
		}

		None
	}

	pub fn dispatch_pointer_move(&mut self, pos: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		if let Some(session) = &mut self.drag_session {
			session.pointer = pos;
			if !session.active {
				let d = pos - session.origin;
				if (d.x * d.x + d.y * d.y).sqrt() >= DRAG_THRESHOLD_PX {
					session.active = true;
					redraw_requested = true;
				}
			}
			if session.active {
				self.update_drag_hover(pos, &mut redraw_requested, &mut layout_requested);
				redraw_requested = true;
				if !self.task_queue.is_empty() && self.process_tasks() {
					redraw_requested = true;
				}
				if layout_requested {
					self.wants_layout = true;
				}
				if redraw_requested {
					self.needs_redraw = true;
				}
				return true;
			}
		}

		let hit_target = self.hit_test(pos);

		if hit_target != self.hovered_node {
			if let Some(old_id) = self.hovered_node {
				if let Some(node) = self.nodes.get_mut(old_id) {
					node.hovered = false;
				}
				self.send_event(old_id, &InputEvent::PointerLeft, &mut redraw_requested, &mut layout_requested);
			}

			if let Some(new_id) = hit_target {
				if let Some(node) = self.nodes.get_mut(new_id) {
					node.hovered = true;
				}
				self.send_event(new_id, &InputEvent::PointerEntered, &mut redraw_requested, &mut layout_requested);
			}

			self.hovered_node = hit_target;
			redraw_requested = true;
		}
		self.hover_control(hit_target);

		if let Some(target) = self.hovered_node {
			self.send_event(
				target,
				&InputEvent::PointerMoved { position: pos },
				&mut redraw_requested,
				&mut layout_requested,
			);
		}

		if let Some(pressed) = self.pressed_node
			&& Some(pressed) != self.hovered_node
		{
			self.send_event(
				pressed,
				&InputEvent::PointerMoved { position: pos },
				&mut redraw_requested,
				&mut layout_requested,
			);
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}

		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		redraw_requested || layout_requested
	}


	pub fn dispatch_pointer_button(&mut self, button: MouseButton, state: ButtonState, pos: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		match state {
			ButtonState::Pressed => {
				self.count_press(button, pos);
				self.focus_visible = false;
				let hit = self.hit_test(pos);
				let focused = self.focused_node;
				let mut handled_target = None;
				let mut curr = hit;
				while let Some(id) = curr {
					let resp = self.send_event(
						id,
						&InputEvent::PointerButton {
							button,
							state,
							position: pos,
						},
						&mut redraw_requested,
						&mut layout_requested,
					);
					if resp == EventResponse::Handled {
						handled_target = Some(id);
						break;
					}
					curr = self.nodes.get(id).and_then(|n| n.parent);
				}

				let target_opt = handled_target.or(hit);
				let widget = target_opt.and_then(|id| self.widgets.get(id)).and_then(|w| w.as_ref());
				// What the press opened, such as a menu, may have taken the focus already.
				if self.focused_node == focused && widget.is_none_or(|w| w.takes_focus_on_press()) {
					if self.is_touch {
						self.touch_focus = Some((focused, target_opt));
					} else {
						self.move_focus(target_opt, &mut redraw_requested, &mut layout_requested);
					}
				}
				self.is_press_taken = handled_target.is_some();
				if let Some(target) = target_opt {
					self.release_control();
					if let Some(node) = self.nodes.get_mut(target) {
						node.pressed = button == MouseButton::Left;
					}
					if button == MouseButton::Left && !self.is_press_taken {
						self.pressed_control = self.control_at(target);
						if let Some(node) = self.pressed_control.and_then(|id| self.nodes.get_mut(id)) {
							node.pressed = true;
						}
					}
					self.pressed_node = Some(target);
					redraw_requested = true;
				}
			}

			ButtonState::Released => {
				let touch_focus = self.touch_focus.take();
				redraw_requested |= self.release_control();
				if button == MouseButton::Left
					&& let Some(session) = self.drag_session.take()
					&& session.active
				{
					let mut accepted = false;
					if let Some(target) = session.current_target {
						if session.effect != DropEffect::None {
							self.send_event(
								target,
								&InputEvent::Drop {
									position: pos,
									payload: session.payload.clone(),
								},
								&mut redraw_requested,
								&mut layout_requested,
							);
							accepted = true;
						} else {
							self.send_event(target, &InputEvent::DragLeave, &mut redraw_requested, &mut layout_requested);
						}
					}
					if let Some(source) = session.source {
						self.send_event(
							source,
							&InputEvent::DragEnded {
								accepted,
								effect: if accepted { session.effect } else { DropEffect::None },
							},
							&mut redraw_requested,
							&mut layout_requested,
						);
					}
					if let Some(pressed) = self.pressed_node.take()
						&& let Some(node) = self.nodes.get_mut(pressed)
					{
						node.pressed = false;
					}
					redraw_requested = true;

					if !self.task_queue.is_empty() && self.process_tasks() {
						redraw_requested = true;
					}
					if layout_requested {
						self.wants_layout = true;
					}
					if redraw_requested {
						self.needs_redraw = true;
					}
					return true;
				}

				if let Some((was, target)) = touch_focus
					&& self.focused_node == was
					&& target.is_none_or(|id| self.bounds(id).contains_point(pos))
				{
					self.move_focus(target, &mut redraw_requested, &mut layout_requested);
				}

				if let Some(target) = self.pressed_node.take() {
					if let Some(node) = self.nodes.get_mut(target) {
						node.pressed = false;
					}

					self.send_event(
						target,
						&InputEvent::PointerButton {
							button,
							state,
							position: pos,
						},
						&mut redraw_requested,
						&mut layout_requested,
					);

					if button == MouseButton::Left {
						self.click(target, pos, &mut redraw_requested, &mut layout_requested);
					}

					redraw_requested = true;
				}
			}
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}

		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		redraw_requested || layout_requested
	}


	/// The press on `target` ended at `pos`. Who took the press gets the click; else it goes up until someone handles it, so that
	/// a card is clicked on the texts in it but not on a button in it.
	fn click(&mut self, target: ObjectID, pos: Vec2<f32>, redraw_requested: &mut bool, layout_requested: &mut bool) {
		let Some(hit) = self.hit_test(pos) else { return };
		let click = InputEvent::Click { position: pos };
		if self.is_press_taken {
			if std::iter::successors(Some(hit), |&id| self.parent(id)).any(|id| id == target) {
				self.send_event(target, &click, redraw_requested, layout_requested);
			}
			return;
		}
		let start = if hit == target {
			Some(target)
		} else {
			// From one text of a card to the next is still on the card, but from a button to what is beside it is not.
			self.control_at(target).filter(|&control| self.control_at(hit) == Some(control))
		};
		self.send_up(start, &click, redraw_requested, layout_requested);
	}

	/// Sends the event to the widget and then to its parents, until one of them handles it. That one is returned.
	fn send_up(
		&mut self,
		start: Option<ObjectID>,
		event: &InputEvent,
		redraw_requested: &mut bool,
		layout_requested: &mut bool,
	) -> Option<ObjectID> {
		let mut next = start;
		while let Some(id) = next {
			next = self.parent(id);
			if self.send_event(id, event, redraw_requested, layout_requested) == EventResponse::Handled {
				return Some(id);
			}
		}
		None
	}

	/// The widget that a user means at `id`: the nearest one that can have the focus.
	fn control_at(&self, id: ObjectID) -> Option<ObjectID> {
		std::iter::successors(Some(id), |&id| self.parent(id)).find(|&id| self.is_focusable(id))
	}

	fn hover_control(&mut self, hit: Option<ObjectID>) {
		let control = hit.and_then(|id| self.control_at(id));
		if control == self.hovered_control {
			return;
		}
		if let Some(node) = self.hovered_control.and_then(|id| self.nodes.get_mut(id)) {
			node.hovered = false;
		}
		if let Some(node) = control.and_then(|id| self.nodes.get_mut(id)) {
			node.hovered = true;
		}
		self.hovered_control = control;
		self.needs_redraw = true;
	}

	/// Whether there was a control that is no longer pressed.
	fn release_control(&mut self) -> bool {
		let Some(control) = self.pressed_control.take() else { return false };
		if let Some(node) = self.nodes.get_mut(control) {
			node.pressed = false;
		}
		true
	}

	pub fn dispatch_key(&mut self, event: &InputEvent) -> bool {
		self.send_key(event).1
	}

	/// Whether something took the key, and whether anything has to be drawn or laid out.
	pub(crate) fn send_key(&mut self, event: &InputEvent) -> (EventResponse, bool) {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		if self.drag_session.as_ref().is_some_and(|s| s.active)
			&& matches!(event, InputEvent::Key { key_name, pressed: true, .. } if key_name == "Escape")
		{
			self.cancel_drag(&mut redraw_requested, &mut layout_requested);
			if !self.task_queue.is_empty() && self.process_tasks() {
				redraw_requested = true;
			}
			if layout_requested {
				self.wants_layout = true;
			}
			if redraw_requested {
				self.needs_redraw = true;
			}
			return (EventResponse::Handled, true);
		}

		let pressed = match event {
			InputEvent::Key { key_name, pressed, .. } if !self.modifiers.update_from_key_name(key_name, *pressed) && *pressed => {
				Some(Shortcut::new(self.modifiers, key_name))
			}
			_ => None,
		};
		// A text field has its own commands and takes plain characters; elsewhere a shortcut with a modifier comes first.
		let shortcut_first = self.modifiers.blocks_text() && !self.focused_accepts_text_input();
		let mut handled = shortcut_first
			&& pressed
				.as_ref()
				.is_some_and(|p| self.run_shortcut(p, &mut redraw_requested, &mut layout_requested));
		if !handled {
			handled = self
				.focus_path()
				.into_iter()
				.any(|id| self.send_event(id, event, &mut redraw_requested, &mut layout_requested) == EventResponse::Handled);
		}
		if let Some(pressed) = pressed.filter(|_| !handled) {
			if !shortcut_first {
				handled = self.run_shortcut(&pressed, &mut redraw_requested, &mut layout_requested);
			}
			if !handled && pressed.key == "Tab" && !self.modifiers.blocks_text() {
				redraw_requested |= self.focus_next(!self.modifiers.shift);
			}
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}

		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		let response = if handled { EventResponse::Handled } else { EventResponse::Ignored };
		(response, redraw_requested || layout_requested)
	}


	pub fn dispatch_pointer_scroll(&mut self, pos: Vec2<f32>, delta: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		let hit = self.hit_test(pos);
		let mut curr = hit;

		while let Some(target) = curr {
			let resp = self.send_event(
				target,
				&InputEvent::PointerScroll { delta },
				&mut redraw_requested,
				&mut layout_requested,
			);

			if resp == EventResponse::Handled {
				redraw_requested = true;
				break;
			}

			curr = self.nodes.get(target).and_then(|n| n.parent);
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}

		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		redraw_requested || layout_requested
	}

	pub fn dispatch_touch_pinch(&mut self, center: Vec2<f32>, scale_delta: f32, rotation_delta: f32, pan_delta: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		let mut curr = self.hit_test(center);
		while let Some(target) = curr {
			let resp = self.send_event(
				target,
				&InputEvent::TouchPinch {
					center,
					scale_delta,
					rotation_delta,
					pan_delta,
				},
				&mut redraw_requested,
				&mut layout_requested,
			);
			if resp == EventResponse::Handled {
				redraw_requested = true;
				break;
			}
			curr = self.nodes.get(target).and_then(|n| n.parent);
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}

		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		redraw_requested || layout_requested
	}

	/// The pressed text field gets the focus and no longer the pointer, when a pen can write into it.
	pub(crate) fn take_handwriting(&mut self) -> Option<ObjectID> {
		let id = self.pressed_node?;
		self.widgets.get(id)?.as_ref().filter(|widget| widget.takes_handwriting())?;
		let (mut redraw, mut layout) = (true, false);
		self.touch_focus = None;
		self.move_focus(Some(id), &mut redraw, &mut layout);
		self.cancel_pressed();
		self.wants_layout |= layout;
		self.needs_redraw = true;
		Some(id)
	}

	pub(crate) fn dispatch_long_press(&mut self, position: Vec2<f32>) -> bool {
		let Some(id) = self.pressed_node.filter(|_| self.drag_session.is_none()) else { return false };
		let (mut redraw, mut layout) = (false, false);
		let event = InputEvent::LongPress { position };
		let taker = if self.is_press_taken {
			(self.send_event(id, &event, &mut redraw, &mut layout) == EventResponse::Handled).then_some(id)
		} else {
			self.send_up(Some(id), &event, &mut redraw, &mut layout)
		};
		let handled = taker.is_some();
		if let Some(taker) = taker {
			if taker != id {
				if let Some(node) = self.nodes.get_mut(id) {
					node.pressed = false;
				}
				if let Some(node) = self.nodes.get_mut(taker) {
					node.pressed = true;
				}
				self.pressed_node = Some(taker);
			}
			self.is_press_taken = true;
			self.touch_focus = None;
			self.move_focus(Some(taker), &mut redraw, &mut layout);
		}
		self.wants_layout |= layout;
		self.needs_redraw |= redraw | handled;
		handled
	}

	/// The selection of the focused field, as far as its parents let it show.
	pub(crate) fn text_selection(&self) -> Option<TextSelection> {
		let id = self.focused_node?;
		let mut selection = self.widgets.get(id)?.as_ref()?.text_selection()?;
		for parent in self.focus_path().into_iter().skip(1) {
			if self.nodes.get(parent).is_some_and(|n| n.clip_children) {
				selection.area = selection.area.intersection(&self.bounds(parent))?;
			}
		}
		Some(selection)
	}

	pub(crate) fn click_count(&self) -> u32 {
		self.last_press.as_ref().map_or(1, |p| p.count)
	}

	/// Whether a finger that stayed for `held` before it moved drags what is under it, instead of scrolling.
	pub(crate) fn touch_drags(&self, held: Duration) -> bool {
		let selects_text = || self.pressed_node.and_then(|id| self.widgets.get(id)?.as_ref()).is_some_and(|w| w.accepts_text_input());
		held >= TOUCH_HOLD_TIME && (self.drag_session.is_some() || selects_text())
	}

	/// What the last input came from. Widgets may show what fits it, such as larger targets or fewer controls, in their
	/// layout, which runs again when this changes. A finger or pen counts once it is lifted, so that nothing moves away
	/// from under it.
	pub fn input_kind(&self) -> InputKind {
		self.input_kind
	}

	pub fn set_input_kind(&mut self, kind: InputKind) {
		if self.input_kind != kind {
			self.input_kind = kind;
			self.needs_layout = true;
			self.needs_redraw = true;
		}
	}

	/// The input now comes from a mouse, or from a finger.
	pub(crate) fn without_pen(&mut self, is_touch: bool) {
		(self.is_touch, self.pressure, self.pen) = (is_touch, None, None);
		self.samples = Rc::default();
	}

	pub fn cancel_pressed(&mut self) {
		self.touch_focus = None;
		self.needs_redraw |= self.release_control();
		self.drag_session.take_if(|session| !session.active);
		if let Some(pressed) = self.pressed_node.take() {
			if let Some(node) = self.nodes.get_mut(pressed) {
				node.pressed = false;
			}
			let mut redraw = false;
			let mut layout = false;
			self.send_event(pressed, &InputEvent::PointerCancel, &mut redraw, &mut layout);
			if !self.task_queue.is_empty() {
				let _ = self.process_tasks();
			}
			if layout {
				self.wants_layout = true;
			}
			self.needs_redraw = true;
		}
	}

	pub fn dispatch_touch_scroll(&mut self, pos: Vec2<f32>, delta: Vec2<f32>) -> Option<ObjectID> {
		let mut redraw_requested = false;
		let mut layout_requested = false;
		let mut handled_target = None;

		let mut curr = self.hit_test(pos);
		while let Some(target) = curr {
			if self
				.widgets
				.get(target)
				.and_then(|w| w.as_ref())
				.is_some_and(|w| w.blocks_touch_scroll(delta))
			{
				break;
			}
			let resp = self.send_event(
				target,
				&InputEvent::TouchScroll { delta },
				&mut redraw_requested,
				&mut layout_requested,
			);
			if resp == EventResponse::Handled {
				redraw_requested = true;
				handled_target = Some(target);
				break;
			}
			curr = self.nodes.get(target).and_then(|n| n.parent);
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}

		handled_target
	}

	pub fn dispatch_touch_scroll_to(&mut self, target: ObjectID, delta: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;
		let resp = self.send_event(
			target,
			&InputEvent::TouchScroll { delta },
			&mut redraw_requested,
			&mut layout_requested,
		);
		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		resp == EventResponse::Handled
	}

	pub fn dispatch_touch_scroll_end(&mut self, target: ObjectID) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;
		let resp = self.send_event(target, &InputEvent::TouchScrollEnd, &mut redraw_requested, &mut layout_requested);
		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		resp == EventResponse::Handled
	}

	pub fn dispatch_pointer_scroll_to(&mut self, target: ObjectID, delta: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;
		let resp = self.send_event(
			target,
			&InputEvent::PointerScroll { delta },
			&mut redraw_requested,
			&mut layout_requested,
		);
		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		resp == EventResponse::Handled
	}


	fn update_drag_hover(&mut self, pos: Vec2<f32>, redraw_requested: &mut bool, layout_requested: &mut bool) {
		let (payload, prev_target) = match &self.drag_session {
			Some(s) => (s.payload.clone(), s.current_target),
			None => return,
		};

		let mut new_target = None;
		let mut new_effect = DropEffect::None;
		let mut curr = self.hit_test(pos);

		while let Some(id) = curr {
			let (resp, effect) = self.send_event_ex(
				id,
				&InputEvent::DragOver {
					position: pos,
					payload: payload.clone(),
				},
				redraw_requested,
				layout_requested,
			);
			if let Some(eff) = effect
				&& eff != DropEffect::None
			{
				new_target = Some(id);
				new_effect = eff;
				break;
			}
			if resp == EventResponse::Handled {
				new_target = Some(id);
				new_effect = effect.unwrap_or(DropEffect::None);
				break;
			}
			curr = self.nodes.get(id).and_then(|n| n.parent);
		}

		if new_target != prev_target {
			if let Some(old) = prev_target {
				self.send_event(old, &InputEvent::DragLeave, redraw_requested, layout_requested);
			}
			if let Some(new_id) = new_target {
				self.send_event(
					new_id,
					&InputEvent::DragEnter { position: pos, payload },
					redraw_requested,
					layout_requested,
				);
			}
			*redraw_requested = true;
		}

		if let Some(session) = &mut self.drag_session {
			session.current_target = new_target;
			session.effect = new_effect;
		}
	}

	fn cancel_drag(&mut self, redraw_requested: &mut bool, layout_requested: &mut bool) {
		if let Some(session) = self.drag_session.take() {
			if let Some(target) = session.current_target {
				self.send_event(target, &InputEvent::DragLeave, redraw_requested, layout_requested);
			}
			if let Some(source) = session.source {
				self.send_event(
					source,
					&InputEvent::DragEnded {
						accepted: false,
						effect: DropEffect::None,
					},
					redraw_requested,
					layout_requested,
				);
			}
			self.release_control();
			if let Some(pressed) = self.pressed_node.take()
				&& let Some(node) = self.nodes.get_mut(pressed)
			{
				node.pressed = false;
			}
			*redraw_requested = true;
		}
	}

	fn find_fallback_drop_target(
		&mut self,
		pos: Vec2<f32>,
		payload: &Arc<DragPayload>,
		redraw_requested: &mut bool,
		layout_requested: &mut bool,
	) -> Option<(ObjectID, DropEffect)> {
		let mut visible_ids = Vec::new();
		for &root_id in self.roots.iter().rev() {
			self.collect_visible_postorder(root_id, &mut visible_ids);
		}
		for id in visible_ids {
			let (_, effect) = self.send_event_ex(
				id,
				&InputEvent::DragOver {
					position: pos,
					payload: payload.clone(),
				},
				redraw_requested,
				layout_requested,
			);
			if let Some(eff) = effect
				&& eff != DropEffect::None
			{
				return Some((id, eff));
			}
			self.send_event(id, &InputEvent::DragLeave, redraw_requested, layout_requested);
		}
		None
	}

	fn collect_visible_postorder(&self, id: ObjectID, out: &mut Vec<ObjectID>) {
		let Some(node) = self.nodes.get(id) else {
			return;
		};
		if !node.visible || !node.enabled {
			return;
		}
		if let Some(ov) = node.overlay {
			self.collect_visible_postorder(ov, out);
		}
		for &child in node.children.iter().rev() {
			self.collect_visible_postorder(child, out);
		}
		out.push(id);
	}

	pub fn dispatch_os_file_hover(&mut self, path: PathBuf, pos: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		let payload = Arc::new(DragPayload::files(vec![path]));
		let prev_target = self.drag_session.as_ref().and_then(|s| s.current_target);
		self.drag_session = Some(DragSession {
			source: None,
			origin: pos,
			pointer: pos,
			payload: payload.clone(),
			active: true,
			current_target: prev_target,
			effect: DropEffect::None,
		});
		self.update_drag_hover(pos, &mut redraw_requested, &mut layout_requested);

		if self.drag_session.as_ref().is_some_and(|s| s.effect == DropEffect::None)
			&& let Some((fallback_id, eff)) = self.find_fallback_drop_target(pos, &payload, &mut redraw_requested, &mut layout_requested)
		{
			if let Some(session) = &mut self.drag_session {
				session.current_target = Some(fallback_id);
				session.effect = eff;
			}
			self.send_event(
				fallback_id,
				&InputEvent::DragEnter { position: pos, payload },
				&mut redraw_requested,
				&mut layout_requested,
			);
		}
		redraw_requested = true;

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		true
	}

	pub fn dispatch_os_file_drop(&mut self, path: PathBuf, pos: Vec2<f32>) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;

		let payload = Arc::new(DragPayload::files(vec![path]));
		let prev_target = self.drag_session.as_ref().and_then(|s| s.current_target);
		self.drag_session = Some(DragSession {
			source: None,
			origin: pos,
			pointer: pos,
			payload: payload.clone(),
			active: true,
			current_target: prev_target,
			effect: DropEffect::None,
		});
		self.update_drag_hover(pos, &mut redraw_requested, &mut layout_requested);

		if self.drag_session.as_ref().is_some_and(|s| s.effect == DropEffect::None)
			&& let Some((fallback_id, eff)) = self.find_fallback_drop_target(pos, &payload, &mut redraw_requested, &mut layout_requested)
			&& let Some(session) = &mut self.drag_session
		{
			session.current_target = Some(fallback_id);
			session.effect = eff;
		}

		if let Some(session) = self.drag_session.take()
			&& let Some(target) = session.current_target
		{
			if session.effect != DropEffect::None {
				self.send_event(
					target,
					&InputEvent::Drop { position: pos, payload },
					&mut redraw_requested,
					&mut layout_requested,
				);
			} else {
				self.send_event(target, &InputEvent::DragLeave, &mut redraw_requested, &mut layout_requested);
			}
		}
		redraw_requested = true;

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		true
	}

	pub fn focused_ime_state(&self) -> Option<nimbus_platform::ime::ImeState> {
		self
			.focused_node
			.and_then(|id| self.widgets.get(id))
			.and_then(|w| w.as_ref())
			.and_then(|w| w.ime_state())
	}

	pub fn focused_accepts_text_input(&self) -> bool {
		self.focused_ime_state().is_some()
			|| self
				.focused_node
				.and_then(|id| self.widgets.get(id))
				.and_then(|w| w.as_ref())
				.map(|w| w.accepts_text_input())
				.unwrap_or(false)
	}

	fn collect_visible_back_order(&self, id: ObjectID, out: &mut Vec<ObjectID>) {
		let Some(node) = self.nodes.get(id) else { return };
		if !node.visible {
			return;
		}
		out.push(id);
		for &child in &node.children {
			self.collect_visible_back_order(child, out);
		}
		if let Some(ov) = node.overlay {
			self.collect_visible_back_order(ov, out);
		}
	}

	/// Returns `true` if any visible widget or overlay currently wants to intercept back navigation.
	pub fn wants_back(&self) -> bool {
		let mut order = Vec::new();
		for &root in &self.roots {
			self.collect_visible_back_order(root, &mut order);
		}
		order.into_iter().any(|id| {
			self.widgets.get(id).and_then(|w| w.as_ref()).is_some_and(|w| w.wants_back())
		})
	}

	/// Dispatches a system back event from the topmost visible overlay/widget downwards.
	pub fn dispatch_back(&mut self, event: BackEvent) -> bool {
		let mut order = Vec::new();
		for &root in &self.roots {
			self.collect_visible_back_order(root, &mut order);
		}
		order.reverse();

		// A gesture stays with the widget that took its start: what it reveals on the way must not take over.
		let owner = match event {
			BackEvent::Started { .. } => {
				self.back_owner = None;
				None
			}
			BackEvent::Progressed { .. } => self.back_owner,
			BackEvent::Committed | BackEvent::Cancelled => self.back_owner.take(),
		};
		if let Some(at) = owner.and_then(|owner| order.iter().position(|&id| id == owner)) {
			order[..=at].rotate_right(1);
		}

		let mut redraw_requested = false;
		let mut layout_requested = false;
		let mut handled = false;
		let input = InputEvent::Back(event);

		for id in order {
			let wants = self.widgets.get(id).and_then(|w| w.as_ref()).is_some_and(|w| w.wants_back());
			if !wants {
				continue;
			}
			if self.send_event(id, &input, &mut redraw_requested, &mut layout_requested) == EventResponse::Handled {
				if matches!(event, BackEvent::Started { .. }) {
					self.back_owner = Some(id);
				}
				handled = true;
				break;
			}
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			redraw_requested = true;
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		handled
	}

	pub fn dispatch_os_file_cancel(&mut self) -> bool {
		let mut redraw_requested = false;
		let mut layout_requested = false;
		if self.drag_session.as_ref().is_some_and(|s| s.source.is_none()) {
			self.cancel_drag(&mut redraw_requested, &mut layout_requested);
		}
		if layout_requested {
			self.wants_layout = true;
		}
		if redraw_requested {
			self.needs_redraw = true;
		}
		redraw_requested || layout_requested
	}

	fn send_event(&mut self, id: ObjectID, event: &InputEvent, redraw_requested: &mut bool, layout_requested: &mut bool) -> EventResponse {
		self.send_event_ex(id, event, redraw_requested, layout_requested).0
	}

	fn send_event_ex(
		&mut self,
		id: ObjectID,
		event: &InputEvent,
		redraw_requested: &mut bool,
		layout_requested: &mut bool,
	) -> (EventResponse, Option<DropEffect>) {
		let mut drop_effect = None;
		let response = self.with_widget(id, redraw_requested, layout_requested, |widget, ctx| {
			let response = widget.handle_event(ctx, event);
			drop_effect = ctx.drop_effect;
			response
		});
		(response.unwrap_or(EventResponse::Ignored), drop_effect)
	}

	fn with_widget<R>(
		&mut self,
		id: ObjectID,
		redraw_requested: &mut bool,
		layout_requested: &mut bool,
		f: impl FnOnce(&mut Box<dyn Widget>, &mut EventCtx) -> R,
	) -> Option<R> {
		let mut widget = self.widgets.get_mut(id).and_then(|w| w.take())?;
		// Whatever changes in it counts, once a layout is asked for.
		self.forget_layout(id);

		let mut ctx = EventCtx {
			node_id: id,
			bounds: self.bounds(id),
			redraw_requested,
			layout_requested,
			messages: Vec::new(),
			task_queue: self.task_queue.clone(),
			pending_drag: None,
			drop_effect: None,
			modifiers: self.modifiers,
			click_count: self.last_press.as_ref().map_or(1, |p| p.count),
			focus_visible: self.focus_visible,
			is_focused: self.focused_node == Some(id),
			pressure: self.pressure,
			is_touch: self.is_touch,
			fling_velocity: self.fling_velocity,
			pen: self.pen,
			samples: self.samples.clone(),
			has_pen: self.has_pen,
			clipboard: self.clipboard.clone(),
		};

		let result = f(&mut widget, &mut ctx);
		self.widgets.insert(id, Some(widget));

		if let Some((origin, payload)) = ctx.pending_drag {
			self.drag_session = Some(DragSession {
				source: Some(id),
				origin,
				pointer: origin,
				payload: Arc::new(payload),
				active: false,
				current_target: None,
				effect: DropEffect::None,
			});
		}

		if !ctx.messages.is_empty() {
			self.process_messages(ctx.messages);
		}

		if !self.task_queue.is_empty() && self.process_tasks() {
			*redraw_requested = true;
		}

		if *layout_requested {
			self.wants_layout = true;
		}
		if *redraw_requested {
			self.needs_redraw = true;
		}
		Some(result)
	}

	pub fn process_messages(&mut self, initial_messages: Vec<Message>) {
		let mut queue = std::collections::VecDeque::from(initial_messages);
		let mut redraw = false;
		let mut layout = false;

		while let Some(msg) = queue.pop_front() {
			let targets: Vec<ObjectID> = match msg.target {
				MessageTarget::Siblings => {
					if let Some(parent_id) = self.nodes.get(msg.sender).and_then(|n| n.parent) {
						if let Some(parent_node) = self.nodes.get(parent_id) {
							parent_node.children.iter().copied().filter(|&id| id != msg.sender).collect()
						} else {
							Vec::new()
						}
					} else {
						Vec::new()
					}
				}
				MessageTarget::Parent => self.nodes.get(msg.sender).and_then(|n| n.parent).into_iter().collect(),
				MessageTarget::Children => self.nodes.get(msg.sender).map(|n| n.children.clone()).unwrap_or_default(),
				MessageTarget::Root => self.roots.clone(),
			};

			for target_id in targets {
				if let Some(mut target_widget) = self.widgets.get_mut(target_id).and_then(|w| w.take()) {
					let mut target_ctx = EventCtx {
						node_id: target_id,
						bounds: self.bounds(target_id),
						redraw_requested: &mut redraw,
						layout_requested: &mut layout,
						messages: Vec::new(),
						task_queue: self.task_queue.clone(),
						pending_drag: None,
						drop_effect: None,
						modifiers: self.modifiers,
						click_count: 1,
						focus_visible: self.focus_visible,
						is_focused: self.focused_node == Some(target_id),
						pressure: self.pressure,
						is_touch: self.is_touch,
						fling_velocity: self.fling_velocity,
						pen: self.pen,
						samples: self.samples.clone(),
						has_pen: self.has_pen,
						clipboard: self.clipboard.clone(),
					};

					self.forget_layout(target_id);
					let _ = target_widget.handle_message(&mut target_ctx, &msg.name, &msg.payload);
					self.widgets.insert(target_id, Some(target_widget));

					for child_msg in target_ctx.messages {
						queue.push_back(child_msg);
					}
				}
			}
		}

		if redraw {
			self.needs_redraw = true;
		}
		if layout {
			self.wants_layout = true;
		}
	}
}

impl Default for UiTree {
	fn default() -> Self {
		Self::new()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::atomic::{AtomicUsize, Ordering};
	use std::sync::Arc;

	struct TestWidget {
		size: Vec2<f32>,
		on_click: Option<Box<dyn FnMut()>>,
	}

	impl TestWidget {
		fn new(w: f32, h: f32) -> Self {
			Self {
				size: Vec2::new(w, h),
				on_click: None,
			}
		}

		fn with_on_click(mut self, cb: impl FnMut() + 'static) -> Self {
			self.on_click = Some(Box::new(cb));
			self
		}
	}

	impl Widget for TestWidget {
		fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			let children = ctx.children();
			let mut child_y = 0.0f32;
			let child_constraints = BoxConstraints::loose(constraints.max_size());
			for child in children {
				let sz = ctx.layout_child(child, child_constraints);
				ctx.set_child_position(child, Vec2::new(0.0, child_y));
				child_y += sz.y;
			}
			constraints.constrain(self.size)
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			if let InputEvent::Click { .. } = event
				&& let Some(cb) = &mut self.on_click
			{
				cb();
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			EventResponse::Ignored
		}
	}

	#[test]
	fn a_back_gesture_stays_with_the_widget_that_took_its_start() {
		use nimbus_platform::back::BackEdge;

		struct Takes(Arc<AtomicUsize>);
		impl Widget for Takes {
			fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
				constraints.constrain(Vec2::ZERO)
			}

			fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

			fn wants_back(&self) -> bool {
				true
			}

			fn handle_event(&mut self, _ctx: &mut EventCtx, _event: &InputEvent) -> EventResponse {
				self.0.fetch_add(1, Ordering::Relaxed);
				EventResponse::Handled
			}
		}

		let (outer, inner) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
		let counts = || (outer.load(Ordering::Relaxed), inner.load(Ordering::Relaxed));
		let mut tree = UiTree::new();
		let root = tree.insert_root(Takes(outer.clone()));
		let below = tree.insert_child(root, Takes(inner.clone()));
		tree.set_visible(below, false);

		tree.dispatch_back(BackEvent::Started { progress: 0.0, y: 0.0, edge: BackEdge::Left });
		// The gesture uncovers a page that wants back too.
		tree.set_visible(below, true);
		tree.dispatch_back(BackEvent::Progressed { progress: 0.5, y: 0.0, edge: BackEdge::Left });
		tree.dispatch_back(BackEvent::Committed);
		assert_eq!(counts(), (3, 0));
		// The next one goes to the topmost again.
		tree.dispatch_back(BackEvent::Committed);
		assert_eq!(counts(), (3, 1));
	}

	#[test]
	fn test_tree_hierarchy_and_lifecycle() {
		let mut tree = UiTree::new();

		let root = tree.insert_root(TestWidget::new(200.0, 100.0));
		let child1 = tree.insert_child(root, TestWidget::new(50.0, 20.0));
		let child2 = tree.insert_child(root, TestWidget::new(50.0, 20.0));

		assert_eq!(tree.roots.len(), 1);
		assert_eq!(tree.roots[0], root);
		assert_eq!(tree.children(root), &[child1, child2]);
		assert_eq!(tree.parent(child1), Some(root));
		assert_eq!(tree.parent(child2), Some(root));

		// Layout (tight window constraints fill the root)
		tree.layout_all(Vec2::new(800.0, 600.0));
		let root_bounds = tree.bounds(root);
		assert_eq!(root_bounds.size(), Vec2::new(800.0, 600.0));
		let child_bounds = tree.bounds(child1);
		assert_eq!(child_bounds.size(), Vec2::new(50.0, 20.0));

		// Recursive removal
		tree.remove(root);
		assert_eq!(tree.roots.len(), 0);
		assert!(tree.node(root).is_none());
		assert!(tree.node(child1).is_none());
		assert!(tree.node(child2).is_none());
	}

	#[test]
	fn test_widget_click_event() {
		let mut tree = UiTree::new();
		let counter = Arc::new(AtomicUsize::new(0));

		let counter_clone = counter.clone();
		let widget_id = tree.insert_root(TestWidget::new(100.0, 40.0).with_on_click(move || {
			counter_clone.fetch_add(1, Ordering::SeqCst);
		}));

		tree.layout_all(Vec2::new(400.0, 300.0));
		let bounds = tree.bounds(widget_id);
		let center = bounds.center();

		// Move pointer to widget
		let redraw = tree.dispatch_pointer_move(center);
		assert!(redraw);
		assert_eq!(tree.hovered_node, Some(widget_id));

		// Press mouse button
		let redraw = tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, center);
		assert!(redraw);
		assert_eq!(tree.pressed_node, Some(widget_id));

		// Release mouse button to trigger click
		let redraw = tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, center);
		assert!(redraw);
		assert_eq!(counter.load(Ordering::SeqCst), 1);
	}

	/// Counts the clicks and long presses that it takes, and says how it looks.
	struct Control {
		size: Vec2<f32>,
		takes_press: bool,
		counts: Arc<[AtomicUsize; 2]>,
	}

	impl Control {
		fn new(w: f32, h: f32) -> Self {
			Self { size: Vec2::new(w, h), takes_press: false, counts: Arc::default() }
		}
	}

	impl Widget for Control {
		fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			let mut y = 0.0;
			for child in ctx.children() {
				let size = ctx.layout_child(child, BoxConstraints::loose(constraints.max_size()));
				ctx.set_child_position(child, Vec2::new(0.0, y));
				y += size.y;
			}
			constraints.constrain(self.size)
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn focusable(&self) -> bool {
			true
		}

		fn handle_event(&mut self, _ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			match event {
				InputEvent::Click { .. } => _ = self.counts[0].fetch_add(1, Ordering::Relaxed),
				InputEvent::LongPress { .. } => _ = self.counts[1].fetch_add(1, Ordering::Relaxed),
				InputEvent::PointerButton { .. } if self.takes_press => {}
				_ => return EventResponse::Ignored,
			}
			EventResponse::Handled
		}
	}

	/// A page with a card of 100 by 100 at the top: two texts and a switch, 20 high each, and below the card another text.
	struct CardPage {
		tree: UiTree,
		page: Arc<[AtomicUsize; 2]>,
		card: Arc<[AtomicUsize; 2]>,
		switch: Arc<[AtomicUsize; 2]>,
		card_id: ObjectID,
	}

	impl CardPage {
		fn new(card_takes_press: bool) -> Self {
			let mut tree = UiTree::new();
			let (page, mut card, switch) = (Control::new(400.0, 300.0), Control::new(100.0, 100.0), Control::new(50.0, 20.0));
			card.takes_press = card_takes_press;
			let counts = [&page, &card, &switch].map(|control| control.counts.clone());
			let root = tree.insert_root(page);
			let card_id = tree.insert_child(root, card);
			tree.insert_child(card_id, TestWidget::new(50.0, 20.0));
			tree.insert_child(card_id, TestWidget::new(50.0, 20.0));
			tree.insert_child(card_id, switch);
			tree.insert_child(root, TestWidget::new(50.0, 20.0));
			tree.layout_all(Vec2::new(400.0, 300.0));
			let [page, card, switch] = counts;
			Self { tree, page, card, switch, card_id }
		}

		/// The clicks of the page, the card and the switch after a press at one height and a release at the other.
		fn click(&mut self, from: f32, to: f32) -> [usize; 3] {
			for (state, y) in [(ButtonState::Pressed, from), (ButtonState::Released, to)] {
				self.tree.dispatch_pointer_move(Vec2::new(10.0, y));
				self.tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(10.0, y));
			}
			self.taken(0)
		}

		fn taken(&self, kind: usize) -> [usize; 3] {
			[&self.page, &self.card, &self.switch].map(|counts| counts[kind].swap(0, Ordering::Relaxed))
		}
	}

	const TITLE: f32 = 10.0;
	const SUBTITLE: f32 = 30.0;
	const SWITCH: f32 = 50.0;
	const EMPTY: f32 = 80.0;
	const BELOW: f32 = 110.0;

	#[test]
	fn a_click_goes_up_until_someone_wants_it() {
		let mut page = CardPage::new(false);
		assert_eq!(page.click(TITLE, TITLE), [0, 1, 0], "the text has no use for it");
		assert_eq!(page.click(EMPTY, EMPTY), [0, 1, 0]);
		assert_eq!(page.click(SWITCH, SWITCH), [0, 0, 1], "only the switch, not the card around it");
		assert_eq!(page.click(BELOW, BELOW), [1, 0, 0]);
	}

	#[test]
	fn a_press_that_leaves_its_control_is_no_click() {
		let mut page = CardPage::new(false);
		assert_eq!(page.click(TITLE, SUBTITLE), [0, 1, 0], "still on the card");
		assert_eq!(page.click(SWITCH, EMPTY), [0; 3]);
		assert_eq!(page.click(TITLE, SWITCH), [0; 3]);
		assert_eq!(page.click(TITLE, BELOW), [0; 3]);
		assert_eq!(page.click(SWITCH, 290.0), [0; 3]);
	}

	#[test]
	fn who_takes_the_press_gets_the_click_on_what_is_in_it() {
		let mut page = CardPage::new(true);
		assert_eq!(page.click(TITLE, TITLE), [0, 1, 0]);
		assert_eq!(page.click(EMPTY, EMPTY), [0, 1, 0]);
		assert_eq!(page.click(SWITCH, SWITCH), [0, 1, 0]);
		assert_eq!(page.click(TITLE, BELOW), [0; 3]);
	}

	#[test]
	fn a_long_press_goes_up_and_the_rest_follows_it() {
		let mut page = CardPage::new(false);
		let at = Vec2::new(10.0, TITLE);
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, at);
		assert!(page.tree.dispatch_long_press(at));
		assert_eq!(page.taken(1), [0, 1, 0]);
		assert_eq!((page.tree.pressed_node, page.tree.focused_node), (Some(page.card_id), Some(page.card_id)));
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, at);
		assert_eq!(page.taken(0), [0, 1, 0]);
		assert!(!page.tree.nodes[page.card_id].pressed);
	}

	#[test]
	fn a_control_looks_pressed_wherever_it_is_pressed() {
		let mut page = CardPage::new(false);
		let looks = |page: &CardPage| (page.tree.nodes[page.card_id].hovered, page.tree.nodes[page.card_id].pressed);
		let (title, switch) = (Vec2::new(10.0, TITLE), Vec2::new(10.0, SWITCH));
		page.tree.dispatch_pointer_move(title);
		assert_eq!(looks(&page), (true, false));
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, title);
		assert_eq!(looks(&page), (true, true));
		page.tree.cancel_pressed();
		assert_eq!(looks(&page), (true, false));
		page.tree.dispatch_pointer_move(switch);
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, switch);
		assert_eq!(looks(&page), (false, false), "the switch is another control");
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, switch);

		// The text goes away while it is pressed.
		page.tree.dispatch_pointer_move(title);
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, title);
		let text = page.tree.children(page.card_id)[0];
		page.tree.remove(text);
		page.tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, title);
		page.tree.dispatch_pointer_move(Vec2::new(-1.0, -1.0));
		assert_eq!(looks(&page), (false, false));
	}

	#[test]
	fn test_message_dispatch_siblings() {
		use crate::property::PropertyValue;

		struct MockItem {
			active: bool,
		}
		impl Widget for MockItem {
			fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
				constraints.constrain(Vec2::new(20.0, 20.0))
			}
			fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}
			fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
				if let InputEvent::Click { .. } = event
					&& !self.active
				{
					self.active = true;
					ctx.dispatch_message(MessageTarget::Siblings, "deactivate", PropertyValue::Bool(false));
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}
			fn handle_message(&mut self, ctx: &mut EventCtx, name: &str, _payload: &PropertyValue) -> bool {
				if name == "deactivate" && self.active {
					self.active = false;
					ctx.request_redraw();
					return true;
				}
				false
			}
		}

		let mut tree = UiTree::new();
		let root = tree.insert_root(TestWidget::new(200.0, 100.0));
		let i1 = tree.insert_child(root, MockItem { active: true });
		let i2 = tree.insert_child(root, MockItem { active: false });

		tree.layout_all(Vec2::new(200.0, 100.0));
		let i2_pos = tree.bounds(i2).center();

		// Click i2
		tree.dispatch_pointer_move(i2_pos);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, i2_pos);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, i2_pos);

		// Now i1 should be inactive and i2 should be active!
		let i1_widget = tree.widgets.get(i1).unwrap().as_ref().unwrap();
		let i2_widget = tree.widgets.get(i2).unwrap().as_ref().unwrap();
		let i1_item = i1_widget.as_any().downcast_ref::<MockItem>().unwrap();
		let i2_item = i2_widget.as_any().downcast_ref::<MockItem>().unwrap();
		assert!(!i1_item.active);
		assert!(i2_item.active);
	}

	#[test]
	fn test_visible_excludes_hidden_children_from_layout() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(TestWidget::new(200.0, 200.0));
		let c1 = tree.insert_child(root, TestWidget::new(80.0, 30.0));
		let c2 = tree.insert_child(root, TestWidget::new(80.0, 40.0));

		tree.layout_all(Vec2::new(200.0, 200.0));
		assert_eq!(tree.bounds(c1).size(), Vec2::new(80.0, 30.0));
		assert_eq!(tree.bounds(c2).min.y, 30.0);
		assert_eq!(tree.bounds(c2).size(), Vec2::new(80.0, 40.0));

		tree.needs_layout = false;
		tree.needs_redraw = false;
		tree.set_visible(c1, false);
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);

		tree.layout_all(Vec2::new(200.0, 200.0));
		assert_eq!(tree.bounds(c1).size(), Vec2::ZERO);
		assert_eq!(tree.bounds(c2).min.y, 0.0);
		assert_eq!(tree.bounds(c2).size(), Vec2::new(80.0, 40.0));

		tree.needs_layout = false;
		tree.needs_redraw = false;
		tree.set_visible(c1, true);
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);

		tree.layout_all(Vec2::new(200.0, 200.0));
		assert_eq!(tree.bounds(c1).size(), Vec2::new(80.0, 30.0));
		assert_eq!(tree.bounds(c2).min.y, 30.0);
	}

	#[test]
	fn test_task_queue_cross_thread_and_plain_tasks() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(TestWidget::new(100.0, 100.0));
		let child = tree.insert_child(root, TestWidget::new(50.0, 25.0));

		let ran = Arc::new(AtomicUsize::new(0));
		let ran_clone = ran.clone();

		let sender = tree.task_queue();
		sender.push(move || {
			ran_clone.fetch_add(1, Ordering::SeqCst);
		});

		let sender_thread = tree.task_queue();
		let handle = std::thread::spawn(move || {
			sender_thread.push(move |tree: &mut UiTree| {
				tree.set_visible(child, false);
			});
		});
		handle.join().unwrap();

		assert!(tree.process_tasks());
		assert_eq!(ran.load(Ordering::SeqCst), 1);
		assert!(!tree.is_visible(child));
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);
	}

	struct MockDragSource {
		ended: Option<bool>,
	}

	impl Widget for MockDragSource {
		fn layout(&mut self, _ctx: &mut LayoutCtx, c: BoxConstraints) -> Vec2<f32> {
			c.constrain(Vec2::new(80.0, 40.0))
		}
		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}
		fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			match event {
				InputEvent::PointerButton {
					button: MouseButton::Left,
					state: ButtonState::Pressed,
					position,
				} => {
					ctx.begin_drag(*position, DragPayload::text("test/item", "hello"));
					EventResponse::Handled
				}
				InputEvent::DragEnded { accepted, .. } => {
					self.ended = Some(*accepted);
					EventResponse::Handled
				}
				_ => EventResponse::Ignored,
			}
		}
	}

	struct MockDropTarget {
		accept_kind: &'static str,
		dropped: Option<String>,
	}

	impl Widget for MockDropTarget {
		fn layout(&mut self, _ctx: &mut LayoutCtx, c: BoxConstraints) -> Vec2<f32> {
			c.constrain(Vec2::new(80.0, 40.0))
		}
		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}
		fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			match event {
				InputEvent::DragOver { payload, .. } => {
					if payload.kind == self.accept_kind {
						ctx.set_drop_effect(DropEffect::Copy);
					} else {
						ctx.set_drop_effect(DropEffect::None);
					}
					EventResponse::Handled
				}
				InputEvent::Drop { payload, .. } => {
					self.dropped = payload.downcast_ref::<String>().cloned();
					EventResponse::Handled
				}
				_ => EventResponse::Ignored,
			}
		}
	}

	#[test]
	fn test_drag_and_drop_lifecycle_and_cancel() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(TestWidget::new(200.0, 200.0));
		let src = tree.insert_child(root, MockDragSource { ended: None });
		let dst_ok = tree.insert_child(
			root,
			MockDropTarget {
				accept_kind: "test/item",
				dropped: None,
			},
		);
		let dst_no = tree.insert_child(
			root,
			MockDropTarget {
				accept_kind: "other/kind",
				dropped: None,
			},
		);
		tree.layout_all(Vec2::new(200.0, 200.0));

		// Press on source (y: 0..40)
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(10.0, 10.0));
		assert!(tree.drag_session.is_some());
		assert!(!tree.drag_session.as_ref().unwrap().active);

		// Move over rejecting target (y: 80..120) -> activates drag, cursor is NotAllowed
		tree.dispatch_pointer_move(Vec2::new(10.0, 90.0));
		assert!(tree.drag_session.as_ref().unwrap().active);
		assert_eq!(tree.active_cursor(), Cursor::NotAllowed);

		// Move over accepting target (y: 40..80) -> cursor is Grabbing
		tree.dispatch_pointer_move(Vec2::new(10.0, 50.0));
		assert_eq!(tree.active_cursor(), Cursor::Grabbing);

		// Release -> drops on dst_ok, notifies src
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, Vec2::new(10.0, 50.0));
		assert!(tree.drag_session.is_none());
		assert_eq!(tree.get_widget::<MockDropTarget>(dst_ok).unwrap().dropped.as_deref(), Some("hello"));
		assert_eq!(tree.get_widget::<MockDropTarget>(dst_no).unwrap().dropped, None);
		assert_eq!(tree.get_widget::<MockDragSource>(src).unwrap().ended, Some(true));

		// Start another drag and cancel with Escape
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(10.0, 10.0));
		tree.dispatch_pointer_move(Vec2::new(10.0, 50.0));
		tree.dispatch_key(&InputEvent::Key {
			key_name: "Escape".to_string(),
			text: None,
			pressed: true,
		});
		assert!(tree.drag_session.is_none());
		assert_eq!(tree.get_widget::<MockDragSource>(src).unwrap().ended, Some(false));
	}

	#[test]
	fn test_mutations_invalidate_layout_and_redraw() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(TestWidget::new(200.0, 200.0));
		tree.layout_all(Vec2::new(200.0, 200.0));
		tree.needs_layout = false;
		tree.needs_redraw = false;

		let child = tree.insert_child(root, TestWidget::new(50.0, 20.0));
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);

		tree.needs_layout = false;
		tree.needs_redraw = false;
		tree.set_anchor(child, Some(crate::node::Anchor::TopLeft));
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);

		tree.needs_layout = false;
		tree.needs_redraw = false;
		tree.set_anchor(child, Some(crate::node::Anchor::TopLeft));
		assert!(!tree.needs_layout);
		assert!(!tree.needs_redraw);

		tree.remove(child);
		assert!(tree.needs_layout);
		assert!(tree.needs_redraw);
	}
}
