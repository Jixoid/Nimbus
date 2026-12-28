// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Tells the screen reader of the system what the widgets are, and does what it asks for.

use std::sync::{Arc, Mutex, PoisonError};

use accesskit::{
	Action, ActionHandler, ActionRequest, ActivationHandler, Affine, DeactivationHandler, Live, Node, NodeId, Rect, Role as Kind, Toggled,
	TreeId, TreeInfo, TreeUpdate,
};
use accesskit_winit::Adapter;
use slotmap::{Key, KeyData};
use winit::event_loop::ActiveEventLoop;

use crate::id::ObjectID;
use crate::semantics::{Role, Semantics};
use crate::tree::UiTree;


/// No widget has this id: the version in theirs is never 0.
const WINDOW: NodeId = NodeId(0);

pub(crate) struct Accessibility {
	adapter: Adapter,
	requests: Arc<Mutex<Vec<Request>>>,
}

enum Request {
	/// Something started to read the window.
	Tree,
	Action(ActionRequest),
}

/// The system calls it on threads of its own.
#[derive(Clone)]
struct Handler {
	requests: Arc<Mutex<Vec<Request>>>,
	waker: Arc<dyn Fn() + Send + Sync>,
}

impl Handler {
	fn push(&self, request: Request) {
		self.requests.lock().unwrap_or_else(PoisonError::into_inner).push(request);
		(self.waker)();
	}
}

impl ActivationHandler for Handler {
	fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
		self.push(Request::Tree);
		None
	}
}

impl ActionHandler for Handler {
	fn do_action(&mut self, request: ActionRequest) {
		self.push(Request::Action(request));
	}
}

impl DeactivationHandler for Handler {
	fn deactivate_accessibility(&mut self) {}
}

impl Accessibility {
	/// The window must not have been shown yet.
	pub fn new(event_loop: &ActiveEventLoop, window: &winit::window::Window, waker: Arc<dyn Fn() + Send + Sync>) -> Self {
		let requests = Arc::default();
		let handler = Handler { requests: Arc::clone(&requests), waker };
		let adapter = Adapter::with_direct_handlers(event_loop, window, handler.clone(), handler.clone(), handler);
		Self { adapter, requests }
	}

	pub fn process_event(&mut self, window: &winit::window::Window, event: &winit::event::WindowEvent) {
		self.adapter.process_event(window, event);
	}

	/// Costs nothing while nothing reads the window.
	pub fn update(&mut self, tree: &UiTree, title: &str, scale: f32) {
		self.adapter.update_if_active(|| describe(tree, title, scale));
	}

	/// Does what was asked for since the last call.
	pub fn run_requests(&mut self, tree: &mut UiTree) {
		let requests = std::mem::take(&mut *self.requests.lock().unwrap_or_else(PoisonError::into_inner));
		for request in requests {
			// The next frame tells of the changes.
			tree.needs_redraw = true;
			if let Request::Action(request) = request {
				run(tree, &request);
			}
		}
	}
}

fn id_of(id: ObjectID) -> NodeId {
	NodeId(id.data().as_ffi())
}

fn run(tree: &mut UiTree, request: &ActionRequest) {
	let id = ObjectID::from(KeyData::from_ffi(request.target_node.0));
	// It may be gone or covered since the screen reader heard of it.
	if !tree.reachable().contains(&id) {
		return;
	}
	if request.action == Action::ScrollIntoView {
		tree.reveal(id);
		return;
	}
	if !tree.is_focusable(id) {
		return;
	}
	tree.set_focus(Some(id));
	tree.reveal(id);
	let is_upright = tree.semantics(id).is_some_and(|semantics| semantics.role == Role::SpinBox);
	match request.action {
		Action::Click => {
			let _ = tree.press_key("Enter") || tree.press_key("Space");
		}
		Action::Increment => {
			tree.press_key(if is_upright { "ArrowUp" } else { "ArrowRight" });
		}
		Action::Decrement => {
			tree.press_key(if is_upright { "ArrowDown" } else { "ArrowLeft" });
		}
		_ => {}
	}
}

/// All that can be seen or read. What only holds other widgets is left out, and its children move up.
fn describe(tree: &UiTree, title: &str, scale: f32) -> TreeUpdate {
	let mut window = Node::new(Kind::Window);
	window.set_label(title);
	window.set_transform(Affine::scale(scale as f64));

	let mut nodes = vec![(WINDOW, window)];
	let mut children: Vec<Vec<NodeId>> = vec![Vec::new()];
	let mut places = std::collections::HashMap::new();
	for id in tree.shown() {
		let Some(semantics) = tree.semantics(id) else { continue };
		let ancestors = std::iter::successors(tree.parent(id), |&p| tree.parent(p));
		let parent = ancestors.clone().find_map(|p| places.get(&p).copied()).unwrap_or(0);
		let is_enabled = std::iter::once(id).chain(ancestors).all(|p| tree.is_enabled(p));
		children[parent].push(id_of(id));
		places.insert(id, nodes.len());
		nodes.push((id_of(id), node(tree, id, semantics, is_enabled)));
		children.push(Vec::new());
	}
	let focus = tree.focused_node.filter(|id| places.contains_key(id)).map_or(WINDOW, id_of);
	for ((_, node), children) in nodes.iter_mut().zip(children) {
		node.set_children(children);
	}
	TreeUpdate { nodes, tree: Some(TreeInfo::new(WINDOW)), tree_id: TreeId::ROOT, focus }
}

fn node(tree: &UiTree, id: ObjectID, semantics: Semantics, is_enabled: bool) -> Node {
	let mut node = Node::new(match semantics.role {
		Role::Group => Kind::Group,
		Role::Text => Kind::Label,
		Role::Image => Kind::Image,
		Role::Button => Kind::Button,
		Role::CheckBox => Kind::CheckBox,
		Role::Switch => Kind::Switch,
		Role::RadioButton => Kind::RadioButton,
		Role::Slider => Kind::Slider,
		Role::SpinBox => Kind::SpinButton,
		Role::Progress => Kind::ProgressIndicator,
		Role::TextField => Kind::TextInput,
		Role::PasswordField => Kind::PasswordInput,
		Role::TextArea => Kind::MultilineTextInput,
		Role::ComboBox => Kind::ComboBox,
		Role::List => Kind::ListBox,
		Role::Tree => Kind::Tree,
		Role::Tabs => Kind::TabList,
		Role::Menu => Kind::Menu,
		Role::Dialog => Kind::Dialog,
		Role::Status => Kind::Status,
		Role::Tooltip => Kind::Tooltip,
	});
	let b = tree.bounds(id);
	node.set_bounds(Rect::new(b.min.x as f64, b.min.y as f64, b.max.x as f64, b.max.y as f64));
	// A label says what it is by its value.
	if semantics.role == Role::Text {
		node.set_value(semantics.name);
	} else if !semantics.name.is_empty() {
		node.set_label(semantics.name);
	}
	if semantics.role == Role::Status {
		node.set_live(Live::Polite);
	}
	if let Some(value) = semantics.value.filter(|_| semantics.role != Role::PasswordField) {
		node.set_value(value);
	}
	if let Some(number) = semantics.number {
		node.set_numeric_value(number.value);
		node.set_min_numeric_value(number.min);
		node.set_max_numeric_value(number.max);
		if let Some(step) = number.step {
			node.set_numeric_value_step(step);
		}
	}
	if let Some(is_on) = semantics.is_on {
		node.set_toggled(Toggled::from(is_on));
	}
	if let Some(is_open) = semantics.is_open {
		node.set_expanded(is_open);
	}
	if !is_enabled {
		node.set_disabled();
		return node;
	}
	node.add_action(Action::ScrollIntoView);
	if tree.is_focusable(id) {
		node.add_action(Action::Focus);
		match semantics.role {
			Role::Slider | Role::SpinBox => {
				node.add_action(Action::Increment);
				node.add_action(Action::Decrement);
			}
			Role::TextField | Role::PasswordField | Role::TextArea => {}
			_ => node.add_action(Action::Click),
		}
	}
	node
}


#[cfg(test)]
mod tests {
	use nimbus_math::Vec2;
	use nimbus_render2d::Canvas2D;

	use super::*;
	use crate::draw::DrawCtx;
	use crate::event::{EventCtx, EventResponse, InputEvent};
	use crate::layout::{BoxConstraints, LayoutCtx};
	use crate::widget::Widget;

	struct Item {
		semantics: Option<Semantics>,
		focusable: bool,
	}

	impl Widget for Item {
		fn semantics(&self) -> Option<Semantics> {
			self.semantics.clone()
		}

		fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			for child in ctx.children() {
				ctx.layout_child(child, constraints);
			}
			constraints.max_size()
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn focusable(&self) -> bool {
			self.focusable
		}

		fn handle_event(&mut self, _ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			if let InputEvent::Key { key_name, pressed: true, .. } = event
				&& key_name == "Enter"
			{
				self.semantics = Some(Semantics::new(Role::Button, "pressed"));
				return EventResponse::Handled;
			}
			EventResponse::Ignored
		}
	}

	fn item(semantics: Option<Semantics>) -> Item {
		Item { focusable: semantics.is_some(), semantics }
	}

	#[test]
	fn the_window_tells_of_its_widgets() {
		let mut tree = UiTree::new();
		let root = tree.insert_root(item(None));
		let plain = tree.insert_child(root, item(None));
		let button = tree.insert_child(plain, item(Some(Semantics::new(Role::Button, "Save"))));
		let secret = tree.insert_child(root, item(Some(Semantics::new(Role::PasswordField, "Password").value("1234"))));
		let hidden = tree.insert_child(root, item(Some(Semantics::new(Role::Button, "Hidden"))));
		tree.set_visible(hidden, false);
		tree.set_enabled(secret, false);
		tree.set_focus(Some(button));
		tree.layout_all(Vec2::new(100.0, 100.0));

		let update = describe(&tree, "Notes", 2.0);
		assert_eq!(update.focus, id_of(button));
		let ids: Vec<_> = update.nodes.iter().map(|(id, _)| *id).collect();
		assert_eq!(ids, [WINDOW, id_of(button), id_of(secret)]);
		assert_eq!(update.nodes[0].1.children(), &ids[1..], "what only holds others is left out");
		assert_eq!(update.nodes[1].1.label(), Some("Save"));
		assert_eq!(update.nodes[2].1.value(), None, "a password is not told");
		assert!(update.nodes[2].1.is_disabled());
	}

	#[test]
	fn a_screen_reader_presses_buttons() {
		let mut tree = UiTree::new();
		let button = tree.insert_root(item(Some(Semantics::new(Role::Button, "Save"))));
		let request = |action| ActionRequest { action, target_tree: TreeId::ROOT, target_node: id_of(button), data: None };
		run(&mut tree, &request(Action::Focus));
		assert_eq!(tree.focused_node, Some(button));
		assert_eq!(tree.semantics(button).unwrap().name, "Save");
		run(&mut tree, &request(Action::Click));
		assert_eq!(tree.semantics(button).unwrap().name, "pressed");
		tree.remove(button);
		run(&mut tree, &request(Action::Click));
	}
}
