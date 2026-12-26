// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{
	BackAnimator, BackEvent, BackStep, BoxConstraints, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback,
	ObjectID, UiTree, Widget,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::Canvas2D;


/// Layered navigation stack with built-in Material 3 predictive back transitions.
///
/// The top page sits over the previous page; on Android 14+ live back gestures scrub
/// the top page away, and on Android 10-13 or desktops a committed back plays a smooth
/// synthesized slide-out before popping.
pub struct PageStack {
	stack: Vec<ObjectID>,
	back: BackAnimator,
	pub reduced_motion: bool,
	pub on_pop: Option<MethodCallback>,
	last_bounds: Cell<Rect<f32>>,
	was_animating: Cell<bool>,
	pending_pop: bool,
}

impl Default for PageStack {
	fn default() -> Self {
		Self {
			stack: Vec::new(),
			back: BackAnimator::new(),
			reduced_motion: false,
			on_pop: None,
			last_bounds: Cell::new(Rect::ZERO),
			was_animating: Cell::new(false),
			pending_pop: false,
		}
	}
}

impl PageStack {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> PageStackBuilder {
		PageStackBuilder::new()
	}

	pub fn depth(&self) -> usize {
		self.stack.len()
	}

	pub fn current(&self) -> Option<ObjectID> {
		self.stack.last().copied()
	}

	pub fn previous(&self) -> Option<ObjectID> {
		if self.stack.len() >= 2 {
			Some(self.stack[self.stack.len() - 2])
		} else {
			None
		}
	}

	/// Pushes an existing child page onto the navigation stack and updates visibility.
	pub fn push_id(tree: &mut UiTree, stack_id: ObjectID, page_id: ObjectID) {
		let to_hide: Vec<ObjectID> = {
			let Some(ps) = tree.get_widget_mut::<PageStack>(stack_id) else {
				return;
			};
			ps.stack.retain(|&id| id != page_id);
			let prev = ps.stack.clone();
			ps.stack.push(page_id);
			ps.back = BackAnimator::new();
			ps.pending_pop = false;
			prev
		};
		for id in to_hide {
			tree.set_visible(id, false);
		}
		tree.set_visible(page_id, true);
		tree.needs_layout = true;
		tree.needs_redraw = true;
	}

	/// Pops the top page immediately without animation (e.g. from an in-app button).
	pub fn pop_id(tree: &mut UiTree, stack_id: ObjectID) -> Option<ObjectID> {
		let (popped, new_top, on_pop) = {
			let ps = tree.get_widget_mut::<PageStack>(stack_id)?;
			if ps.stack.len() <= 1 {
				return None;
			}
			let popped = ps.stack.pop()?;
			let new_top = ps.stack.last().copied();
			ps.back = BackAnimator::new();
			ps.pending_pop = false;
			let cb = ps.on_pop.clone();
			(popped, new_top, cb)
		};
		tree.set_visible(popped, false);
		if let Some(top) = new_top {
			tree.set_visible(top, true);
		}
		if let Some(cb) = on_pop {
			cb.call0();
		}
		tree.needs_layout = true;
		tree.needs_redraw = true;
		Some(popped)
	}

	/// Syncs page visibility during an active predictive back gesture so the previous page shows underneath.
	pub fn sync_visibility(tree: &mut UiTree, stack_id: ObjectID) {
		let (show_prev, cur, prev, all) = {
			let Some(ps) = tree.get_widget::<PageStack>(stack_id) else {
				return;
			};
			(ps.back.is_active(), ps.current(), ps.previous(), ps.stack.clone())
		};
		for id in all {
			let vis = Some(id) == cur || (show_prev && Some(id) == prev);
			tree.set_visible(id, vis);
		}
	}

	fn finish_pop(&mut self, ctx: &mut EventCtx) {
		if self.stack.len() <= 1 {
			return;
		}
		let popped = self.stack.pop();
		let new_top = self.stack.last().copied();
		let stack_id = ctx.node_id();
		let cb = self.on_pop.clone();
		ctx.task_queue().push_tree(move |tree| {
			if let Some(p) = popped {
				tree.set_visible(p, false);
			}
			if let Some(top) = new_top {
				tree.set_visible(top, true);
			}
			let _ = stack_id;
			tree.needs_layout = true;
			tree.needs_redraw = true;
		});
		if let Some(cb) = cb {
			cb.call0();
		}
		ctx.request_layout();
		ctx.request_redraw();
	}
}

impl Widget for PageStack {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let was_active = self.back.is_active();
		let mut popped_now = false;
		if self.pending_pop && self.back.poll() == BackStep::Complete {
			self.pending_pop = false;
			if self.stack.len() > 1 {
				let popped = self.stack.pop();
				let new_top = self.stack.last().copied();
				let cb = self.on_pop.clone();
				if let Some(p) = popped {
					ctx.tree.set_visible(p, false);
				}
				if let Some(top) = new_top {
					ctx.tree.set_visible(top, true);
				}
				if let Some(cb) = cb {
					cb.call0();
				}
				popped_now = true;
			}
		} else {
			let _ = self.back.poll();
		}
		if was_active
			&& !self.back.is_active()
			&& !popped_now
			&& let Some(prev) = self.previous()
		{
			ctx.tree.set_visible(prev, false);
		}

		let children = ctx.children();
		if self.stack.is_empty() && !children.is_empty() {
			self.stack.push(children[0]);
		}
		let size = constraints.constrain(Vec2::new(
			if constraints.max_width.is_finite() { constraints.max_width } else { 360.0 },
			if constraints.max_height.is_finite() { constraints.max_height } else { 640.0 },
		));
		let tight = BoxConstraints::tight(size);
		let cur = self.current();
		let prev = if self.back.is_active() { self.previous() } else { None };
		for child in children {
			if Some(child) == cur || Some(child) == prev {
				ctx.layout_child(child, tight);
				ctx.set_child_position(child, Vec2::ZERO);
			}
		}
		size
	}

	fn draw(&self, ctx: &DrawCtx, _canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let animating = self.back.is_animating();
		if animating || self.was_animating.get() {
			ctx.request_redraw();
			ctx.request_layout();
		}
		self.was_animating.set(animating);
	}

	fn child_transform(&self, child: ObjectID) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		if Some(child) == self.current() && self.stack.len() > 1 {
			self.back.card_transform(self.last_bounds.get())
		} else if self.back.is_active() && Some(child) == self.previous() {
			self.back.underneath_transform(self.last_bounds.get())
		} else {
			None
		}
	}

	fn wants_back(&self) -> bool {
		self.stack.len() > 1 || self.back.is_active()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let InputEvent::Back(ev) = *event else {
			return EventResponse::Ignored;
		};
		if self.stack.len() <= 1 && !self.back.is_active() {
			return EventResponse::Ignored;
		}
		let step = self.back.feed(ev, self.reduced_motion);
		let stack_id = ctx.node_id();
		let prev = self.previous();
		let show_prev = self.back.is_active();
		if let Some(prev_id) = prev {
			ctx.task_queue().push_tree(move |tree| {
				tree.set_visible(prev_id, show_prev);
				let _ = stack_id;
				tree.needs_layout = true;
			});
		}
		match step {
			BackStep::Complete => {
				self.pending_pop = false;
				self.finish_pop(ctx);
			}
			BackStep::Ongoing => {
				if matches!(ev, BackEvent::Committed) {
					self.pending_pop = true;
				} else if matches!(ev, BackEvent::Cancelled) {
					self.pending_pop = false;
				}
				ctx.request_redraw();
			}
		}
		EventResponse::Handled
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_pop"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if method_name == "on_pop" {
			self.on_pop = Some(callback);
			true
		} else {
			false
		}
	}
}


#[derive(Default)]
pub struct PageStackBuilder {
	inner: PageStack,
}

impl PageStackBuilder {
	pub fn new() -> Self {
		Self { inner: PageStack::default() }
	}

	pub fn reduced_motion(mut self, reduced: bool) -> Self {
		self.inner.reduced_motion = reduced;
		self
	}

	pub fn on_pop<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_pop = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> PageStack {
		self.inner
	}
}

impl From<PageStackBuilder> for PageStack {
	fn from(builder: PageStackBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use crate::Stack;

	#[test]
	fn push_pop_and_back_complete() {
		let mut tree = UiTree::new();
		let stack = tree.insert_root(PageStack::builder().reduced_motion(true).build());
		let p1 = tree.insert_child(stack, Stack::default());
		let p2 = tree.insert_child(stack, Stack::default());
		tree.set_visible(p2, false);

		PageStack::push_id(&mut tree, stack, p1);
		assert!(!tree.wants_back());

		PageStack::push_id(&mut tree, stack, p2);
		assert!(tree.wants_back());
		assert_eq!(tree.get_widget::<PageStack>(stack).unwrap().depth(), 2);

		assert!(tree.dispatch_back(BackEvent::Committed));
		assert_eq!(tree.get_widget::<PageStack>(stack).unwrap().depth(), 1);
		assert!(!tree.wants_back());
	}
}
