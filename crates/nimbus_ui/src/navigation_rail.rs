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

use crate::navigation_bar::NavItem;


/// Material 3 vertical navigation rail with spring-animated pill indicator,
/// compact (`80px`) and expanded (`220px`) modes, and optional footer items.
pub struct NavigationRail {
	pub items: Vec<NavItem>,
	pub footer_items: Vec<NavItem>,
	pub selected: usize,
	pub expanded: bool,
	pub compact_width: f32,
	pub expanded_width: f32,
	pub icon_size: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub show_end_divider: bool,
	pub background: Option<DColor>,
	pub indicator_color: Option<DColor>,
	pub active_icon_color: Option<DColor>,
	pub active_label_color: Option<DColor>,
	pub inactive_color: Option<DColor>,
	pub on_changed: Option<MethodCallback>,
	pub on_reselect: Option<MethodCallback>,
	pub on_footer_click: Option<MethodCallback>,

	indicator_y: RefCell<Animated<f32>>,
	hovered_item: Option<usize>,
	hovered_footer: Option<usize>,
	pressed_item: Option<usize>,
	pressed_footer: Option<usize>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for NavigationRail {
	fn default() -> Self {
		Self {
			items: Vec::new(),
			footer_items: Vec::new(),
			selected: 0,
			expanded: false,
			compact_width: 80.0,
			expanded_width: 220.0,
			icon_size: 22.0,
			font: None,
			font_size: 12.5,
			show_end_divider: true,
			background: None,
			indicator_color: None,
			active_icon_color: None,
			active_label_color: None,
			inactive_color: None,
			on_changed: None,
			on_reselect: None,
			on_footer_click: None,
			indicator_y: RefCell::new(Animated::new(0.0)),
			hovered_item: None,
			hovered_footer: None,
			pressed_item: None,
			pressed_footer: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl NavigationRail {
	const TOP_PAD: f32 = 16.0;
	const BOTTOM_PAD: f32 = 16.0;
	const ITEM_GAP: f32 = 6.0;

	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> NavigationRailBuilder {
		NavigationRailBuilder::new()
	}

	pub fn effective_width(&self) -> f32 {
		if self.expanded {
			self.expanded_width.max(120.0)
		} else {
			self.compact_width.max(56.0)
		}
	}

	fn item_height(&self) -> f32 {
		if self.expanded { 48.0 } else { 58.0 }
	}

	fn footer_height(&self) -> f32 {
		if self.expanded { 44.0 } else { 48.0 }
	}

	fn item_rect(&self, bounds: Rect<f32>, index: usize) -> Rect<f32> {
		let h = self.item_height();
		let y = bounds.y() + Self::TOP_PAD + index as f32 * (h + Self::ITEM_GAP);
		Rect::new(bounds.x() + 10.0, y, (bounds.width() - 20.0).max(0.0), h)
	}

	fn footer_rect(&self, bounds: Rect<f32>, index: usize) -> Rect<f32> {
		let h = self.footer_height();
		let n = self.footer_items.len();
		let total_h = n as f32 * h + n.saturating_sub(1) as f32 * 4.0;
		let start_y = bounds.max.y - Self::BOTTOM_PAD - total_h;
		let y = start_y + index as f32 * (h + 4.0);
		Rect::new(bounds.x() + 10.0, y, (bounds.width() - 20.0).max(0.0), h)
	}

	fn hit_test(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> (Option<usize>, Option<usize>) {
		for i in 0..self.items.len() {
			if self.item_rect(bounds, i).contains_point(pos) {
				return (Some(i), None);
			}
		}
		for i in 0..self.footer_items.len() {
			if self.footer_rect(bounds, i).contains_point(pos) {
				return (None, Some(i));
			}
		}
		(None, None)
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
		if bounds.height() > 0.0 {
			let target_y = self.item_rect(bounds, index).y() - bounds.y();
			let mut ind = self.indicator_y.borrow_mut();
			if !animate || (ind.value() == 0.0 && *ind.target() == 0.0) {
				ind.snap_to(target_y);
			} else {
				ind.set_target_spring(target_y, Spring::INTERACTIVE);
			}
		}
		if emit && let Some(cb) = &mut self.on_changed {
			cb.call1(index);
		}
	}

	fn draw_badge(&self, canvas: &mut Canvas2D, monet: &nimbus_theme::Monet, badge_text: &str, anchor: Vec2<f32>) {
		let badge_bg = monet[MonetRole::Error];
		if badge_text.is_empty() {
			let d = 7.0;
			canvas.draw(
				RectShape::new(Rect::new(anchor.x - d * 0.5, anchor.y - d * 0.5, d, d), badge_bg).radius(d * 0.5),
			);
		} else {
			let b_font = Font::of(self.font, 10.0);
			let (bw, bh) = b_font.measure_text(badge_text);
			let ph = (bh + 4.0).max(16.0);
			let pw = (bw + 8.0).max(ph);
			let brect = Rect::new(anchor.x - pw * 0.4, anchor.y - ph * 0.5, pw, ph);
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

impl Widget for NavigationRail {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Tabs, "").item(self.items.iter().map(|item| item.label.as_str()), Some(self.selected)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = self.effective_width();
		let h = if constraints.max_height.is_finite() {
			constraints.max_height
		} else {
			480.0
		};
		constraints.constrain(Vec2::new(w, h))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;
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

		canvas.draw(RectShape::new(bounds, bg));
		if self.show_end_divider {
			canvas.draw(RectShape::new(
				Rect::new(bounds.max.x - 1.0, bounds.y(), 1.0, bounds.height()),
				monet[MonetRole::SurfaceOutlineVariant],
			));
		}

		let font = Font::of(self.font, self.font_size);
		let is = self.icon_size;

		if !self.items.is_empty() {
			let selected = self.selected.min(self.items.len() - 1);
			let target_rect = self.item_rect(bounds, selected);
			let target_local_y = target_rect.y() - bounds.y();
			let cur_local_y = {
				let mut ind = self.indicator_y.borrow_mut();
				if (*ind.target() - target_local_y).abs() > 0.5 {
					ind.snap_to(target_local_y);
				}
				let v = ind.value();
				if ind.is_animating() {
					ctx.request_redraw();
				}
				v
			};

			// Active sliding pill indicator
			let pill = if self.expanded {
				Rect::new(bounds.x() + 10.0, bounds.y() + cur_local_y, (bounds.width() - 20.0).max(0.0), target_rect.height())
			} else {
				let pw = (bounds.width() - 24.0).clamp(48.0, 56.0);
				Rect::new(bounds.center().x - pw * 0.5, bounds.y() + cur_local_y + 2.0, pw, 32.0)
			};
			canvas.draw(RectShape::new(pill, ind_color).radius(pill.height() * 0.5));

			for (i, item) in self.items.iter().enumerate() {
				let r = self.item_rect(bounds, i);
				let is_sel = i == selected;

				if !is_sel && (self.pressed_item == Some(i) || self.hovered_item == Some(i)) {
					let base = monet[MonetRole::OnSurface];
					let a = if self.pressed_item == Some(i) { 0.14 } else { 0.08 };
					let hp = if self.expanded {
						r
					} else {
						let pw = (bounds.width() - 24.0).clamp(48.0, 56.0);
						Rect::new(bounds.center().x - pw * 0.5, r.y() + 2.0, pw, 32.0)
					};
					canvas.draw(RectShape::new(hp, Color::new(base.r, base.g, base.b, a)).radius(hp.height() * 0.5));
				}

				let ic_col = if is_sel { active_icon } else { inactive };
				let lb_col = if is_sel { active_label } else { inactive };

				if self.expanded {
					let mut x = r.x() + 14.0;
					let cy = r.center().y;
					if let Some(draw_icon) = &item.icon {
						let ir = Rect::new(x, cy - is * 0.5, is, is);
						draw_icon(ctx, canvas, ir, ic_col, is_sel);
						x += is + 12.0;
					}
					let max_w = (r.max.x - 14.0 - x - if item.badge.is_some() { 26.0 } else { 0.0 }).max(16.0);
					let fitted = font.fit(&item.label, max_w);
					let (_, lh) = font.measure_text(&fitted);
					canvas.draw(TextShape::new(&fitted, font, self.font_size, Vec2::new(x, cy - lh * 0.5), lb_col));
					if let Some(badge) = &item.badge {
						self.draw_badge(canvas, monet, badge, Vec2::new(r.max.x - 18.0, cy));
					}
				} else {
					let cx = r.center().x;
					let ir = Rect::new(cx - is * 0.5, r.y() + 2.0 + (32.0 - is) * 0.5, is, is);
					if let Some(draw_icon) = &item.icon {
						draw_icon(ctx, canvas, ir, ic_col, is_sel);
					}
					let fitted = font.fit(&item.label, (bounds.width() - 8.0).max(20.0));
					let (lw, _) = font.measure_text(&fitted);
					canvas.draw(TextShape::new(&fitted, font, self.font_size.min(11.5), Vec2::new(cx - lw * 0.5, r.y() + 38.0), lb_col));
					if let Some(badge) = &item.badge {
						self.draw_badge(canvas, monet, badge, Vec2::new(ir.max.x, ir.y() + 2.0));
					}
				}
			}
		}

		// Footer items (e.g. Stats, RSS, Settings)
		for (i, item) in self.footer_items.iter().enumerate() {
			let r = self.footer_rect(bounds, i);
			if self.pressed_footer == Some(i) || self.hovered_footer == Some(i) {
				let base = monet[MonetRole::OnSurface];
				let a = if self.pressed_footer == Some(i) { 0.14 } else { 0.08 };
				canvas.draw(RectShape::new(r, Color::new(base.r, base.g, base.b, a)).radius(r.height() * 0.5));
			}

			if self.expanded {
				let mut x = r.x() + 14.0;
				let cy = r.center().y;
				if let Some(draw_icon) = &item.icon {
					let ir = Rect::new(x, cy - is * 0.5, is, is);
					draw_icon(ctx, canvas, ir, inactive, false);
					x += is + 12.0;
				}
				let max_w = (r.max.x - 14.0 - x - if item.badge.is_some() { 26.0 } else { 0.0 }).max(16.0);
				let fitted = font.fit(&item.label, max_w);
				let (_, lh) = font.measure_text(&fitted);
				canvas.draw(TextShape::new(&fitted, font, self.font_size, Vec2::new(x, cy - lh * 0.5), inactive));
				if let Some(badge) = &item.badge {
					self.draw_badge(canvas, monet, badge, Vec2::new(r.max.x - 18.0, cy));
				}
			} else {
				let cx = r.center().x;
				let cy = r.center().y;
				let ir = Rect::new(cx - is * 0.5, cy - is * 0.5, is, is);
				if let Some(draw_icon) = &item.icon {
					draw_icon(ctx, canvas, ir, inactive, false);
				}
				if let Some(badge) = &item.badge {
					self.draw_badge(canvas, monet, badge, Vec2::new(ir.max.x, ir.y() + 2.0));
				}
			}
		}
	}

	fn cursor(&self) -> Cursor {
		if self.hovered_item.is_some() || self.hovered_footer.is_some() {
			Cursor::Pointer
		} else {
			Cursor::Default
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		!direction.is_horizontal()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let (hi, hf) = self.hit_test(bounds, *position);
				self.pressed_item = hi;
				self.pressed_footer = hf;
				if hi.is_some() || hf.is_some() {
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				let pi = self.pressed_item.take();
				let pf = self.pressed_footer.take();
				if pi.is_some() || pf.is_some() {
					let (hi, hf) = self.hit_test(bounds, *position);
					if let Some(idx) = pi
						&& hi == Some(idx)
					{
						self.set_selected(idx, true, true);
					} else if let Some(idx) = pf
						&& hf == Some(idx)
						&& let Some(cb) = &mut self.on_footer_click
					{
						cb.call1(idx);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::PointerMoved { position } => {
				let (hi, hf) = self.hit_test(bounds, *position);
				if hi != self.hovered_item || hf != self.hovered_footer {
					self.hovered_item = hi;
					self.hovered_footer = hf;
					ctx.request_redraw();
				}
			}
			InputEvent::PointerLeft => {
				if self.hovered_item.take().is_some() || self.hovered_footer.take().is_some() {
					ctx.request_redraw();
				}
			}
			InputEvent::PointerCancel => {
				if self.pressed_item.take().is_some() || self.pressed_footer.take().is_some() {
					ctx.request_redraw();
					return EventResponse::Handled;
				}
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} if matches!(key_name.as_str(), "ArrowUp" | "ArrowDown") && !ctx.modifiers().blocks_text() => {
				if !self.items.is_empty() {
					let next = if key_name == "ArrowDown" {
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
			"expanded" => self.expanded = value.expect_bool()?,
			"compact_width" => self.compact_width = value.expect_f32()?.max(56.0),
			"expanded_width" => self.expanded_width = value.expect_f32()?.max(120.0),
			"show_end_divider" => self.show_end_divider = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_reselect" | "on_footer_click")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => {
				self.on_changed = Some(callback);
				true
			}
			"on_reselect" => {
				self.on_reselect = Some(callback);
				true
			}
			"on_footer_click" => {
				self.on_footer_click = Some(callback);
				true
			}
			_ => false,
		}
	}
}


#[derive(Default)]
pub struct NavigationRailBuilder {
	inner: NavigationRail,
}

impl NavigationRailBuilder {
	pub fn new() -> Self {
		Self { inner: NavigationRail::default() }
	}

	pub fn item(mut self, item: NavItem) -> Self {
		self.inner.items.push(item);
		self
	}

	pub fn items(mut self, items: impl IntoIterator<Item = NavItem>) -> Self {
		self.inner.items.extend(items);
		self
	}

	pub fn footer_item(mut self, item: NavItem) -> Self {
		self.inner.footer_items.push(item);
		self
	}

	pub fn footer_items(mut self, items: impl IntoIterator<Item = NavItem>) -> Self {
		self.inner.footer_items.extend(items);
		self
	}

	pub fn selected(mut self, index: usize) -> Self {
		self.inner.selected = index;
		self
	}

	pub fn expanded(mut self, expanded: bool) -> Self {
		self.inner.expanded = expanded;
		self
	}

	pub fn compact_width(mut self, w: f32) -> Self {
		self.inner.compact_width = w.max(56.0);
		self
	}

	pub fn expanded_width(mut self, w: f32) -> Self {
		self.inner.expanded_width = w.max(120.0);
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.inner.font = Some(font);
		self
	}

	pub fn font_size(mut self, size: f32) -> Self {
		self.inner.font_size = size.max(8.0);
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size.max(12.0);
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

	pub fn on_footer_click<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_footer_click = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> NavigationRail {
		self.inner
	}
}

impl From<NavigationRailBuilder> for NavigationRail {
	fn from(builder: NavigationRailBuilder) -> Self {
		builder.build()
	}
}
