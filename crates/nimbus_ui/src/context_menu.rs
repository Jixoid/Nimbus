// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

use nimbus_core::{
	BoxConstraints, ButtonState, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, ObjectID, UiTree, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::popup::PopupItem;


const FONT_SIZE: f32 = 13.0;
const ROW: f32 = 26.0;
const SEPARATOR: f32 = 9.0;
const PADDING: f32 = 5.0;

/// A menu at a point of the window, such as the one of a right click. It covers the window, and removes itself on a
/// choice, a click beside it or Escape. Submenus are not supported.
pub struct ContextMenu {
	items: Vec<PopupItem>,
	at: Vec2<f32>,
	hovered: Option<usize>,
	on_action: MethodCallback,
	card: Rect<f32>,
}

impl ContextMenu {
	/// Opens it with the focus, near `at`. `on_action` gets the action of the chosen item.
	pub fn open<M, F: IntoMethod<M>>(tree: &mut UiTree, at: Vec2<f32>, items: Vec<PopupItem>, on_action: F) -> ObjectID {
		let menu = Self { items, at, hovered: None, on_action: MethodCallback::new(on_action), card: Rect::ZERO };
		let id = tree.insert_root(menu);
		tree.set_focus(Some(id));
		id
	}

	fn is_separator(item: &PopupItem) -> bool {
		item.text == "-"
	}

	fn can_choose(&self, i: usize) -> bool {
		self.items.get(i).is_some_and(|item| !Self::is_separator(item) && !item.disabled)
	}

	fn row_rect(&self, index: usize) -> Rect<f32> {
		let above: f32 = self.items[..index].iter().map(|i| if Self::is_separator(i) { SEPARATOR } else { ROW }).sum();
		let height = if Self::is_separator(&self.items[index]) { SEPARATOR } else { ROW };
		Rect::new(self.card.x() + PADDING, self.card.y() + PADDING + above, self.card.width() - PADDING * 2.0, height)
	}

	fn row_at(&self, p: Vec2<f32>) -> Option<usize> {
		(0..self.items.len()).find(|&i| self.row_rect(i).contains_point(p) && self.can_choose(i))
	}

	fn close(ctx: &mut EventCtx) {
		let id = ctx.node_id();
		ctx.task_queue().push_tree(move |tree: &mut UiTree| tree.remove(id));
		ctx.request_redraw();
	}

	fn choose(&self, ctx: &mut EventCtx, index: usize) {
		if let Some(action) = &self.items[index].action {
			self.on_action.call1(action.clone());
		}
		Self::close(ctx);
	}

	fn step(&mut self, forward: bool) {
		let n = self.items.len();
		let from = self.hovered.unwrap_or(if forward { n - 1 } else { 0 });
		let next = (1..=n).map(|d| if forward { (from + d) % n } else { (from + n * 2 - d) % n });
		self.hovered = next.into_iter().find(|&i| self.can_choose(i));
	}
}

impl Widget for ContextMenu {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(constraints.max_size());
		let mut width = 170.0f32;
		for item in &self.items {
			let shortcut = item.shortcut.as_deref().map_or(0.0, |s| ctx.measure_text(s, FONT_SIZE * 0.88).0 + 28.0);
			width = width.max(ctx.measure_text(&item.text, FONT_SIZE).0 + shortcut + 34.0);
		}
		let height = self.items.iter().map(|i| if Self::is_separator(i) { SEPARATOR } else { ROW }).sum::<f32>() + PADDING * 2.0;
		let x = self.at.x.min(size.x - width - 4.0).max(4.0);
		let y = if self.at.y + height > size.y - 4.0 { (self.at.y - height).max(4.0) } else { self.at.y };
		self.card = Rect::new(x, y, width, height);
		size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let monet = &ctx.theme.monet;
		canvas.draw(
			RectShape::new(self.card, monet[MonetRole::SurfaceContainerHigh])
				.radius(ctx.theme.radius.medium)
				.shadow(Color::new(0.0, 0.0, 0.0, 0.4), Vec2::new(0.0, 4.0), 14.0)
				.border(monet[MonetRole::SurfaceOutlineVariant], ctx.theme.stroke.thin),
		);
		for (i, item) in self.items.iter().enumerate() {
			let r = self.row_rect(i);
			if Self::is_separator(item) {
				canvas.draw(RectShape::new(Rect::new(r.x() + 6.0, r.center().y, r.width() - 12.0, 1.0), monet[MonetRole::SurfaceOutlineVariant]));
				continue;
			}
			let hovered = self.hovered == Some(i);
			if hovered {
				canvas.draw(RectShape::new(r, monet[MonetRole::Primary]).radius(ctx.theme.radius.xsmall));
			}
			let mut color = monet[if hovered { MonetRole::OnPrimary } else { MonetRole::OnSurface }];
			if item.disabled {
				color.a *= 0.4;
			}
			let font = Font::of(None, FONT_SIZE);
			let (_, h) = font.measure_text(&item.text);
			canvas.draw(TextShape::new(&item.text, font, FONT_SIZE, Vec2::new(r.x() + 12.0, r.center().y - h * 0.5), color));
			if let Some(shortcut) = &item.shortcut {
				let font = Font::of(None, FONT_SIZE * 0.88);
				let (w, h) = font.measure_text(shortcut);
				color.a *= 0.65;
				canvas.draw(TextShape::new(shortcut, font, FONT_SIZE * 0.88, Vec2::new(r.max.x - w - 10.0, r.center().y - h * 0.5), color));
			}
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::PointerMoved { position } => {
				let hovered = self.row_at(*position);
				if hovered != self.hovered {
					self.hovered = hovered;
					ctx.request_redraw();
				}
			}
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } if !self.card.contains_point(*position) => Self::close(ctx),
			InputEvent::PointerButton { state: ButtonState::Released, position, .. } => {
				if let Some(i) = self.row_at(*position) {
					self.choose(ctx, i);
				}
			}
			InputEvent::Key { key_name, pressed: true, .. } => match key_name.as_str() {
				"Escape" => Self::close(ctx),
				"ArrowDown" | "ArrowUp" if !self.items.is_empty() => {
					self.step(key_name == "ArrowDown");
					ctx.request_redraw();
				}
				"Enter" => {
					if let Some(i) = self.hovered {
						self.choose(ctx, i);
					}
				}
				_ => {}
			},
			InputEvent::PointerScroll { .. } => {}
			_ => return EventResponse::Ignored,
		}
		EventResponse::Handled
	}
}


#[cfg(test)]
mod tests {
	use std::cell::RefCell;
	use std::rc::Rc;

	use nimbus_core::MouseButton;

	use super::*;

	#[test]
	fn a_choice_reports_its_action_and_closes_the_menu() {
		let mut tree = UiTree::new();
		let chosen = Rc::new(RefCell::new(Vec::new()));
		let log = Rc::clone(&chosen);
		let items = vec![
			PopupItem::builder().text("Copy").action("copy").build(),
			PopupItem::separator(),
			PopupItem::builder().text("Delete").action("delete").build(),
		];
		let id = ContextMenu::open(&mut tree, Vec2::new(390.0, 290.0), items, move |a: String| log.borrow_mut().push(a));
		tree.layout_all(Vec2::new(400.0, 300.0));
		let at = tree.get_widget::<ContextMenu>(id).unwrap().row_rect(2).center();
		assert!(at.x < 400.0 && at.y < 290.0, "it stays in the window: {at:?}");
		tree.dispatch_pointer_move(at);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, at);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, at);
		tree.process_tasks();
		assert_eq!(*chosen.borrow(), ["delete"]);
		assert!(tree.node(id).is_none());
	}

	#[test]
	fn a_menu_that_a_press_opens_keeps_the_focus() {
		let mut tree = UiTree::new();
		let tasks = tree.task_queue.clone();
		let editor = crate::CodeEditor::builder().text("a").on_request(move |_| {
			tasks.push_tree(|tree| {
				ContextMenu::open(tree, Vec2::new(10.0, 10.0), vec![PopupItem::builder().text("Copy").action("copy").build()], |_: String| {});
			});
		});
		tree.insert_root(editor.build());
		tree.layout_all(Vec2::new(400.0, 300.0));
		tree.dispatch_pointer_button(MouseButton::Right, ButtonState::Pressed, Vec2::new(100.0, 10.0));
		tree.process_tasks();
		assert_eq!(tree.roots.len(), 2);
		tree.dispatch_key(&InputEvent::Key { key_name: "Escape".into(), text: None, pressed: true });
		tree.process_tasks();
		assert_eq!(tree.roots.len(), 1);
	}
}
