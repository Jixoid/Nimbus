// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::time::Duration;

use nimbus_core::{
	Animated, BackEvent, BoxConstraints, ButtonState, Cursor, DrawCtx, Easing, EventCtx, EventResponse, InputEvent, LayoutCtx, MouseButton,
	ObjectID, Shortcut, UiTree, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


const HANDLE_H: f32 = 24.0;
const HEADER_COVER_H: f32 = 72.0;
const ACTION_H: f32 = 52.0;
const TOP_GAP: f32 = 4.0;
const BOTTOM_PAD: f32 = 12.0;
const MAX_WIDTH: f32 = 480.0;
const SHEET_RADIUS: f32 = 24.0;
const GUTTER: f32 = 20.0;

pub type SheetLeadingDrawer = Box<dyn Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send>;

pub struct SheetHeader {
	pub leading: Option<SheetLeadingDrawer>,
	pub leading_size: f32,
	pub title: String,
	pub subtitle: String,
}

impl SheetHeader {
	pub fn new(title: impl Into<String>, subtitle: impl Into<String>) -> Self {
		Self {
			leading: None,
			leading_size: 48.0,
			title: title.into(),
			subtitle: subtitle.into(),
		}
	}

	pub fn leading(mut self, size: f32, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.leading_size = size;
		self.leading = Some(Box::new(drawer));
		self
	}
}

pub struct SheetAction {
	pub icon: Option<SheetLeadingDrawer>,
	pub label: String,
	pub destructive: bool,
	pub on_click: Box<dyn FnMut() + Send>,
}

impl SheetAction {
	pub fn new(label: impl Into<String>, on_click: impl FnMut() + Send + 'static) -> Self {
		Self {
			icon: None,
			label: label.into(),
			destructive: false,
			on_click: Box::new(on_click),
		}
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static) -> Self {
		self.icon = Some(Box::new(drawer));
		self
	}

	pub fn destructive(mut self) -> Self {
		self.destructive = true;
		self
	}
}

/// Modal bottom sheet overlay with optional header, icon action rows, internal scroll,
/// swipe-down dismissal, and animated predictive-back / Escape dismissal.
pub struct BottomSheet {
	pub title_font: Option<FontId>,
	pub body_font: Option<FontId>,
	header: Option<SheetHeader>,
	actions: Vec<SheetAction>,
	open: bool,
	progress: Animated<f32>,
	drag_px: f32,
	scroll_y: f32,
	dragging: bool,
	pressed_action: Option<usize>,
	hovered_action: Option<usize>,
	pressed_backdrop: bool,
	last_sheet_rect: Cell<Rect<f32>>,
	was_animating: Cell<bool>,
	safe_bottom: f32,
	safe_top: f32,
}

impl Default for BottomSheet {
	fn default() -> Self {
		Self {
			title_font: None,
			body_font: None,
			header: None,
			actions: Vec::new(),
			open: false,
			progress: Animated::new(0.0),
			drag_px: 0.0,
			scroll_y: 0.0,
			dragging: false,
			pressed_action: None,
			hovered_action: None,
			pressed_backdrop: false,
			last_sheet_rect: Cell::new(Rect::ZERO),
			was_animating: Cell::new(false),
			safe_bottom: 0.0,
			safe_top: 0.0,
		}
	}
}

impl BottomSheet {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn fonts(mut self, title_font: FontId, body_font: FontId) -> Self {
		self.title_font = Some(title_font);
		self.body_font = Some(body_font);
		self
	}

	pub fn present(tree: &mut UiTree, id: ObjectID, header: Option<SheetHeader>, actions: Vec<SheetAction>) {
		if let Some(sheet) = tree.get_widget_mut::<Self>(id) {
			sheet.header = header;
			sheet.actions = actions;
			sheet.drag_px = 0.0;
			sheet.scroll_y = 0.0;
			sheet.dragging = false;
			sheet.pressed_action = None;
			sheet.hovered_action = None;
			sheet.pressed_backdrop = false;
			sheet.open = true;
			if sheet.progress.value() <= 0.01 {
				sheet.progress.snap_to(0.0);
			}
			sheet
				.progress
				.set_target(1.0, Duration::from_millis(280), Easing::EmphasizedDecelerate);
			tree.set_focus(None);
			tree.set_visible(id, true);
			tree.needs_layout = true;
			tree.needs_redraw = true;
		}
	}

	pub fn dismiss(tree: &mut UiTree, id: ObjectID) {
		if let Some(sheet) = tree.get_widget_mut::<Self>(id) {
			sheet.start_close();
			tree.needs_layout = true;
			tree.needs_redraw = true;
		}
	}

	fn start_close(&mut self) {
		let sheet_h = self.last_sheet_rect.get().height().max(1.0);
		let eff = (self.progress.value() - self.drag_px / sheet_h).clamp(0.0, 1.0);
		self.progress.snap_to(eff);
		self.drag_px = 0.0;
		self.dragging = false;
		self.pressed_action = None;
		self.pressed_backdrop = false;
		self.open = false;
		self.progress.set_target(0.0, Duration::from_millis(220), Easing::Accelerate);
	}

	fn header_height(&self) -> f32 {
		match &self.header {
			Some(h) if h.leading.is_some() => HEADER_COVER_H.max(h.leading_size + 24.0),
			Some(h) if !h.subtitle.is_empty() => 62.0,
			Some(_) => 50.0,
			None => 0.0,
		}
	}

	fn natural_height(&self) -> f32 {
		HANDLE_H + self.header_height() + TOP_GAP + self.actions.len() as f32 * ACTION_H + self.safe_bottom + BOTTOM_PAD
	}

	fn sheet_rect_for(&self, bounds: Rect<f32>) -> Rect<f32> {
		let sheet_w = bounds.width().min(MAX_WIDTH);
		let sheet_x = bounds.x() + (bounds.width() - sheet_w) * 0.5;
		let max_h = (bounds.height() - self.safe_top - 32.0).max(160.0);
		let sheet_h = self.natural_height().min(max_h);
		let t = self.progress.value().clamp(0.0, 1.0);
		let slide_y = (1.0 - t) * sheet_h + self.drag_px;
		Rect::new(sheet_x, bounds.max.y - sheet_h + slide_y, sheet_w, sheet_h)
	}

	fn actions_top(&self, sheet_rect: Rect<f32>) -> f32 {
		sheet_rect.y() + HANDLE_H + self.header_height() + TOP_GAP
	}

	fn max_scroll(&self, sheet_h: f32) -> f32 {
		(self.natural_height() - sheet_h).max(0.0)
	}

	fn action_at(&self, sheet_rect: Rect<f32>, pos: Vec2<f32>) -> Option<usize> {
		if pos.x < sheet_rect.x() || pos.x > sheet_rect.max.x {
			return None;
		}
		let top = self.actions_top(sheet_rect);
		if pos.y < top || pos.y > sheet_rect.max.y {
			return None;
		}
		let idx = ((pos.y - top + self.scroll_y) / ACTION_H).floor() as usize;
		(idx < self.actions.len()).then_some(idx)
	}

	fn scrim_alpha(&self, sheet_h: f32) -> f32 {
		let t = self.progress.value().clamp(0.0, 1.0);
		let drag_frac = (self.drag_px / sheet_h.max(1.0)).clamp(0.0, 1.0);
		(t * (1.0 - drag_frac)).clamp(0.0, 1.0)
	}
}

impl Widget for BottomSheet {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let insets = ctx.tree.safe_insets();
		self.safe_top = insets.top;
		self.safe_bottom = insets.bottom;

		if !self.open && !self.progress.is_animating() && self.progress.value() <= 0.001 {
			ctx.tree.set_visible(ctx.node_id, false);
			self.actions.clear();
			self.header = None;
			self.last_sheet_rect.set(Rect::ZERO);
			return Vec2::ZERO;
		}

		constraints.constrain(Vec2::new(
			constraints.max_width.min(4096.0),
			constraints.max_height.min(4096.0),
		))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let animating = self.progress.is_animating();
		if animating || self.was_animating.get() {
			ctx.request_layout();
			ctx.request_redraw();
		}
		self.was_animating.set(animating);

		let bounds = ctx.bounds;
		let sheet_rect = self.sheet_rect_for(bounds);
		self.last_sheet_rect.set(sheet_rect);

		let scrim_t = self.scrim_alpha(sheet_rect.height());
		if scrim_t <= 0.001 && !self.open && !animating {
			return;
		}

		let monet = &ctx.theme.monet;

		if scrim_t > 0.001 {
			canvas.draw(RectShape::new(bounds, Color::new(0.0, 0.0, 0.0, 0.52 * scrim_t)));
		}

		canvas.push_clip(bounds);

		let bg = monet[MonetRole::SurfaceContainerHigh];
		let shadow = Color::new(0.0, 0.0, 0.0, 0.36 * scrim_t);
		canvas.draw(
			RectShape::new(sheet_rect, bg)
				.radius4([SHEET_RADIUS, SHEET_RADIUS, 0.0, 0.0])
				.shadow(shadow, Vec2::new(0.0, -4.0), 18.0),
		);

		let handle_w = 36.0;
		let handle_h = 4.0;
		let handle_rect = Rect::new(
			sheet_rect.center().x - handle_w * 0.5,
			sheet_rect.y() + 10.0,
			handle_w,
			handle_h,
		);
		let handle_base = monet[MonetRole::OnSurfaceVariant];
		canvas.draw(RectShape::new(handle_rect, Color::new(handle_base.r, handle_base.g, handle_base.b, 0.42)).radius(2.0));

		let title_font = Font::of(self.title_font, 17.5);
		let sub_font = Font::of(self.body_font, 13.5);
		let item_font = Font::of(self.title_font, 15.5);

		if let Some(header) = &self.header {
			let hy = sheet_rect.y() + HANDLE_H;
			let hh = self.header_height();
			if let Some(draw_leading) = &header.leading {
				let ls = header.leading_size;
				let lrect = Rect::new(sheet_rect.x() + GUTTER, hy + (hh - ls) * 0.5, ls, ls);
				draw_leading(ctx, canvas, lrect, monet[MonetRole::OnSurface]);

				let tx = lrect.max.x + 14.0;
				let max_w = (sheet_rect.max.x - GUTTER - tx).max(0.0);
				let mid = hy + hh * 0.5;
				let f_t = Font::of(self.title_font, 15.5);
				let t_str = f_t.fit(&header.title, max_w);
				let (_, th) = f_t.measure_text(&t_str);
				canvas.draw(TextShape::new(&t_str, f_t, 15.5, Vec2::new(tx, mid - 9.5 - th * 0.5), monet[MonetRole::OnSurface]));

				let s_str = sub_font.fit(&header.subtitle, max_w);
				let (_, sh) = sub_font.measure_text(&s_str);
				canvas.draw(TextShape::new(
					&s_str,
					sub_font,
					13.5,
					Vec2::new(tx, mid + 10.5 - sh * 0.5),
					monet[MonetRole::OnSurfaceVariant],
				));
			} else {
				let tx = sheet_rect.x() + GUTTER;
				let max_w = (sheet_rect.width() - GUTTER * 2.0).max(0.0);
				let mid = hy + hh * 0.5;
				let t_str = title_font.fit(&header.title, max_w);
				let (_, th) = title_font.measure_text(&t_str);
				if header.subtitle.is_empty() {
					canvas.draw(TextShape::new(&t_str, title_font, 17.5, Vec2::new(tx, mid - th * 0.5), monet[MonetRole::OnSurface]));
				} else {
					canvas.draw(TextShape::new(
						&t_str,
						title_font,
						17.5,
						Vec2::new(tx, mid - 10.0 - th * 0.5),
						monet[MonetRole::OnSurface],
					));
					let s_str = sub_font.fit(&header.subtitle, max_w);
					let (_, sh) = sub_font.measure_text(&s_str);
					canvas.draw(TextShape::new(
						&s_str,
						sub_font,
						13.5,
						Vec2::new(tx, mid + 11.0 - sh * 0.5),
						monet[MonetRole::OnSurfaceVariant],
					));
				}
			}

			let div = Rect::new(sheet_rect.x(), hy + hh - 1.0, sheet_rect.width(), 1.0);
			let db = monet[MonetRole::OnSurface];
			canvas.draw(RectShape::new(div, Color::new(db.r, db.g, db.b, 0.10)));
		}

		let actions_top = self.actions_top(sheet_rect);
		let actions_clip = Rect::new(
			sheet_rect.x(),
			actions_top,
			sheet_rect.width(),
			(sheet_rect.max.y - actions_top).max(0.0),
		);
		canvas.push_clip(actions_clip);
		let mut y = actions_top - self.scroll_y;
		for (i, action) in self.actions.iter().enumerate() {
			let row_rect = Rect::new(sheet_rect.x(), y, sheet_rect.width(), ACTION_H);
			if row_rect.max.y < actions_top || row_rect.y() > sheet_rect.max.y {
				y += ACTION_H;
				continue;
			}
			let pressed = self.pressed_action == Some(i);
			let hovered = self.hovered_action == Some(i);
			if pressed || hovered {
				let alpha = if pressed { 0.12 } else { 0.06 };
				let ov = monet[MonetRole::OnSurface];
				canvas.draw(RectShape::new(row_rect, Color::new(ov.r, ov.g, ov.b, alpha)));
			}

			let fg = if action.destructive {
				monet[MonetRole::Error]
			} else {
				monet[MonetRole::OnSurface]
			};
			let icon_fg = if action.destructive {
				monet[MonetRole::Error]
			} else {
				monet[MonetRole::OnSurfaceVariant]
			};
			let cy = row_rect.center().y;
			let text_x = if let Some(draw_icon) = &action.icon {
				let ir = Rect::new(sheet_rect.x() + 20.0, cy - 12.0, 24.0, 24.0);
				draw_icon(ctx, canvas, ir, icon_fg);
				sheet_rect.x() + 62.0
			} else {
				sheet_rect.x() + GUTTER
			};
			let max_w = (sheet_rect.max.x - GUTTER - text_x).max(0.0);
			let l_str = item_font.fit(&action.label, max_w);
			let (_, lh) = item_font.measure_text(&l_str);
			canvas.draw(TextShape::new(&l_str, item_font, 15.5, Vec2::new(text_x, cy - lh * 0.5), fg));
			y += ACTION_H;
		}
		canvas.pop_clip();

		canvas.pop_clip();
	}

	fn cursor(&self) -> Cursor {
		if self.hovered_action.is_some() {
			Cursor::Pointer
		} else {
			Cursor::Default
		}
	}

	fn wants_back(&self) -> bool {
		self.open
	}

	fn handle_shortcut(&mut self, ctx: &mut EventCtx, pressed: &Shortcut) -> EventResponse {
		if self.open && pressed.key == "Escape" {
			self.start_close();
			ctx.request_layout();
			ctx.request_redraw();
			EventResponse::Handled
		} else {
			EventResponse::Ignored
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if !self.open && self.progress.value() <= 0.001 {
			return EventResponse::Ignored;
		}

		let bounds = ctx.bounds();
		let sheet_rect = self.sheet_rect_for(bounds);
		self.last_sheet_rect.set(sheet_rect);

		match event {
			InputEvent::Back(ev) => {
				match ev {
					BackEvent::Started { progress, .. } | BackEvent::Progressed { progress, .. } => {
						let target = (1.0 - progress.clamp(0.0, 1.0) * 0.55).clamp(0.35, 1.0);
						self.progress.snap_to(target);
					}
					BackEvent::Cancelled => {
						self.progress
							.set_target(1.0, Duration::from_millis(200), Easing::EmphasizedDecelerate);
					}
					BackEvent::Committed => {
						self.start_close();
					}
				}
				ctx.request_layout();
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::TouchScroll { delta } => {
				if self.open {
					let max_scroll = self.max_scroll(sheet_rect.height());
					if !self.dragging && max_scroll > 0.5 && (delta.y < 0.0 || self.scroll_y > 0.5) {
						self.pressed_action = None;
						self.pressed_backdrop = false;
						self.scroll_y = (self.scroll_y - delta.y).clamp(0.0, max_scroll);
						ctx.request_redraw();
					} else if self.dragging || delta.y > 0.0 {
						self.dragging = true;
						self.pressed_action = None;
						self.pressed_backdrop = false;
						self.drag_px = (self.drag_px + delta.y).max(0.0);
						ctx.request_layout();
						ctx.request_redraw();
					}
				}
				EventResponse::Handled
			}

			InputEvent::TouchScrollEnd => {
				if self.dragging {
					self.dragging = false;
					let sheet_h = sheet_rect.height().max(1.0);
					if self.drag_px > (sheet_h * 0.25).min(88.0) {
						self.start_close();
					} else {
						let eff = (1.0 - self.drag_px / sheet_h).clamp(0.0, 1.0);
						self.progress.snap_to(eff);
						self.drag_px = 0.0;
						self.progress
							.set_target(1.0, Duration::from_millis(200), Easing::EmphasizedDecelerate);
					}
					ctx.request_layout();
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::PointerMoved { position } => {
				let next = if self.open { self.action_at(sheet_rect, *position) } else { None };
				if next != self.hovered_action {
					self.hovered_action = next;
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::PointerLeft => {
				if self.hovered_action.take().is_some() {
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if !self.open {
					return EventResponse::Handled;
				}
				if let Some(idx) = self.action_at(sheet_rect, *position) {
					self.pressed_action = Some(idx);
				} else if !sheet_rect.contains_point(*position) {
					self.pressed_backdrop = true;
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				let pressed_action = self.pressed_action.take();
				let pressed_backdrop = std::mem::take(&mut self.pressed_backdrop);
				if self.open {
					if let Some(idx) = pressed_action
						&& self.action_at(sheet_rect, *position) == Some(idx)
					{
						let mut cb: Option<Box<dyn FnMut() + Send>> = None;
						if let Some(action) = self.actions.get_mut(idx) {
							cb = Some(std::mem::replace(&mut action.on_click, Box::new(|| {})));
						}
						self.start_close();
						if let Some(mut cb) = cb {
							cb();
						}
						ctx.request_layout();
					} else if pressed_backdrop && !sheet_rect.contains_point(*position) {
						self.start_close();
						ctx.request_layout();
					}
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerCancel => {
				self.pressed_action = None;
				self.pressed_backdrop = false;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerScroll { delta } => {
				if self.open {
					let max_scroll = self.max_scroll(sheet_rect.height());
					if max_scroll > 0.5 {
						self.scroll_y = (self.scroll_y - delta.y).clamp(0.0, max_scroll);
						ctx.request_redraw();
					}
				}
				EventResponse::Handled
			}

			_ => EventResponse::Ignored,
		}
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::BackEdge;

	#[test]
	fn predictive_back_animates_and_closes_sheet() {
		let mut tree = UiTree::new();
		let id = tree.insert_root(BottomSheet::default());
		let actions = vec![SheetAction::new("Play", || {})];
		BottomSheet::present(&mut tree, id, None, actions);

		assert!(tree.get_widget::<BottomSheet>(id).unwrap().wants_back());

		assert!(tree.dispatch_back(BackEvent::Started {
			progress: 0.0,
			y: 400.0,
			edge: BackEdge::Left,
		}));
		assert!(tree.dispatch_back(BackEvent::Progressed {
			progress: 0.5,
			y: 400.0,
			edge: BackEdge::Left,
		}));
		let mid = tree.get_widget::<BottomSheet>(id).unwrap().progress.value();
		assert!((0.35..1.0).contains(&mid), "expected partial slide, got {mid}");

		assert!(tree.dispatch_back(BackEvent::Cancelled));
		{
			let s = tree.get_widget::<BottomSheet>(id).unwrap();
			assert!(s.wants_back());
			assert!((*s.progress.target() - 1.0).abs() < 0.001);
		}

		assert!(tree.dispatch_back(BackEvent::Committed));
		{
			let s = tree.get_widget::<BottomSheet>(id).unwrap();
			assert!(!s.wants_back());
			assert!((*s.progress.target() - 0.0).abs() < 0.001);
			assert!(s.progress.value() > 0.0);
		}
	}
}
