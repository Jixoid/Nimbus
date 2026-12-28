// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::time::Duration;
use nimbus_except::Instant;

use nimbus_core::{
	Animated, BoxConstraints, ButtonState, Cursor, DrawCtx, Easing, EventCtx, EventResponse, InputEvent, Interpolate, LayoutCtx, MouseButton,
	PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};


const DEFAULT_HEIGHT: f32 = 38.0;
const DEFAULT_FONT_SIZE: f32 = 13.5;
const BTN_WIDTH: f32 = 34.0;
const BTN_HEIGHT: f32 = 26.0;
const BTN_GAP: f32 = 4.0;
const BTN_RADIUS: f32 = 6.0;
const BTN_RIGHT_PAD: f32 = 6.0;
const DRAG_THRESHOLD_PX: f32 = 3.0;
const DOUBLE_CLICK_MS: u64 = 350;
const DOUBLE_CLICK_DIST_PX: f32 = 6.0;
const HOVER_ANIM_MS: u64 = 120;


#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleAlign {
	#[default]
	Left,
	Center,
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowButton {
	Minimize,
	Maximize,
	Close,
}

impl WindowButton {
	fn index(self) -> usize {
		match self {
			WindowButton::Minimize => 0,
			WindowButton::Maximize => 1,
			WindowButton::Close => 2,
		}
	}
}


pub struct TitleBar {
	pub title: String,
	pub title_align: TitleAlign,
	pub height: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub background: Option<DColor>,
	pub text_color: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub padding_x: f32,
	pub spacing: f32,
	pub show_divider: bool,
	pub show_minimize: bool,
	pub show_maximize: bool,
	pub show_close: bool,

	hovered_button: Option<WindowButton>,
	pressed_button: Option<WindowButton>,
	hover_anim: [Animated<f32>; 3],
	pressed_pos: Option<Vec2<f32>>,
	dragging: bool,
	last_click_time: Option<Instant>,
	last_click_pos: Vec2<f32>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for TitleBar {
	fn default() -> Self {
		Self {
			title: String::new(),
			title_align: TitleAlign::Left,
			height: DEFAULT_HEIGHT,
			font: None,
			font_size: DEFAULT_FONT_SIZE,
			background: None,
			text_color: None,
			corner_radius: None,
			padding_x: 12.0,
			spacing: 8.0,
			show_divider: true,
			// A window fills the screen of a phone.
			show_minimize: !cfg!(target_os = "android"),
			show_maximize: !cfg!(target_os = "android"),
			show_close: true,

			hovered_button: None,
			pressed_button: None,
			hover_anim: [Animated::new(0.0), Animated::new(0.0), Animated::new(0.0)],
			pressed_pos: None,
			dragging: false,
			last_click_time: None,
			last_click_pos: Vec2::ZERO,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl TitleBar {
	pub fn new(title: impl Into<String>) -> Self {
		Self {
			title: title.into(),
			..Default::default()
		}
	}

	pub fn builder() -> TitleBarBuilder {
		TitleBarBuilder::new()
	}

	fn enabled_buttons(&self) -> Vec<WindowButton> {
		let mut out = Vec::with_capacity(3);
		if self.show_minimize {
			out.push(WindowButton::Minimize);
		}
		if self.show_maximize {
			out.push(WindowButton::Maximize);
		}
		if self.show_close {
			out.push(WindowButton::Close);
		}
		out
	}

	fn buttons_total_width(&self) -> f32 {
		let count = (self.show_minimize as usize) + (self.show_maximize as usize) + (self.show_close as usize);
		if count == 0 {
			0.0
		} else {
			count as f32 * BTN_WIDTH + (count.saturating_sub(1)) as f32 * BTN_GAP + BTN_RIGHT_PAD
		}
	}

	fn button_rects(&self, bounds: Rect<f32>) -> Vec<(WindowButton, Rect<f32>)> {
		let buttons = self.enabled_buttons();
		if buttons.is_empty() {
			return Vec::new();
		}

		let btn_h = BTN_HEIGHT.min((bounds.height() - 4.0).max(16.0));
		let btn_y = bounds.y() + (bounds.height() - btn_h) * 0.5;
		let total_w = buttons.len() as f32 * BTN_WIDTH + (buttons.len() - 1) as f32 * BTN_GAP;
		let mut x = bounds.x() + bounds.width() - BTN_RIGHT_PAD - total_w;

		let mut out = Vec::with_capacity(buttons.len());
		for btn in buttons {
			out.push((btn, Rect::new(x, btn_y, BTN_WIDTH, btn_h)));
			x += BTN_WIDTH + BTN_GAP;
		}
		out
	}

	fn button_at(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> Option<WindowButton> {
		self.button_rects(bounds)
			.into_iter()
			.find(|(_, r)| r.contains_point(pos))
			.map(|(b, _)| b)
	}

	fn set_hovered_button(&mut self, next: Option<WindowButton>, ctx: &mut EventCtx) {
		if self.hovered_button == next {
			return;
		}
		let dur = Duration::from_millis(HOVER_ANIM_MS);
		if let Some(prev) = self.hovered_button {
			self.hover_anim[prev.index()].set_target(0.0, dur, Easing::EaseOut);
		}
		if let Some(curr) = next {
			self.hover_anim[curr.index()].set_target(1.0, dur, Easing::EaseOut);
		}
		self.hovered_button = next;
		ctx.request_redraw();
	}

	fn trigger_button(&self, btn: WindowButton, ctx: &mut EventCtx) {
		match btn {
			WindowButton::Minimize => {
				ctx.task_queue().push_window(|win| win.minimize());
			}
			WindowButton::Maximize => {
				ctx.task_queue().push_window(|win| win.toggle_maximize());
			}
			WindowButton::Close => {
				ctx.task_queue().push_window(|win| win.request_close());
			}
		}
	}
}


impl Widget for TitleBar {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let bar_h = self.height.max(28.0);
		let children = ctx.children();

		let title_w = if !self.title.is_empty() && self.title_align == TitleAlign::Left {
			let (w, _) = ctx.measure_text_with_font(&self.title, self.font, self.font_size);
			w.ceil() + self.spacing
		} else {
			0.0
		};

		let right_reserved = if self.buttons_total_width() > 0.0 {
			self.buttons_total_width() + self.spacing
		} else {
			self.padding_x
		};

		let max_w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			f32::INFINITY
		};

		let mut cursor_x = self.padding_x + title_w;
		let mut content_h = bar_h;

		for child in children {
			let avail_w = if max_w.is_finite() {
				(max_w - cursor_x - right_reserved).max(0.0)
			} else {
				f32::INFINITY
			};
			let child_constraints = BoxConstraints::new(0.0, avail_w, 0.0, (bar_h - 4.0).max(0.0));
			let size = ctx.layout_child(child, child_constraints);
			let child_y = ((bar_h - size.y) * 0.5).max(0.0);
			ctx.set_child_position(child, Vec2::new(cursor_x, child_y));
			cursor_x += size.x + self.spacing;
			content_h = content_h.max(size.y);
		}

		let natural_w = (cursor_x + right_reserved).ceil();
		let final_w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			natural_w
		};

		constraints.constrain(Vec2::new(final_w, content_h))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;

		// Background
		let bg = self
			.background
			.map(|c| c.get(monet))
			.unwrap_or(monet[MonetRole::SurfaceContainerLow]);
		let radius = self.corner_radius.unwrap_or(0.0);
		if bg.a > 0.001 {
			canvas.draw(RectShape::new(ctx.bounds, bg).radius(radius));
		}

		// Bottom divider
		if self.show_divider {
			let div_color = monet[MonetRole::SurfaceOutlineVariant];
			let div_rect = Rect::new(
				ctx.bounds.x(),
				ctx.bounds.y() + ctx.bounds.height() - 1.0,
				ctx.bounds.width(),
				1.0,
			);
			canvas.draw(RectShape::new(div_rect, div_color));
		}

		let fg = self
			.text_color
			.map(|c| c.get(monet))
			.unwrap_or(monet[MonetRole::OnSurface]);

		// Title text
		if !self.title.is_empty() {
			let font = Font::of(self.font, self.font_size);
			let buttons = self.button_rects(ctx.bounds);
			let right = buttons.iter().map(|(_, rect)| rect.x()).fold(ctx.bounds.max.x, f32::min);
			let title = font.fit(&self.title, right - ctx.bounds.x() - self.padding_x * 2.0);
			let (tw, th) = font.measure_text(&title);

			let text_x = match self.title_align {
				TitleAlign::Left => ctx.bounds.x() + self.padding_x,
				TitleAlign::Center => {
					let centered = ctx.bounds.x() + (ctx.bounds.width() - tw) * 0.5;
					centered.min(right - self.padding_x - tw).max(ctx.bounds.x() + self.padding_x)
				}
			};
			let text_y = ctx.bounds.y() + (ctx.bounds.height() - th) * 0.5;

			canvas.draw(TextShape::new(
				&title,
				font,
				self.font_size,
				Vec2::new(text_x, text_y),
				fg,
			));
		}

		// Window control buttons
		let any_animating = self.hover_anim.iter().any(|a| a.is_animating());
		if any_animating {
			ctx.request_redraw();
		}

		let on_surface = monet[MonetRole::OnSurface];
		let error_bg = monet[MonetRole::Error];
		let on_error = monet[MonetRole::OnError];

		for (btn, rect) in self.button_rects(ctx.bounds) {
			let t = self.hover_anim[btn.index()].value().clamp(0.0, 1.0);
			let is_pressed = self.pressed_button == Some(btn);

			let (btn_bg, icon_color) = match btn {
				WindowButton::Close => {
					let bg_target = if is_pressed {
						Color::new(error_bg.r * 0.85, error_bg.g * 0.85, error_bg.b * 0.85, error_bg.a)
					} else {
						error_bg
					};
					let bg_col = Color::TRANSPARENT.interpolate(&bg_target, if is_pressed { 1.0 } else { t });
					let idle_icon = Color::new(fg.r, fg.g, fg.b, fg.a * 0.85);
					let ic = idle_icon.interpolate(&on_error, if is_pressed { 1.0 } else { t });
					(bg_col, ic)
				}
				WindowButton::Minimize | WindowButton::Maximize => {
					let alpha = if is_pressed { 0.18 } else { 0.10 * t };
					let bg_col = Color::new(on_surface.r, on_surface.g, on_surface.b, alpha);
					let icon_alpha = 0.82 + 0.18 * t;
					let ic = Color::new(fg.r, fg.g, fg.b, fg.a * icon_alpha);
					(bg_col, ic)
				}
			};

			if btn_bg.a > 0.002 {
				canvas.draw(RectShape::new(rect, btn_bg).radius(BTN_RADIUS));
			}

			let cx = rect.x() + rect.width() * 0.5;
			let cy = rect.y() + rect.height() * 0.5;

			match btn {
				WindowButton::Minimize => {
					let half = 5.0;
					canvas.draw(CurveShape::line(
						Vec2::new(cx - half, cy + 0.5),
						Vec2::new(cx + half, cy + 0.5),
						1.4,
						icon_color,
					));
				}
				WindowButton::Maximize => {
					let s = 9.5;
					let box_rect = Rect::new(cx - s * 0.5, cy - s * 0.5, s, s);
					canvas.draw(RectShape::new(box_rect, Color::TRANSPARENT).border(icon_color, 1.35).radius(1.6));
				}
				WindowButton::Close => {
					let half = 4.5;
					canvas.draw(CurveShape::line(
						Vec2::new(cx - half, cy - half),
						Vec2::new(cx + half, cy + half),
						1.4,
						icon_color,
					));
					canvas.draw(CurveShape::line(
						Vec2::new(cx + half, cy - half),
						Vec2::new(cx - half, cy + half),
						1.4,
						icon_color,
					));
				}
			}
		}
	}

	fn cursor(&self) -> Cursor {
		if self.hovered_button.is_some() {
			Cursor::Pointer
		} else {
			Cursor::Default
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();

		match event {
			InputEvent::PointerMoved { position } => {
				let hovered = self.button_at(bounds, *position);
				self.set_hovered_button(hovered, ctx);

				if let Some(start) = self.pressed_pos
					&& !self.dragging
					&& self.pressed_button.is_none()
				{
					let dist = (*position - start).length();
					if dist > DRAG_THRESHOLD_PX {
						self.dragging = true;
						self.pressed_pos = None;
						ctx.task_queue().push_window(|win| win.start_drag());
						return EventResponse::Handled;
					}
				}
				EventResponse::Ignored
			}

			InputEvent::PointerLeft | InputEvent::PointerCancel => {
				self.set_hovered_button(None, ctx);
				if self.pressed_button.is_some() {
					self.pressed_button = None;
					ctx.request_redraw();
				}
				self.pressed_pos = None;
				self.dragging = false;
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if let Some(btn) = self.button_at(bounds, *position) {
					self.pressed_button = Some(btn);
					self.pressed_pos = None;
					self.dragging = false;
					ctx.request_redraw();
					return EventResponse::Handled;
				}

				let now = Instant::now();
				let is_double_click = self
					.last_click_time
					.map(|t| {
						now.duration_since(t) <= Duration::from_millis(DOUBLE_CLICK_MS)
							&& (*position - self.last_click_pos).length() <= DOUBLE_CLICK_DIST_PX
					})
					.unwrap_or(false);

				if is_double_click {
					self.last_click_time = None;
					self.pressed_pos = None;
					self.dragging = false;
					ctx.task_queue().push_window(|win| win.toggle_maximize());
				} else {
					self.last_click_time = Some(now);
					self.last_click_pos = *position;
					self.pressed_pos = Some(*position);
					self.dragging = false;
				}
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				if let Some(btn) = self.pressed_button.take() {
					ctx.request_redraw();
					if self.button_at(bounds, *position) == Some(btn) {
						self.trigger_button(btn, ctx);
					}
					return EventResponse::Handled;
				}

				let was_active = self.pressed_pos.is_some() || self.dragging;
				self.pressed_pos = None;
				self.dragging = false;
				if was_active {
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}

			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"title" => self.title = value.expect_str()?.to_string(),
			"title_align" => {
				self.title_align = match value.expect_str()? {
					"left" => TitleAlign::Left,
					"center" => TitleAlign::Center,
					_ => {
						return Err(PropertyError::InvalidValue {
							expected: "left | center",
						});
					}
				};
			}
			"height" => self.height = value.expect_f32()?,
			"font_size" => self.font_size = value.expect_f32()?,
			"color" | "background" => self.background = Some(value.expect_dcolor()?),
			"text_color" => self.text_color = Some(value.expect_dcolor()?),
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			"paddings" | "padding_x" => self.padding_x = value.expect_f32()?,
			"spacing" => self.spacing = value.expect_f32()?,
			"show_divider" => self.show_divider = value.expect_bool()?,
			"show_minimize" => self.show_minimize = value.expect_bool()?,
			"show_maximize" => self.show_maximize = value.expect_bool()?,
			"show_close" => self.show_close = value.expect_bool()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}
}


#[derive(Default)]
pub struct TitleBarBuilder {
	inner: TitleBar,
}

impl TitleBarBuilder {
	pub fn new() -> Self {
		Self {
			inner: TitleBar::default(),
		}
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn title_align(mut self, align: TitleAlign) -> Self {
		self.inner.title_align = align;
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height;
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

	pub fn background(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn text_color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.text_color = Some(color.into());
		self
	}

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.inner.corner_radius = Some(radius);
		self
	}

	pub fn padding_x(mut self, padding: f32) -> Self {
		self.inner.padding_x = padding;
		self
	}

	pub fn spacing(mut self, spacing: f32) -> Self {
		self.inner.spacing = spacing;
		self
	}

	pub fn show_divider(mut self, show: bool) -> Self {
		self.inner.show_divider = show;
		self
	}

	pub fn show_minimize(mut self, show: bool) -> Self {
		self.inner.show_minimize = show;
		self
	}

	pub fn show_maximize(mut self, show: bool) -> Self {
		self.inner.show_maximize = show;
		self
	}

	pub fn show_close(mut self, show: bool) -> Self {
		self.inner.show_close = show;
		self
	}

	pub fn build(self) -> TitleBar {
		self.inner
	}
}
