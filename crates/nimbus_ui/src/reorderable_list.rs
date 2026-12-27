// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, LayoutCtx, MouseButton, Widget};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::MonetRole;

use crate::listview::ListView;


#[derive(Copy, Clone)]
struct DragState {
	index: usize,
	grab_offset_y: f32,
	pointer_y: f32,
}

pub type DragPreviewDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, usize) + Send>;

/// Wraps a `ListView` with trailing drag-handle reordering, edge auto-scroll,
/// floating drag preview, and long-press / right-click context menus.
pub struct ReorderableList {
	pub list: ListView,
	pub handle_hit_width: f32,
	dragging: Option<DragState>,
	draw_preview: Option<DragPreviewDrawer>,
	on_drag_state: Option<Box<dyn FnMut(Option<usize>) + Send>>,
	on_move: Box<dyn FnMut(usize, usize) + Send>,
	on_drop: Box<dyn FnMut() + Send>,
	on_menu: Option<Box<dyn FnMut(usize) + Send>>,
	suppress_release: bool,
	right_pressed: Option<usize>,
}

impl ReorderableList {
	pub fn new(
		list: ListView,
		on_move: impl FnMut(usize, usize) + Send + 'static,
		on_drop: impl FnMut() + Send + 'static,
	) -> Self {
		Self {
			list,
			handle_hit_width: 52.0,
			dragging: None,
			draw_preview: None,
			on_drag_state: None,
			on_move: Box::new(on_move),
			on_drop: Box::new(on_drop),
			on_menu: None,
			suppress_release: false,
			right_pressed: None,
		}
	}

	pub fn handle_hit_width(mut self, width: f32) -> Self {
		self.handle_hit_width = width.max(24.0);
		self
	}

	pub fn preview(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, usize) + Send + 'static) -> Self {
		self.draw_preview = Some(Box::new(drawer));
		self
	}

	pub fn on_drag_state(mut self, cb: impl FnMut(Option<usize>) + Send + 'static) -> Self {
		self.on_drag_state = Some(Box::new(cb));
		self
	}

	pub fn on_menu(mut self, cb: impl FnMut(usize) + Send + 'static) -> Self {
		self.on_menu = Some(Box::new(cb));
		self
	}

	fn row_step(&self) -> f32 {
		(self.list.row_height.max(16.0) + self.list.spacing).max(16.0)
	}

	fn count(&self) -> usize {
		self.list.item_count.unwrap_or(self.list.items.len())
	}

	fn row_at(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> Option<usize> {
		if !bounds.contains_point(pos) {
			return None;
		}
		let local_y = pos.y - bounds.y() + self.list.scroll.offset - self.list.padding;
		if local_y < 0.0 {
			return None;
		}
		let idx = (local_y / self.row_step()).floor() as usize;
		(idx < self.count()).then_some(idx)
	}

	fn clamped_row_at(&self, bounds: Rect<f32>, y: f32) -> Option<usize> {
		let total = self.count();
		if total == 0 {
			return None;
		}
		let local_y = y - bounds.y() + self.list.scroll.offset - self.list.padding;
		let idx = (local_y / self.row_step()).floor().clamp(0.0, (total - 1) as f32) as usize;
		Some(idx)
	}

	fn set_drag_state(&mut self, next: Option<usize>) {
		if let Some(cb) = &mut self.on_drag_state {
			cb(next);
		}
	}
}

impl Widget for ReorderableList {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		self.list.layout(ctx, constraints)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.list.draw(ctx, canvas);
		if let Some(drag) = self.dragging {
			let h = self.list.row_height.max(16.0);
			let y = (drag.pointer_y - drag.grab_offset_y).clamp(ctx.bounds.y(), (ctx.bounds.max.y - h).max(ctx.bounds.y()));
			let rect = Rect::new(ctx.bounds.x(), y, ctx.bounds.width(), h);
			let bg = ctx.theme.monet[MonetRole::SurfaceContainerHighest];
			canvas.draw(RectShape::new(rect, bg).shadow(Color::new(0.0, 0.0, 0.0, 0.35), Vec2::new(0.0, 4.0), 12.0));
			if let Some(draw_preview) = &self.draw_preview {
				draw_preview(ctx, canvas, rect, drag.index);
			}
		}
	}

	fn cursor(&self) -> Cursor {
		if self.dragging.is_some() {
			Cursor::Grabbing
		} else {
			self.list.cursor()
		}
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		self.dragging.is_some()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} if position.x >= bounds.max.x - self.handle_hit_width => {
				if let Some(idx) = self.row_at(bounds, *position) {
					let _ = self.list.handle_event(ctx, &InputEvent::PointerCancel);
					let row_top = bounds.y() + self.list.padding + idx as f32 * self.row_step() - self.list.scroll.offset;
					let grab_offset_y = (position.y - row_top).clamp(0.0, self.list.row_height.max(16.0));
					self.dragging = Some(DragState {
						index: idx,
						grab_offset_y,
						pointer_y: position.y,
					});
					self.set_drag_state(Some(idx));
					self.suppress_release = true;
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerMoved { position } if self.dragging.is_some() => {
				let mut drag = self.dragging.unwrap();
				drag.pointer_y = position.y;

				let edge = 44.0;
				if position.y < bounds.y() + edge {
					self.list.scroll.apply_scroll(10.0);
				} else if position.y > bounds.max.y - edge {
					self.list.scroll.apply_scroll(-10.0);
				}

				if let Some(target) = self.clamped_row_at(bounds, position.y)
					&& target != drag.index
				{
					(self.on_move)(drag.index, target);
					drag.index = target;
					self.set_drag_state(Some(target));
				}
				self.dragging = Some(drag);
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} if self.dragging.is_some() => {
				self.dragging = None;
				self.suppress_release = false;
				self.set_drag_state(None);
				(self.on_drop)();
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerCancel if self.dragging.is_some() => {
				self.dragging = None;
				self.suppress_release = false;
				self.set_drag_state(None);
				(self.on_drop)();
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::LongPress { position } if self.on_menu.is_some() => {
				if self.dragging.is_none()
					&& let Some(idx) = self.row_at(bounds, *position)
				{
					let _ = self.list.handle_event(ctx, &InputEvent::PointerCancel);
					self.suppress_release = true;
					if let Some(cb) = &mut self.on_menu {
						cb(idx);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				return EventResponse::Ignored;
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} if self.suppress_release => {
				self.suppress_release = false;
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				..
			} => {
				self.suppress_release = false;
			}
			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Pressed,
				position,
			} if self.on_menu.is_some() => {
				if let Some(idx) = self.row_at(bounds, *position) {
					self.right_pressed = Some(idx);
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Released,
				position,
			} if self.right_pressed.is_some() => {
				let started = self.right_pressed.take().unwrap();
				if self.row_at(bounds, *position) == Some(started)
					&& let Some(cb) = &mut self.on_menu
				{
					cb(started);
				}
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::PointerCancel => {
				self.suppress_release = false;
				self.right_pressed = None;
			}
			_ => {}
		}
		self.list.handle_event(ctx, event)
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use std::sync::atomic::{AtomicUsize, Ordering};
	use std::sync::{Arc, Mutex};

	#[test]
	fn handle_drag_reorders_without_selecting() {
		let selected = Arc::new(AtomicUsize::new(0));
		let moves = Arc::new(Mutex::new(Vec::<(usize, usize)>::new()));
		let drops = Arc::new(AtomicUsize::new(0));

		let sel = selected.clone();
		let mv = moves.clone();
		let dr = drops.clone();
		let lv = ListView::builder()
			.item_count(3)
			.row_height(64.0)
			.spacing(0.0)
			.padding(0.0)
			.on_select(move |_: usize| {
				sel.fetch_add(1, Ordering::Relaxed);
			})
			.build();
		let rl = ReorderableList::new(
			lv,
			move |from, to| mv.lock().unwrap().push((from, to)),
			move || {
				dr.fetch_add(1, Ordering::Relaxed);
			},
		);

		let mut tree = UiTree::new();
		let _id = tree.insert_root(rl);
		tree.layout_all(Vec2::new(360.0, 256.0));

		let start = Vec2::new(340.0, 32.0);
		let dest = Vec2::new(340.0, 150.0);
		let _ = tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, start);
		let _ = tree.dispatch_pointer_move(dest);
		let _ = tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, dest);

		assert_eq!(selected.load(Ordering::Relaxed), 0);
		assert_eq!(*moves.lock().unwrap(), vec![(0, 2)]);
		assert_eq!(drops.load(Ordering::Relaxed), 1);
	}
}
