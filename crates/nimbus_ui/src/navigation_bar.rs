// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::{Cell, RefCell};

use nimbus_core::{Role, Semantics};
use nimbus_core::{
	Animated, BoxConstraints, ButtonState, Cursor, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback,
	MouseButton, PropertyCtx, PropertyError, PropertyValue, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};


pub type NavIconDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color, bool) + Send>;

pub struct NavItem {
	pub label: String,
	/// Optional badge text. Empty string draws a small dot; non-empty text draws a pill badge.
	pub badge: Option<String>,
	pub icon: Option<NavIconDrawer>,
}

impl NavItem {
	pub fn new(label: impl Into<String>) -> Self {
		Self {
			label: label.into(),
			badge: None,
			icon: None,
		}
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color, bool) + Send + 'static) -> Self {
		self.icon = Some(Box::new(drawer));
		self
	}

	pub fn badge(mut self, text: impl Into<String>) -> Self {
		self.badge = Some(text.into());
		self
	}
}


/// Material 3 bottom navigation bar with spring-animated active pill indicator.
pub struct NavigationBar {
	pub items: Vec<NavItem>,
	pub selected: usize,
	pub height: f32,
	pub icon_size: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	/// Corner radius of the bar container. Values `> 0.0` render a floating bar with a soft shadow.
	pub corner_radius: f32,
	pub background: Option<DColor>,
	pub indicator_color: Option<DColor>,
	pub active_icon_color: Option<DColor>,
	pub active_label_color: Option<DColor>,
	pub inactive_color: Option<DColor>,
	pub show_top_divider: bool,
	pub on_changed: Option<MethodCallback>,
	/// The selected item was tapped again, for instance to scroll its page back to the top.
	pub on_reselect: Option<MethodCallback>,

	indicator_x: RefCell<Animated<f32>>,
	hovered: Option<usize>,
	pressed: Option<usize>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for NavigationBar {
	fn default() -> Self {
		Self {
			items: Vec::new(),
			selected: 0,
			height: 68.0,
			icon_size: 22.0,
			font: None,
			font_size: 12.0,
			corner_radius: 0.0,
			background: None,
			indicator_color: None,
			active_icon_color: None,
			active_label_color: None,
			inactive_color: None,
			show_top_divider: true,
			on_changed: None,
			on_reselect: None,
			indicator_x: RefCell::new(Animated::new(0.0)),
			hovered: None,
			pressed: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl NavigationBar {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> NavigationBarBuilder {
		NavigationBarBuilder::new()
	}

	fn slot_width(&self, bounds_w: f32) -> f32 {
		if self.items.is_empty() {
			bounds_w
		} else {
			bounds_w / self.items.len() as f32
		}
	}

	pub fn local_slot_center_x(&self, bounds_w: f32, index: usize) -> Option<f32> {
		if index >= self.items.len() {
			return None;
		}
		let slot_w = self.slot_width(bounds_w);
		Some(slot_w * (index as f32 + 0.5))
	}

	pub fn item_at_x(&self, bounds: Rect<f32>, x: f32) -> Option<usize> {
		if self.items.is_empty() || x < bounds.x() || x > bounds.max.x || bounds.width() <= 0.0 {
			return None;
		}
		let rel = x - bounds.x();
		let idx = (rel / self.slot_width(bounds.width())).floor() as usize;
		Some(idx.min(self.items.len() - 1))
	}

	pub fn set_selected(&mut self, index: usize, emit: bool, animate: bool) {
		if index >= self.items.len() {
			return;
		}
		if self.selected == index {
			if emit && let Some(cb) = &mut self.on_reselect {
				cb.call1(index);
			}
			return;
		}
		self.selected = index;
		let bounds = self.last_bounds.get();
		if bounds.width() > 0.0
			&& let Some(cx) = self.local_slot_center_x(bounds.width(), index)
		{
			let mut ind = self.indicator_x.borrow_mut();
			if !animate || (ind.value() == 0.0 && *ind.target() == 0.0) {
				ind.snap_to(cx);
			} else {
				ind.set_target_spring(cx, Spring::INTERACTIVE);
			}
		}
		if emit && let Some(cb) = &mut self.on_changed {
			cb.call1(index);
		}
	}

	fn any_icon(&self) -> bool {
		self.items.iter().any(|item| item.icon.is_some())
	}
}

impl Widget for NavigationBar {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Tabs, "").item(self.items.iter().map(|item| item.label.as_str()), Some(self.selected)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			(self.items.len().max(1) as f32) * 88.0
		};
		constraints.constrain(Vec2::new(w, self.height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let theme = ctx.theme;
		let monet = &theme.monet;
		let bounds = ctx.bounds;

		let bg = self
			.background
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SurfaceContainer]);
		let ind_color = self
			.indicator_color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::SecondaryContainer]);
		let active_icon = self
			.active_icon_color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::OnSecondaryContainer]);
		let active_label = self
			.active_label_color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::OnSurface]);
		let inactive = self
			.inactive_color
			.map(|c| c.get(monet))
			.unwrap_or_else(|| monet[MonetRole::OnSurfaceVariant]);

		let mut bg_shape = RectShape::new(bounds, bg).radius(self.corner_radius);
		if self.corner_radius > 0.0 {
			bg_shape = bg_shape.shadow(Color::new(0.0, 0.0, 0.0, 0.25), Vec2::new(0.0, 4.0), 14.0);
		}
		canvas.draw(bg_shape);

		if self.corner_radius <= 0.0 && self.show_top_divider {
			canvas.draw(RectShape::new(
				Rect::new(bounds.x(), bounds.y(), bounds.width(), 1.0),
				monet[MonetRole::SurfaceOutlineVariant],
			));
		}

		if self.items.is_empty() {
			return;
		}

		let slot_w = self.slot_width(bounds.width());
		let has_icons = self.any_icon();
		let pill_w = (slot_w - 20.0).clamp(48.0, 64.0);
		let pill_h = 32.0;
		let pill_y = if has_icons {
			bounds.y() + 9.0
		} else {
			bounds.y() + (bounds.height() - pill_h) * 0.5
		};

		let selected = self.selected.min(self.items.len() - 1);
		let cur_cx = {
			let mut ind = self.indicator_x.borrow_mut();
			let target_cx = slot_w * (selected as f32 + 0.5);
			// On its first frame, and when the bar got another width, such as on a turned phone.
			if (*ind.target() - target_cx).abs() > 0.5 {
				ind.snap_to(target_cx);
			}
			let val = ind.value();
			if ind.is_animating() {
				ctx.request_redraw();
			}
			val
		};

		// Subtle hover/press highlight on inactive items
		for i in 0..self.items.len() {
			if i == selected {
				continue;
			}
			let alpha = if self.pressed == Some(i) {
				0.14
			} else if self.hovered == Some(i) {
				0.08
			} else {
				0.0
			};
			if alpha > 0.0 {
				let cx = bounds.x() + slot_w * (i as f32 + 0.5);
				let hover_pill = Rect::new(cx - pill_w * 0.5, pill_y, pill_w, pill_h);
				let base = monet[MonetRole::OnSurface];
				canvas.draw(
					RectShape::new(hover_pill, Color::new(base.r, base.g, base.b, alpha)).radius(pill_h * 0.5),
				);
			}
		}

		// Active sliding indicator pill
		let active_pill = Rect::new(bounds.x() + cur_cx - pill_w * 0.5, pill_y, pill_w, pill_h);
		canvas.draw(RectShape::new(active_pill, ind_color).radius(pill_h * 0.5));

		let font = Font::of(self.font, self.font_size);
		let icon_size = self.icon_size;

		for (i, item) in self.items.iter().enumerate() {
			let is_selected = i == selected;
			let slot_cx = bounds.x() + slot_w * (i as f32 + 0.5);
			let label_color = if is_selected { active_label } else { inactive };
			let icon_color = if is_selected { active_icon } else { inactive };

			let badge_anchor = if let Some(draw_icon) = &item.icon {
				let icon_rect = Rect::new(
					slot_cx - icon_size * 0.5,
					pill_y + (pill_h - icon_size) * 0.5,
					icon_size,
					icon_size,
				);
				draw_icon(ctx, canvas, icon_rect, icon_color, is_selected);

				let fitted = font.fit(&item.label, (slot_w - 6.0).max(20.0));
				let (lw, _lh) = font.measure_text(&fitted);
				let label_pos = Vec2::new(slot_cx - lw * 0.5, pill_y + pill_h + 4.0);
				canvas.draw(TextShape::new(&fitted, font, self.font_size, label_pos, label_color));

				Vec2::new(icon_rect.max.x - 1.0, icon_rect.y() + 2.0)
			} else {
				let fitted = font.fit(&item.label, (slot_w - 10.0).max(20.0));
				let (lw, lh) = font.measure_text(&fitted);
				let label_pos = Vec2::new(slot_cx - lw * 0.5, bounds.y() + (bounds.height() - lh) * 0.5);
				canvas.draw(TextShape::new(&fitted, font, self.font_size, label_pos, label_color));

				Vec2::new(slot_cx + pill_w * 0.5 - 6.0, pill_y + 4.0)
			};

			if let Some(badge_text) = &item.badge {
				let badge_bg = monet[MonetRole::Error];
				if badge_text.is_empty() {
					let d = 6.0;
					canvas.draw(
						RectShape::new(Rect::new(badge_anchor.x - d * 0.5, badge_anchor.y - d * 0.5, d, d), badge_bg)
							.radius(d * 0.5),
					);
				} else {
					let b_font = Font::of(self.font, 10.0);
					let (bw, bh) = b_font.measure_text(badge_text);
					let ph = (bh + 4.0).max(16.0);
					let pw = (bw + 8.0).max(ph);
					let brect = Rect::new(badge_anchor.x - pw * 0.35, badge_anchor.y - ph * 0.5, pw, ph);
					canvas.draw(RectShape::new(brect, badge_bg).radius(ph * 0.5));
					canvas.draw(TextShape::new(
						badge_text,
						b_font,
						10.0,
						Vec2::new(brect.x() + (pw - bw) * 0.5, brect.y() + (ph - bh) * 0.5),
						monet[MonetRole::OnError],
					));
				}
			}
		}
	}

	fn cursor(&self) -> Cursor {
		Cursor::Pointer
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		direction.is_horizontal()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		self.last_bounds.set(ctx.bounds());
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				self.pressed = self.item_at_x(self.last_bounds.get(), position.x);
				if self.pressed.is_some() {
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				if let Some(pressed) = self.pressed.take() {
					let bounds = self.last_bounds.get();
					if bounds.contains_point(*position) && self.item_at_x(bounds, position.x) == Some(pressed) {
						self.set_selected(pressed, true, true);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerMoved { position } => {
				let next = self.item_at_x(self.last_bounds.get(), position.x);
				if next != self.hovered {
					self.hovered = next;
					ctx.request_redraw();
				}
			}
			InputEvent::PointerLeft if self.hovered.is_some() => {
				self.hovered = None;
				ctx.request_redraw();
			}
			InputEvent::PointerCancel if self.pressed.take().is_some() => {
				ctx.request_redraw();
				return EventResponse::Handled;
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} if matches!(key_name.as_str(), "ArrowLeft" | "ArrowRight") && !ctx.modifiers().blocks_text() => {
				if !self.items.is_empty() {
					let next = if key_name == "ArrowRight" {
						(self.selected + 1).min(self.items.len() - 1)
					} else {
						self.selected.saturating_sub(1)
					};
					if next != self.selected {
						self.set_selected(next, true, true);
						ctx.request_redraw();
					}
				}
				return EventResponse::Handled;
			}
			_ => {}
		}
		EventResponse::Ignored
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"selected" => {
				let idx = value.expect_f32()?.max(0.0) as usize;
				self.set_selected(idx, false, false);
			}
			"labels" => {
				let arr = value.expect_array()?;
				let mut items = Vec::with_capacity(arr.len());
				for entry in arr {
					if let Some(s) = entry.as_str() {
						items.push(NavItem::new(s));
					}
				}
				self.items = items;
				if self.selected >= self.items.len() {
					self.selected = self.items.len().saturating_sub(1);
				}
				let bounds = self.last_bounds.get();
				if bounds.width() > 0.0
					&& let Some(cx) = self.local_slot_center_x(bounds.width(), self.selected)
				{
					self.indicator_x.borrow_mut().snap_to(cx);
				}
			}
			"height" => self.height = value.expect_f32()?.max(36.0),
			"icon_size" => self.icon_size = value.expect_f32()?.max(12.0),
			"font_size" => self.font_size = value.expect_f32()?.max(8.0),
			"corner_radius" => self.corner_radius = value.expect_f32()?.max(0.0),
			"show_top_divider" => self.show_top_divider = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_reselect")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => self.on_changed = Some(callback),
			"on_reselect" => self.on_reselect = Some(callback),
			_ => return false,
		}
		true
	}
}


#[derive(Default)]
pub struct NavigationBarBuilder {
	inner: NavigationBar,
}

impl NavigationBarBuilder {
	pub fn new() -> Self {
		Self {
			inner: NavigationBar::default(),
		}
	}

	pub fn item(mut self, item: NavItem) -> Self {
		self.inner.items.push(item);
		self
	}

	pub fn items<I>(mut self, items: I) -> Self
	where
		I: IntoIterator<Item = NavItem>,
	{
		self.inner.items.extend(items);
		self
	}

	pub fn labels<I, S>(mut self, labels: I) -> Self
	where
		I: IntoIterator<Item = S>,
		S: Into<String>,
	{
		self.inner.items.extend(labels.into_iter().map(NavItem::new));
		self
	}

	pub fn selected(mut self, index: usize) -> Self {
		self.inner.selected = index;
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height;
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size;
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size;
		self
	}

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.inner.corner_radius = radius;
		self
	}

	pub fn background(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn indicator_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.indicator_color = Some(color.into());
		self
	}

	pub fn active_icon_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.active_icon_color = Some(color.into());
		self
	}

	pub fn active_label_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.active_label_color = Some(color.into());
		self
	}

	pub fn inactive_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.inactive_color = Some(color.into());
		self
	}

	pub fn show_top_divider(mut self, show: bool) -> Self {
		self.inner.show_top_divider = show;
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_reselect<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_reselect = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> NavigationBar {
		self.inner
	}
}

impl From<NavigationBarBuilder> for NavigationBar {
	fn from(builder: NavigationBarBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use std::sync::{Arc, Mutex};

	#[test]
	fn a_tap_on_the_open_page_is_told_too() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let (changed, again) = (log.clone(), log.clone());
		let mut tree = UiTree::new();
		let id = tree.insert_root(
			NavigationBar::builder()
				.labels(["Alarm", "Clock"])
				.on_changed(move |index: usize| changed.lock().unwrap().push(("changed", index)))
				.on_reselect(move |index: usize| again.lock().unwrap().push(("again", index)))
				.build(),
		);
		tree.layout_all(Vec2::new(200.0, 68.0));
		for x in [50.0, 150.0, 150.0] {
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(x, 34.0));
			}
		}
		tree.get_widget_mut::<NavigationBar>(id).unwrap().set_selected(1, false, false);
		assert_eq!(*log.lock().unwrap(), [("again", 0), ("changed", 1), ("again", 1)]);
	}

	#[test]
	fn slot_hit_test_and_pointer_selection() {
		let selected = Arc::new(Mutex::new(Vec::<usize>::new()));
		let selected_cb = Arc::clone(&selected);

		let mut tree = UiTree::new();
		let id = tree.insert_root(
			NavigationBar::builder()
				.labels(["Ana Sayfa", "Ara", "Kütüphane"])
				.selected(0)
				.on_changed(move |idx: usize| selected_cb.lock().unwrap().push(idx))
				.build(),
		);
		tree.layout_all(Vec2::new(360.0, 68.0));

		{
			let nav = tree.get_widget::<NavigationBar>(id).unwrap();
			assert_eq!(nav.item_at_x(Rect::new(0.0, 0.0, 360.0, 68.0), 10.0), Some(0));
			assert_eq!(nav.item_at_x(Rect::new(0.0, 0.0, 360.0, 68.0), 180.0), Some(1));
			assert_eq!(nav.item_at_x(Rect::new(0.0, 0.0, 360.0, 68.0), 350.0), Some(2));
			assert_eq!(nav.item_at_x(Rect::new(0.0, 0.0, 360.0, 68.0), 400.0), None);
		}

		let click_pos = Vec2::new(300.0, 34.0);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, click_pos);
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Released, click_pos);

		assert_eq!(tree.get_widget::<NavigationBar>(id).unwrap().selected, 2);
		assert_eq!(*selected.lock().unwrap(), vec![2]);
	}

	#[test]
	fn keyboard_navigation_and_properties() {
		let mut tree = UiTree::new();
		let id = tree.insert_root(NavigationBar::builder().labels(["A", "B", "C"]).selected(0).build());
		tree.layout_all(Vec2::new(300.0, 68.0));
		tree.set_focus(Some(id));

		tree.dispatch_key(&InputEvent::Key {
			key_name: "ArrowRight".to_string(),
			text: None,
			pressed: true,
		});
		assert_eq!(tree.get_widget::<NavigationBar>(id).unwrap().selected, 1);

		tree.dispatch_key(&InputEvent::Key {
			key_name: "ArrowLeft".to_string(),
			text: None,
			pressed: true,
		});
		assert_eq!(tree.get_widget::<NavigationBar>(id).unwrap().selected, 0);

		let theme = nimbus_theme::Theme {
			elevation: nimbus_theme::ElevationTokens::default(),
			radius: nimbus_theme::RadiusTokens::default(),
			stroke: nimbus_theme::StrokeTokens::default(),
			monet: nimbus_theme::Monet::from_seed(Color::from_oklch(0.65, 0.14, 245.0), true),
		};
		let ctx = PropertyCtx { theme: &theme };
		let nav = tree.get_widget_mut::<NavigationBar>(id).unwrap();
		nav.set_property(
			"labels",
			&PropertyValue::Array(vec![
				PropertyValue::String("One".to_string()),
				PropertyValue::String("Two".to_string()),
			]),
			&ctx,
		)
		.unwrap();
		nav.set_property("selected", &PropertyValue::Number(1.0), &ctx).unwrap();
		assert_eq!(nav.items.len(), 2);
		assert_eq!(nav.selected, 1);
	}
}
