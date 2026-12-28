// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_math::{Rect, Vec2};

use crate::event::{EventResponse, InputEvent};
use crate::id::ObjectID;
use crate::tree::UiTree;


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
	Left,
	Right,
	Up,
	Down,
}

impl Direction {
	pub fn is_horizontal(self) -> bool {
		matches!(self, Self::Left | Self::Right)
	}

	/// The name of the arrow key.
	pub fn key_name(self) -> &'static str {
		match self {
			Self::Left => "ArrowLeft",
			Self::Right => "ArrowRight",
			Self::Up => "ArrowUp",
			Self::Down => "ArrowDown",
		}
	}

	/// `rect` turned so that this direction is to the right: its start and end along the way, then across it.
	fn turn(self, rect: Rect<f32>) -> ([f32; 2], [f32; 2]) {
		let (x, y) = ([rect.min.x, rect.max.x], [rect.min.y, rect.max.y]);
		match self {
			Self::Left => ([-x[1], -x[0]], y),
			Self::Right => (x, y),
			Self::Up => ([-y[1], -y[0]], x),
			Self::Down => (y, x),
		}
	}

	/// How far `to` is from `from` this way, or `None` if it is not that way. What is straight ahead counts as closer.
	fn distance(self, from: Rect<f32>, to: Rect<f32>) -> Option<f32> {
		let ((from, from_side), (to, to_side)) = (self.turn(from), self.turn(to));
		if to[0] + to[1] <= from[0] + from[1] || to[1] <= from[1] {
			return None;
		}
		let ahead = (to[0] - from[1]).max(0.0);
		let aside = (to_side[0] - from_side[1]).max(from_side[0] - to_side[1]).max(0.0);
		let off_center = (to_side[0] + to_side[1] - from_side[0] - from_side[1]).abs() * 0.5;
		Some(ahead + aside * 4.0 + off_center * 0.1)
	}
}

/// What a gamepad does to the user interface. The `gamepad` feature reads those of the system; an application that reads
/// them itself, such as a game, gives them to [`Window::dispatch_gamepad`](crate::Window::dispatch_gamepad).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum GamepadInput {
	/// D-pad and left stick: the focus goes to the next widget that way, unless the focused one has a use for the arrow.
	Move(Direction),
	/// LB and RB: the focus goes on as with Tab, out of any widget.
	Next { forward: bool },
	/// A: as Enter.
	Activate,
	/// B: as Escape, and as the back gesture where nothing takes that.
	Back,
	/// Right stick: scrolls what has the focus, in points.
	Scroll(Vec2<f32>),
}


impl UiTree {
	/// Moves the focus to the closest widget in `direction`. Without a focus it goes to the first widget.
	pub fn focus_direction(&mut self, direction: Direction) -> bool {
		let order = self.reachable();
		let Some(current) = self.focused_node.filter(|id| order.contains(id)) else {
			return self.focus_next(true);
		};
		let path = self.focus_path();
		let from = self.bounds(current);
		let best = order
			.into_iter()
			.filter(|&id| id != current && self.is_focusable(id))
			.filter_map(|id| {
				let to = self.bounds(id);
				// What is inside a widget is below its header.
				let distance = if path.contains(&id) {
					direction.distance(from, header(to))
				} else if self.is_inside(id, current) {
					direction.distance(header(from), to)
				} else {
					self.is_shown_beside(id, &path).then(|| direction.distance(from, to)).flatten()
				};
				Some((id, distance?))
			})
			.min_by(|a, b| a.1.total_cmp(&b.1));
		let Some((next, _)) = best else { return false };
		self.focus_visible = true;
		self.set_focus(Some(next));
		self.reveal(next);
		true
	}

	fn is_inside(&self, id: ObjectID, ancestor: ObjectID) -> bool {
		std::iter::successors(self.parent(id), |&p| self.parent(p)).any(|p| p == ancestor)
	}

	/// Whether something of `id` is inside each parent that cuts it off. Those of `path` do not count: they scroll to it.
	fn is_shown_beside(&self, id: ObjectID, path: &[ObjectID]) -> bool {
		let mut shown = self.bounds(id);
		std::iter::successors(self.parent(id), |&p| self.parent(p)).all(|p| {
			if path.contains(&p) || !self.node(p).is_some_and(|node| node.clip_children) {
				return true;
			}
			let clip = self.bounds(p);
			shown.min = Vec2::new(shown.min.x.max(clip.min.x), shown.min.y.max(clip.min.y));
			shown.max = Vec2::new(shown.max.x.min(clip.max.x), shown.max.y.min(clip.max.y));
			shown.min.x < shown.max.x && shown.min.y < shown.max.y
		})
	}

	/// Whether something changed or took it. [`GamepadInput::Back`] is only offered as Escape here.
	pub(crate) fn dispatch_gamepad(&mut self, input: GamepadInput) -> bool {
		self.focus_visible = true;
		self.needs_redraw = true;
		let focused = self.focused_node;
		let widget = focused.and_then(|id| self.widgets.get(id)?.as_ref());
		match input {
			GamepadInput::Move(direction) => {
				let is_owned = widget.is_some_and(|w| w.owns_arrow(direction));
				(is_owned && self.press_key(direction.key_name())) || self.focus_direction(direction)
			}
			GamepadInput::Next { forward } => self.focus_next(forward),
			// In a text field, Enter would only write a line break.
			GamepadInput::Activate if widget.is_some_and(|w| w.accepts_text_input() && !w.owns_arrow(Direction::Down)) => false,
			GamepadInput::Activate => match focused {
				Some(_) => self.press_key("Enter"),
				None => self.focus_next(true),
			},
			GamepadInput::Back => self.press_key("Escape"),
			GamepadInput::Scroll(delta) => {
				let mut target = focused.or(self.roots.last().copied());
				while let Some(id) = target {
					if self.dispatch_pointer_scroll_to(id, delta) {
						return true;
					}
					target = self.parent(id);
				}
				// Nothing around the focus scrolls, so what is in the middle of the window does.
				self.dispatch_pointer_scroll(self.window_rect().center(), delta)
			}
		}
	}

	/// Whether something handled the key.
	pub(crate) fn press_key(&mut self, name: &str) -> bool {
		let event = |pressed| InputEvent::Key { key_name: name.into(), text: None, pressed };
		let is_handled = self.send_key(&event(true)).0 == EventResponse::Handled;
		self.send_key(&event(false));
		is_handled
	}
}

fn header(bounds: Rect<f32>) -> Rect<f32> {
	Rect::new(bounds.x(), bounds.y(), bounds.width(), 0.0)
}


#[cfg(test)]
mod tests {
	use std::cell::RefCell;
	use std::rc::Rc;

	use nimbus_render2d::Canvas2D;

	use super::*;
	use crate::draw::DrawCtx;
	use crate::event::EventCtx;
	use crate::layout::{BoxConstraints, LayoutCtx};
	use crate::widget::Widget;

	/// Takes the keys that it is told to, and tells of them.
	struct Key {
		owned: bool,
		log: Rc<RefCell<Vec<String>>>,
	}

	impl Widget for Key {
		fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			constraints.max_size()
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

		fn focusable(&self) -> bool {
			true
		}

		fn owns_arrow(&self, direction: Direction) -> bool {
			self.owned && direction.is_horizontal()
		}

		fn handle_event(&mut self, _ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
			if let InputEvent::Key { key_name, pressed: true, .. } = event {
				self.log.borrow_mut().push(key_name.clone());
				return EventResponse::Handled;
			}
			EventResponse::Ignored
		}
	}

	struct Panel;

	impl Widget for Panel {
		fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
			constraints.max_size()
		}

		fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}
	}

	/// Three rows of three, all of 40 by 20 with a gap of 10. The middle one owns the arrows to its sides.
	fn grid() -> (UiTree, Vec<ObjectID>, Rc<RefCell<Vec<String>>>) {
		let log = Rc::new(RefCell::new(Vec::new()));
		let mut tree = UiTree::new();
		let root = tree.insert_root(Panel);
		tree.set_bounds(root, Rect::new(0.0, 0.0, 140.0, 80.0));
		let ids = (0..9)
			.map(|i| {
				let id = tree.insert_child(root, Key { owned: i == 4, log: log.clone() });
				tree.set_bounds(id, Rect::new((i % 3) as f32 * 50.0, (i / 3) as f32 * 30.0, 40.0, 20.0));
				id
			})
			.collect();
		(tree, ids, log)
	}

	#[test]
	fn the_focus_goes_to_the_widget_that_way() {
		let (mut tree, ids, _) = grid();
		assert!(tree.focus_direction(Direction::Down));
		assert_eq!(tree.focused_node, Some(ids[0]));
		for (direction, next) in [
			(Direction::Right, 1),
			(Direction::Down, 4),
			(Direction::Down, 7),
			(Direction::Left, 6),
			(Direction::Up, 3),
			(Direction::Up, 0),
		] {
			assert!(tree.focus_direction(direction));
			assert_eq!(tree.focused_node, Some(ids[next]), "{direction:?}");
		}
		assert!(!tree.focus_direction(Direction::Up));
		assert_eq!(tree.focused_node, Some(ids[0]));
	}

	#[test]
	fn an_arrow_goes_to_the_widget_that_owns_it() {
		let (mut tree, ids, log) = grid();
		tree.set_focus(Some(ids[4]));
		tree.dispatch_gamepad(GamepadInput::Move(Direction::Left));
		assert_eq!((tree.focused_node, log.borrow().as_slice()), (Some(ids[4]), &["ArrowLeft".to_string()][..]));
		tree.dispatch_gamepad(GamepadInput::Next { forward: true });
		assert_eq!(tree.focused_node, Some(ids[5]));
		tree.dispatch_gamepad(GamepadInput::Move(Direction::Left));
		assert_eq!(tree.focused_node, Some(ids[4]));
		tree.dispatch_gamepad(GamepadInput::Activate);
		assert_eq!(log.borrow().last().unwrap(), "Enter");
	}

	#[test]
	fn the_focus_enters_and_leaves_a_container() {
		let (mut tree, ids, log) = grid();
		let outer = tree.insert_root(Key { owned: false, log });
		tree.set_bounds(outer, Rect::new(0.0, 100.0, 140.0, 100.0));
		let inner = tree.insert_child(outer, Key { owned: false, log: Rc::default() });
		tree.set_bounds(inner, Rect::new(10.0, 120.0, 40.0, 20.0));

		tree.set_focus(Some(ids[6]));
		for (direction, next) in [(Direction::Down, outer), (Direction::Down, inner), (Direction::Up, outer)] {
			assert!(tree.focus_direction(direction));
			assert_eq!(tree.focused_node, Some(next));
		}
	}
}
