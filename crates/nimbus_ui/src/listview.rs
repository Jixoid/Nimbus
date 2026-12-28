// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::scroll::ScrollState;


#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
	pub id: String,
	pub title: String,
	pub subtitle: Option<String>,
	pub trailing: Option<String>,
	pub badge: Option<String>,
}

impl ListItem {
	pub fn new(title: impl Into<String>) -> Self {
		let title = title.into();
		Self {
			id: title.clone(),
			title,
			subtitle: None,
			trailing: None,
			badge: None,
		}
	}

	pub fn with_id(mut self, id: impl Into<String>) -> Self {
		self.id = id.into();
		self
	}

	pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
		self.subtitle = Some(subtitle.into());
		self
	}

	pub fn with_trailing(mut self, trailing: impl Into<String>) -> Self {
		self.trailing = Some(trailing.into());
		self
	}

	pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
		self.badge = Some(badge.into());
		self
	}
}


#[derive(Copy, Clone, Debug)]
pub struct ListItemCtx {
	pub index: usize,
	pub bounds: Rect<f32>,
	pub selected: bool,
	pub hovered: bool,
	pub pressed: bool,
}

pub type ListItemDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, ListItemCtx) + Send>;


/// Fixed-height virtualized vertical list. Draws and hit-tests only the visible window.
pub struct ListView {
	pub items: Vec<ListItem>,
	/// Overrides `items.len()` when using a custom `draw_item` delegate without materializing `ListItem` values.
	pub item_count: Option<usize>,
	pub row_height: f32,
	pub spacing: f32,
	pub padding: f32,
	pub selected: Option<usize>,
	pub scroll: ScrollState,
	/// Whether the thumb is drawn and can be dragged. Without it the list scrolls all the same.
	pub scrollbar: bool,
	pub background: Option<DColor>,
	pub draw_item: Option<ListItemDrawer>,
	pub on_select: Option<MethodCallback>,
	pub on_activate: Option<MethodCallback>,
	hovered_index: Option<usize>,
	pressed_index: Option<usize>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for ListView {
	fn default() -> Self {
		Self {
			items: Vec::new(),
			item_count: None,
			row_height: 56.0,
			spacing: 4.0,
			padding: 4.0,
			selected: None,
			scroll: ScrollState::new(),
			scrollbar: true,
			background: None,
			draw_item: None,
			on_select: None,
			on_activate: None,
			hovered_index: None,
			pressed_index: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl ListView {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> ListViewBuilder {
		ListViewBuilder::new()
	}

	pub fn len(&self) -> usize {
		self.item_count.unwrap_or(self.items.len())
	}

	pub fn is_empty(&self) -> bool {
		self.len() == 0
	}

	fn stride(&self) -> f32 {
		(self.row_height.max(16.0) + self.spacing.max(0.0)).max(16.0)
	}

	fn content_height(&self) -> f32 {
		let count = self.len();
		if count == 0 {
			return self.padding * 2.0;
		}
		let rh = self.row_height.max(16.0);
		let sp = self.spacing.max(0.0);
		self.padding * 2.0 + count as f32 * rh + (count - 1) as f32 * sp
	}

	/// Returns the visible index range `[start..end)` for the given viewport height, with 1-row overscan.
	pub fn visible_range(&self, viewport_height: f32) -> std::ops::Range<usize> {
		let count = self.len();
		if count == 0 || viewport_height <= 0.0 {
			return 0..0;
		}
		let step = self.stride();
		let top = (self.scroll.offset - self.padding).max(0.0);
		let bottom = (self.scroll.offset + viewport_height - self.padding).max(0.0);
		let first = ((top / step).floor() as isize - 1).max(0) as usize;
		let last = ((bottom / step).ceil() as usize + 2).min(count);
		first.min(count)..last
	}

	fn row_rect(&self, bounds: Rect<f32>, index: usize) -> Rect<f32> {
		let rh = self.row_height.max(16.0);
		let y = bounds.y() + self.padding + index as f32 * self.stride() - self.scroll.offset;
		let w = (bounds.width() - self.padding * 2.0).max(0.0);
		Rect::new(bounds.x() + self.padding, y, w, rh)
	}

	fn index_at(&self, bounds: Rect<f32>, position: Vec2<f32>) -> Option<usize> {
		if !bounds.contains_point(position) {
			return None;
		}
		let count = self.len();
		if count == 0 {
			return None;
		}
		let local_y = position.y - bounds.y() + self.scroll.offset - self.padding;
		if local_y < 0.0 {
			return None;
		}
		let step = self.stride();
		let rh = self.row_height.max(16.0);
		let idx = (local_y / step).floor() as usize;
		if idx >= count {
			return None;
		}
		let offset_in_row = local_y - idx as f32 * step;
		if offset_in_row <= rh { Some(idx) } else { None }
	}

	fn select_and_reveal(&mut self, index: usize, notify: bool) {
		let count = self.len();
		if count == 0 {
			return;
		}
		let idx = index.min(count - 1);
		self.selected = Some(idx);
		let start = self.padding + idx as f32 * self.stride();
		let end = start + self.row_height.max(16.0);
		self.scroll.show(start, end);
		if notify && let Some(cb) = &mut self.on_select {
			cb.call1(idx);
		}
	}

	fn draw_default_item(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, item_ctx: ListItemCtx) {
		let Some(item) = self.items.get(item_ctx.index) else {
			return;
		};
		let rect = item_ctx.bounds;
		let monet = &ctx.theme.monet;

		let bg = if item_ctx.pressed {
			monet[MonetRole::SurfaceContainerHighest]
		} else if item_ctx.selected {
			monet[MonetRole::PrimaryContainer]
		} else if item_ctx.hovered {
			monet[MonetRole::SurfaceContainerHigh]
		} else {
			monet[MonetRole::SurfaceContainerLow]
		};
		canvas.draw(RectShape::new(rect, bg).radius(ctx.theme.radius.medium));

		let title_color = if item_ctx.selected {
			monet[MonetRole::OnPrimaryContainer]
		} else {
			monet[MonetRole::OnSurface]
		};
		let sub_color = if item_ctx.selected {
			monet[MonetRole::OnPrimaryContainer]
		} else {
			monet[MonetRole::OnSurfaceVariant]
		};

		let mut text_x = rect.x() + 12.0;
		if let Some(badge) = &item.badge {
			let bsize = (rect.height() - 20.0).clamp(24.0, 40.0);
			let brect = Rect::new(text_x, rect.y() + (rect.height() - bsize) * 0.5, bsize, bsize);
			let bbg = if item_ctx.selected {
				monet[MonetRole::Primary]
			} else {
				monet[MonetRole::SurfaceContainerHigh]
			};
			let bfg = if item_ctx.selected {
				monet[MonetRole::OnPrimary]
			} else {
				monet[MonetRole::OnSurfaceVariant]
			};
			canvas.draw(RectShape::new(brect, bbg).radius(8.0));
			let bf = Font::of(None, 12.5);
			let (bw, bh) = bf.measure_text(badge);
			canvas.draw(TextShape::new(
				badge,
				bf,
				12.5,
				Vec2::new(brect.x() + (bsize - bw) * 0.5, brect.y() + (bsize - bh) * 0.5),
				bfg,
			));
			text_x += bsize + 12.0;
		}

		let mut right_edge = rect.max.x - 12.0;
		if let Some(trailing) = &item.trailing {
			let tf = Font::of(None, 12.5);
			let (tw, th) = tf.measure_text(trailing);
			let tx = right_edge - tw;
			let ty = rect.y() + (rect.height() - th) * 0.5;
			canvas.draw(TextShape::new(trailing, tf, 12.5, Vec2::new(tx, ty), sub_color));
			right_edge = tx - 10.0;
		}

		let avail_w = (right_edge - text_x).max(10.0);
		let title_font = Font::of(None, 14.5);
		let title_txt = title_font.fit(&item.title, avail_w);
		let (_, th) = title_font.measure_text(&title_txt);

		if let Some(subtitle) = &item.subtitle {
			let sub_font = Font::of(None, 12.0);
			let sub_txt = sub_font.fit(subtitle, avail_w);
			let (_, sh) = sub_font.measure_text(&sub_txt);
			let total = th + 2.0 + sh;
			let y = rect.y() + (rect.height() - total) * 0.5;
			canvas.draw(TextShape::new(&title_txt, title_font, 14.5, Vec2::new(text_x, y), title_color));
			canvas.draw(TextShape::new(&sub_txt, sub_font, 12.0, Vec2::new(text_x, y + th + 2.0), sub_color));
		} else {
			let y = rect.y() + (rect.height() - th) * 0.5;
			canvas.draw(TextShape::new(&title_txt, title_font, 14.5, Vec2::new(text_x, y), title_color));
		}
	}
}

impl Widget for ListView {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::List, "").item(self.items.iter().map(|item| item.title.as_str()), self.selected))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			280.0
		};
		let h = if constraints.max_height.is_finite() {
			constraints.max_height
		} else {
			self.content_height().min(320.0)
		};
		let final_size = constraints.constrain(Vec2::new(w, h));
		self.scroll.update(self.content_height(), final_size.y);
		self.scroll.sync();
		final_size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		if self.scroll.is_animating() {
			ctx.request_layout();
			ctx.request_redraw();
		}

		if let Some(bg) = self.background {
			canvas.draw(RectShape::new(ctx.bounds, bg.get(&ctx.theme.monet)));
		}

		let range = self.visible_range(ctx.bounds.height());
		canvas.push_clip(ctx.bounds);
		let stretch = self.scroll.stretch_transform(ctx.bounds, true);
		if let Some((origin, scale)) = stretch {
			canvas.push_stretch(origin, scale);
		}

		for idx in range {
			let rect = self.row_rect(ctx.bounds, idx);
			let item_ctx = ListItemCtx {
				index: idx,
				bounds: rect,
				selected: self.selected == Some(idx),
				hovered: self.hovered_index == Some(idx),
				pressed: self.pressed_index == Some(idx),
			};
			if let Some(drawer) = &self.draw_item {
				drawer(ctx, canvas, item_ctx);
			} else {
				self.draw_default_item(ctx, canvas, item_ctx);
			}
		}

		if stretch.is_some() {
			canvas.pop_stretch();
		}
		canvas.pop_clip();

		if self.scrollbar {
			self.scroll.draw(canvas, ctx.bounds, true, ctx.theme);
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn cursor(&self) -> Cursor {
		if self.hovered_index.is_some() {
			Cursor::Pointer
		} else {
			Cursor::Default
		}
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		!direction.is_horizontal()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);

		let for_thumb = matches!(event, InputEvent::PointerButton { .. } | InputEvent::PointerMoved { .. });
		if (self.scrollbar || !for_thumb) && self.scroll.handle_event(ctx, event, bounds, true) == EventResponse::Handled {
			if matches!(event, InputEvent::TouchScroll { .. } | InputEvent::PointerScroll { .. }) {
				self.pressed_index = None;
			}
			return EventResponse::Handled;
		}

		match event {
			InputEvent::PointerMoved { position } => {
				let next = self.index_at(bounds, *position);
				if next != self.hovered_index {
					self.hovered_index = next;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}
			InputEvent::PointerLeft => {
				if self.hovered_index.take().is_some() {
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}
			InputEvent::PointerCancel => {
				self.pressed_index = None;
				ctx.request_redraw();
				EventResponse::Ignored
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if let Some(idx) = self.index_at(bounds, *position) {
					self.pressed_index = Some(idx);
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				let pressed = self.pressed_index.take();
				let hit = self.index_at(bounds, *position);
				if let (Some(p), Some(h)) = (pressed, hit)
					&& p == h
				{
					self.select_and_reveal(h, true);
					if ctx.click_count() >= 2
						&& let Some(cb) = &mut self.on_activate
					{
						cb.call1(h);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if pressed.is_some() {
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}
			InputEvent::Key { key_name, pressed: true, .. } => {
				let count = self.len();
				if count == 0 {
					return EventResponse::Ignored;
				}
				let page = ((bounds.height() / self.stride()).floor() as usize).max(1);
				match key_name.as_str() {
					"ArrowDown" => {
						let next = self.selected.map_or(0, |i| (i + 1).min(count - 1));
						self.select_and_reveal(next, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"ArrowUp" => {
						let next = self.selected.map_or(0, |i| i.saturating_sub(1));
						self.select_and_reveal(next, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"Home" => {
						self.select_and_reveal(0, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"End" => {
						self.select_and_reveal(count - 1, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"PageDown" => {
						let next = self.selected.map_or(0, |i| (i + page).min(count - 1));
						self.select_and_reveal(next, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"PageUp" => {
						let next = self.selected.map_or(0, |i| i.saturating_sub(page));
						self.select_and_reveal(next, true);
						ctx.request_redraw();
						EventResponse::Handled
					}
					"Enter" | "Space" | " " => {
						if let Some(idx) = self.selected
							&& let Some(cb) = &mut self.on_activate
						{
							cb.call1(idx);
							return EventResponse::Handled;
						}
						EventResponse::Ignored
					}
					_ => EventResponse::Ignored,
				}
			}
			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"row_height" => self.row_height = value.expect_f32()?.max(16.0),
			"spacing" => self.spacing = value.expect_f32()?.max(0.0),
			"padding" | "paddings" => self.padding = value.expect_f32()?.max(0.0),
			"color" | "background" => self.background = Some(value.expect_dcolor()?),
			"items" => {
				let arr = value.as_array().ok_or(PropertyError::InvalidValue { expected: "array" })?;
				let mut parsed = Vec::with_capacity(arr.len());
				for entry in arr {
					if let Some(s) = entry.as_str() {
						parsed.push(ListItem::new(s));
					} else if let Some(obj) = entry.as_object() {
						let title = obj.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
						let id = obj.get("id").and_then(|v| v.as_str()).unwrap_or(&title).to_string();
						let subtitle = obj.get("subtitle").and_then(|v| v.as_str()).map(String::from);
						let trailing = obj.get("trailing").and_then(|v| v.as_str()).map(String::from);
						let badge = obj.get("badge").and_then(|v| v.as_str()).map(String::from);
						parsed.push(ListItem {
							id,
							title,
							subtitle,
							trailing,
							badge,
						});
					}
				}
				self.items = parsed;
			}
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_select" | "on_activate")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_select" => {
				self.on_select = Some(callback);
				true
			}
			"on_activate" => {
				self.on_activate = Some(callback);
				true
			}
			_ => false,
		}
	}
}


#[derive(Default)]
pub struct ListViewBuilder {
	inner: ListView,
}

impl ListViewBuilder {
	pub fn new() -> Self {
		Self { inner: ListView::default() }
	}

	pub fn items(mut self, items: Vec<ListItem>) -> Self {
		self.inner.items = items;
		self
	}

	pub fn item_count(mut self, count: usize) -> Self {
		self.inner.item_count = Some(count);
		self
	}

	pub fn row_height(mut self, height: f32) -> Self {
		self.inner.row_height = height.max(16.0);
		self
	}

	pub fn spacing(mut self, spacing: f32) -> Self {
		self.inner.spacing = spacing.max(0.0);
		self
	}

	pub fn padding(mut self, padding: f32) -> Self {
		self.inner.padding = padding.max(0.0);
		self
	}

	pub fn background(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn scrollbar(mut self, shown: bool) -> Self {
		self.inner.scrollbar = shown;
		self
	}

	pub fn draw_item(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, ListItemCtx) + Send + 'static) -> Self {
		self.inner.draw_item = Some(Box::new(drawer));
		self
	}

	pub fn on_select<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_select = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_activate<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_activate = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> ListView {
		self.inner
	}
}

impl From<ListViewBuilder> for ListView {
	fn from(builder: ListViewBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};
	use nimbus_core::UiTree;

	#[test]
	fn virtualizes_large_list_visible_range() {
		let mut list = ListView::builder().item_count(10_000).row_height(50.0).spacing(10.0).padding(0.0).build();
		list.scroll.update(list.content_height(), 300.0);
		let r0 = list.visible_range(300.0);
		assert!(r0.len() <= 8, "unexpectedly large range: {r0:?}");
		assert_eq!(r0.start, 0);

		list.scroll.snap_to(6000.0);
		let r1 = list.visible_range(300.0);
		assert!(r1.start >= 98 && r1.end <= 108, "unexpected scrolled range: {r1:?}");
	}

	#[test]
	fn tap_selects_scrolled_item_and_keyboard_navigates() {
		let chosen = Arc::new(Mutex::new(Vec::<usize>::new()));
		let cb = chosen.clone();
		let mut tree = UiTree::new();
		let id = tree.insert_root(
			ListView::builder()
				.item_count(100)
				.row_height(50.0)
				.spacing(0.0)
				.padding(0.0)
				.on_select(move |idx: usize| {
					cb.lock().unwrap().push(idx);
				})
				.build(),
		);
		tree.layout_node(id, BoxConstraints::tight(Vec2::new(200.0, 200.0)));
		tree.get_widget_mut::<ListView>(id).unwrap().scroll.snap_to(500.0);

		// At scroll 500, y=75 hits row (500+75)/50 = 11.
		let pos = Vec2::new(50.0, 75.0);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, pos);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, pos);
		assert_eq!(*chosen.lock().unwrap(), vec![11]);

		tree.set_focus(Some(id));
		tree.dispatch_key(&InputEvent::Key {
			key_name: "ArrowDown".to_string(),
			text: None,
			pressed: true,
		});
		assert_eq!(*chosen.lock().unwrap(), vec![11, 12]);
	}

	#[test]
	fn a_list_without_scrollbar_takes_taps_where_the_thumb_would_be() {
		let selected_at_the_edge = |scrollbar: bool| {
			let mut tree = UiTree::new();
			let list = ListView::builder().item_count(100).row_height(50.0).spacing(0.0).padding(0.0).scrollbar(scrollbar).build();
			let id = tree.insert_root(list);
			tree.layout_node(id, BoxConstraints::tight(Vec2::new(200.0, 200.0)));
			let pos = Vec2::new(196.0, 10.0);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, pos);
			tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, pos);
			tree.get_widget::<ListView>(id).unwrap().selected
		};
		assert_eq!(selected_at_the_edge(true), None);
		assert_eq!(selected_at_the_edge(false), Some(0));
	}
}
