// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{BoxConstraints, ButtonState, Cursor, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, LayoutCtx, MouseButton, Widget};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, RectShape};
use nimbus_theme::MonetRole;


/// Two children side by side (or one above the other), with a bar between them that can be dragged.
pub struct SplitView {
	pub vertical: bool,
	/// The size of the second child, in points.
	pub second: f32,
	pub gap: f32,
	/// The least size of each child.
	pub min: f32,
	drag: Option<f32>,
	hovered: bool,
	bar: Cell<Rect<f32>>,
	/// The most that `second` can be in the room there is.
	most: f32,
}

impl SplitView {
	/// Side by side; the second child is `second` points wide.
	pub fn horizontal(second: f32) -> Self {
		Self { vertical: false, second, gap: 8.0, min: 80.0, drag: None, hovered: false, bar: Cell::new(Rect::ZERO), most: f32::INFINITY }
	}

	/// One above the other; the lower child is `second` points high.
	pub fn vertical(second: f32) -> Self {
		Self { vertical: true, ..Self::horizontal(second) }
	}

	fn along(&self, v: Vec2<f32>) -> f32 {
		if self.vertical { v.y } else { v.x }
	}
}

impl Widget for SplitView {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(constraints.max_size());
		let room = (self.along(size) - self.gap).max(0.0);
		let second = self.second.clamp(self.min.min(room * 0.5), (room - self.min).max(room * 0.5));
		self.most = (room - self.min).max(room * 0.5);
		let first = room - second;
		let (v, all) = (self.vertical, size);
		let part = |length: f32| if v { Vec2::new(all.x, length) } else { Vec2::new(length, all.y) };
		let place = |at: f32| if v { Vec2::new(0.0, at) } else { Vec2::new(at, 0.0) };
		for (child, (length, at)) in ctx.children().into_iter().zip([(first, 0.0), (second, first + self.gap)]) {
			ctx.layout_child(child, BoxConstraints::tight(part(length)));
			ctx.set_child_position(child, place(at));
		}
		let (at, bar) = (place(first), part(self.gap));
		self.bar.set(Rect::new(at.x, at.y, bar.x, bar.y));
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		if !self.hovered && self.drag.is_none() && !(ctx.focused && ctx.focus_visible) {
			return;
		}
		let bar = self.bar.get();
		let (at, inset) = (ctx.bounds.min + bar.min, self.gap * 0.5 - 1.0);
		let line = if self.vertical {
			Rect::new(at.x, at.y + inset, bar.width(), 2.0)
		} else {
			Rect::new(at.x + inset, at.y, 2.0, bar.height())
		};
		canvas.draw(RectShape::new(line, ctx.theme.monet[MonetRole::Primary]));
	}

	fn cursor(&self) -> Cursor {
		match (self.hovered || self.drag.is_some(), self.vertical) {
			(false, _) => Cursor::Default,
			(true, false) => Cursor::EwResize,
			(true, true) => Cursor::NsResize,
		}
	}

	/// The arrows move the bar.
	fn focusable(&self) -> bool {
		true
	}

	/// The bar shows it.
	fn draws_focus(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		direction.is_horizontal() != self.vertical
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			// Those that a child left are not for the bar.
			InputEvent::Key { key_name, pressed: true, .. } if ctx.is_focused() && !ctx.modifiers().blocks_text() => {
				let step = match (key_name.as_str(), self.vertical) {
					("ArrowLeft", false) | ("ArrowUp", true) => 16.0,
					("ArrowRight", false) | ("ArrowDown", true) => -16.0,
					_ => return EventResponse::Ignored,
				};
				self.second = (self.second.min(self.most) + step).min(self.most).max(self.min);
				ctx.request_layout();
			}
			InputEvent::PointerButton { button: MouseButton::Left, state: ButtonState::Pressed, position }
				if self.bar.get().contains_point(*position - ctx.bounds().min) =>
			{
				self.drag = Some(self.along(*position) + self.second);
			}
			InputEvent::PointerButton { state: ButtonState::Released, .. } | InputEvent::PointerCancel if self.drag.is_some() => self.drag = None,
			InputEvent::PointerMoved { position } => {
				if let Some(end) = self.drag {
					self.second = (end - self.along(*position)).max(self.min);
					ctx.request_layout();
					return EventResponse::Handled;
				}
				let over = self.bar.get().contains_point(*position - ctx.bounds().min);
				if over != self.hovered {
					self.hovered = over;
					ctx.request_redraw();
				}
				return EventResponse::Ignored;
			}
			InputEvent::PointerLeft if self.hovered => self.hovered = false,
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}
}
