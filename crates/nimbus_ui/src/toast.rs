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

use nimbus_core::{Role, Semantics};
use nimbus_core::{Anchor, Animated, BoxConstraints, DrawCtx, Easing, EventCtx, EventResponse, InputEvent, LayoutCtx, ObjectID, UiTree, Widget};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


const TOAST_MARGIN: f32 = 16.0;
const TOAST_SPACING: f32 = 10.0;
const TOAST_PADDING_X: f32 = 14.0;
const TOAST_PADDING_Y: f32 = 12.0;


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
	#[default]
	Info,
	Success,
	Warning,
	Error,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ToastStyle {
	/// Rich notification card with accent bar, optional title, countdown bar, and close button.
	#[default]
	Card,
	/// Native Android-style compact capsule pill: single-line text, no title/countdown/close button.
	Compact,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ToastPosition {
	#[default]
	BottomRight,
	BottomLeft,
	BottomCenter,
	TopRight,
	TopLeft,
	TopCenter,
}

impl ToastPosition {
	fn to_anchor(self) -> Anchor {
		match self {
			Self::BottomRight => Anchor::BottomRight,
			Self::BottomLeft => Anchor::BottomLeft,
			Self::BottomCenter => Anchor::BottomCenter,
			Self::TopRight => Anchor::TopRight,
			Self::TopLeft => Anchor::TopLeft,
			Self::TopCenter => Anchor::TopCenter,
		}
	}

	fn is_top(self) -> bool {
		matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
	}

	fn slide_dir_x(self) -> f32 {
		match self {
			Self::TopRight | Self::BottomRight => 1.0,
			Self::TopLeft | Self::BottomLeft => -1.0,
			Self::TopCenter | Self::BottomCenter => 0.0,
		}
	}
}


#[derive(Clone, Debug)]
pub struct Toast {
	pub title: Option<String>,
	pub message: String,
	pub kind: ToastKind,
	pub style: ToastStyle,
	pub duration: Duration,
	pub position: ToastPosition,
	pub closable: bool,
	pub width: f32,
	/// Extra offset from the bottom edge for bottom-anchored hosts (e.g. clearing a gesture bar or nav bar).
	pub bottom_offset: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
}

impl Default for Toast {
	fn default() -> Self {
		Self {
			title: None,
			message: String::new(),
			kind: ToastKind::Info,
			style: ToastStyle::Card,
			duration: Duration::from_millis(3500),
			position: ToastPosition::BottomRight,
			closable: true,
			width: 320.0,
			bottom_offset: 0.0,
			font: None,
			font_size: 14.0,
		}
	}
}

impl Toast {
	pub fn new(message: impl Into<String>) -> Self {
		Self {
			message: message.into(),
			..Default::default()
		}
	}

	/// Creates a compact native Android-style pill toast centered near the bottom.
	pub fn compact(message: impl Into<String>) -> Self {
		Self {
			title: None,
			message: message.into(),
			kind: ToastKind::Info,
			style: ToastStyle::Compact,
			duration: Duration::from_millis(2200),
			position: ToastPosition::BottomCenter,
			closable: false,
			width: 320.0,
			bottom_offset: 56.0,
			font: None,
			font_size: 14.5,
		}
	}

	pub fn builder() -> ToastBuilder {
		ToastBuilder::new()
	}

	pub fn show(tree: &mut UiTree, message: impl Into<String>) -> ObjectID {
		Self::push(tree, Self::new(message))
	}

	pub fn show_compact(tree: &mut UiTree, message: impl Into<String>) -> ObjectID {
		Self::push(tree, Self::compact(message))
	}

	pub fn push(tree: &mut UiTree, toast: Toast) -> ObjectID {
		let position = toast.position;
		let existing_host = tree
			.roots
			.iter()
			.copied()
			.find(|&root_id| tree.get_widget::<ToastHost>(root_id).is_some_and(|h| h.position == position));

		let host_id = if let Some(id) = existing_host {
			id
		} else {
			let id = tree.insert_root(ToastHost::new(position));
			tree.set_anchor(id, Some(position.to_anchor()));
			id
		};

		if let Some(host) = tree.get_widget_mut::<ToastHost>(host_id) {
			host.push(toast);
		}

		tree.needs_layout = true;
		tree.needs_redraw = true;
		host_id
	}
}


#[derive(Default)]
pub struct ToastBuilder {
	inner: Toast,
}

impl ToastBuilder {
	pub fn new() -> Self {
		Self { inner: Toast::default() }
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		let s = title.into();
		self.inner.title = if s.is_empty() { None } else { Some(s) };
		self
	}

	pub fn message(mut self, message: impl Into<String>) -> Self {
		self.inner.message = message.into();
		self
	}

	pub fn kind(mut self, kind: ToastKind) -> Self {
		self.inner.kind = kind;
		self
	}

	pub fn style(mut self, style: ToastStyle) -> Self {
		self.inner.style = style;
		self
	}

	/// Configures this toast as a native Android-style compact capsule pill.
	pub fn compact(mut self) -> Self {
		self.inner.title = None;
		self.inner.style = ToastStyle::Compact;
		self.inner.position = ToastPosition::BottomCenter;
		self.inner.duration = Duration::from_millis(2200);
		self.inner.closable = false;
		self.inner.font_size = 14.5;
		self.inner.width = 320.0;
		self.inner.bottom_offset = 56.0;
		self
	}

	pub fn bottom_offset(mut self, offset: f32) -> Self {
		self.inner.bottom_offset = offset.max(0.0);
		self
	}

	pub fn duration(mut self, duration: Duration) -> Self {
		self.inner.duration = duration;
		self
	}

	pub fn position(mut self, position: ToastPosition) -> Self {
		self.inner.position = position;
		self
	}

	pub fn closable(mut self, closable: bool) -> Self {
		self.inner.closable = closable;
		self
	}

	pub fn width(mut self, width: f32) -> Self {
		self.inner.width = width.max(180.0);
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

	pub fn build(self) -> Toast {
		self.inner
	}

	pub fn show(self, tree: &mut UiTree) -> ObjectID {
		Toast::push(tree, self.inner)
	}
}

impl From<ToastBuilder> for Toast {
	fn from(builder: ToastBuilder) -> Self {
		builder.build()
	}
}


struct ToastEntry {
	toast: Toast,
	progress: Animated<f32>,
	elapsed_secs: Cell<f32>,
	last_tick: Cell<Instant>,
	dismissing: Cell<bool>,
	card_width: f32,
	card_height: f32,
}

impl ToastEntry {
	fn new(toast: Toast) -> Self {
		let mut progress = Animated::new(0.0);
		progress.set_target(1.0, Duration::from_millis(200), Easing::EmphasizedDecelerate);
		let card_width = toast.width;
		Self {
			toast,
			progress,
			elapsed_secs: Cell::new(0.0),
			last_tick: Cell::new(Instant::now()),
			dismissing: Cell::new(false),
			card_width,
			card_height: 52.0,
		}
	}

	fn begin_dismiss(&self) {
		if !self.dismissing.get() {
			self.dismissing.set(true);
		}
	}
}

fn draw_close_x(canvas: &mut Canvas2D, center: Vec2<f32>, half_extent: f32, thickness: f32, color: Color) {
	let steps = 10usize;
	let r = thickness * 0.5;
	for i in 0..=steps {
		let t = (i as f32 / steps as f32) * 2.0 - 1.0;
		let offset = t * half_extent;

		canvas.draw(RectShape::new(Rect::new(center.x + offset - r, center.y + offset - r, thickness, thickness), color).radius(r));
		canvas.draw(RectShape::new(Rect::new(center.x + offset - r, center.y - offset - r, thickness, thickness), color).radius(r));
	}
}


pub struct ToastHost {
	pub position: ToastPosition,
	pub max_visible: usize,
	entries: Vec<ToastEntry>,
	hovered_index: Option<usize>,
	hovered_close: Option<usize>,
	last_bounds: Cell<Rect<f32>>,
}

impl ToastHost {
	pub fn new(position: ToastPosition) -> Self {
		Self {
			position,
			max_visible: 5,
			entries: Vec::new(),
			hovered_index: None,
			hovered_close: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}

	pub fn push(&mut self, toast: Toast) {
		self.entries.push(ToastEntry::new(toast));
		if self.entries.len() > self.max_visible {
			let excess = self.entries.len() - self.max_visible;
			for entry in self.entries.iter_mut().take(excess) {
				if !entry.dismissing.get() {
					entry.dismissing.set(true);
					entry.progress.set_target(0.0, Duration::from_millis(160), Easing::Accelerate);
				}
			}
		}
	}

	pub fn is_empty(&self) -> bool {
		self.entries.is_empty()
	}

	fn max_bottom_offset(&self) -> f32 {
		if self.position.is_top() {
			0.0
		} else {
			self.entries.iter().map(|e| e.toast.bottom_offset).fold(0.0f32, f32::max)
		}
	}

	fn card_rects(&self, bounds: Rect<f32>) -> Vec<Rect<f32>> {
		let mut rects = Vec::with_capacity(self.entries.len());
		if self.entries.is_empty() {
			return rects;
		}

		let inner_w = (bounds.width() - TOAST_MARGIN * 2.0).max(0.0);
		let mut y = bounds.y() + TOAST_MARGIN;

		if self.position.is_top() {
			for (i, entry) in self.entries.iter().enumerate() {
				if i > 0 {
					y += TOAST_SPACING;
				}
				let w = entry.card_width.min(inner_w);
				let x = match self.position {
					ToastPosition::TopLeft => bounds.x() + TOAST_MARGIN,
					ToastPosition::TopCenter => bounds.x() + (bounds.width() - w) * 0.5,
					_ => bounds.max.x - TOAST_MARGIN - w,
				};
				rects.push(Rect::new(x, y, w, entry.card_height));
				y += entry.card_height;
			}
		} else {
			let mut cursor_y = bounds.max.y - TOAST_MARGIN - self.max_bottom_offset();
			rects.resize(self.entries.len(), Rect::ZERO);
			for (i, entry) in self.entries.iter().enumerate().rev() {
				cursor_y -= entry.card_height;
				let w = entry.card_width.min(inner_w);
				let x = match self.position {
					ToastPosition::BottomLeft => bounds.x() + TOAST_MARGIN,
					ToastPosition::BottomCenter => bounds.x() + (bounds.width() - w) * 0.5,
					_ => bounds.max.x - TOAST_MARGIN - w,
				};
				rects[i] = Rect::new(x, cursor_y, w, entry.card_height);
				cursor_y -= TOAST_SPACING;
			}
		}

		rects
	}

	/// A compact toast that has no close button is only there to be read.
	fn takes_pointer(toast: &Toast) -> bool {
		toast.style != ToastStyle::Compact || toast.closable
	}

	fn close_rect(card: Rect<f32>) -> Rect<f32> {
		let size = 22.0;
		Rect::new(card.max.x - size - 8.0, card.y() + 8.0, size, size)
	}
}

impl Widget for ToastHost {
	fn semantics(&self) -> Option<Semantics> {
		let toast = &self.entries.last()?.toast;
		let title = toast.title.as_deref().unwrap_or_default();
		Some(Semantics::new(Role::Status, title).value(&toast.message))
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		for entry in &mut self.entries {
			if entry.dismissing.get() && *entry.progress.target() > 0.01 {
				entry.progress.set_target(0.0, Duration::from_millis(180), Easing::Accelerate);
			}
		}

		self
			.entries
			.retain(|e| !(e.dismissing.get() && !e.progress.is_animating() && e.progress.value() <= 0.001));

		if self.entries.is_empty() {
			self.hovered_index = None;
			self.hovered_close = None;
			return Vec2::ZERO;
		}

		let mut max_w = 0.0f32;
		let mut total_h = 0.0f32;

		for (i, entry) in self.entries.iter_mut().enumerate() {
			let (msg_w, msg_h) = ctx.measure_text_with_font(&entry.toast.message, entry.toast.font, entry.toast.font_size);
			let (w, h) = match entry.toast.style {
				ToastStyle::Compact => {
					let dot_space = if entry.toast.kind == ToastKind::Info { 0.0 } else { 14.0 };
					let w = (msg_w + dot_space + 36.0).clamp(96.0, entry.toast.width).ceil();
					let h = (msg_h + 20.0).clamp(38.0, 48.0).ceil();
					(w, h)
				}
				ToastStyle::Card => {
					let title_h = if let Some(title) = &entry.toast.title {
						let (_, th) = ctx.measure_text_with_font(title, entry.toast.font, entry.toast.font_size + 1.0);
						th + 4.0
					} else {
						0.0
					};
					let h = (TOAST_PADDING_Y * 2.0 + title_h + msg_h + 4.0).max(48.0).ceil();
					(entry.toast.width, h)
				}
			};
			entry.card_width = w;
			entry.card_height = h;
			max_w = max_w.max(w);
			if i > 0 {
				total_h += TOAST_SPACING;
			}
			total_h += h;
		}

		let extra_bottom = self.max_bottom_offset();
		let desired = Vec2::new(max_w + TOAST_MARGIN * 2.0, total_h + TOAST_MARGIN * 2.0 + extra_bottom);
		constraints.constrain(desired)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		if self.entries.is_empty() {
			return;
		}

		let now = Instant::now();
		let monet = &ctx.theme.monet;
		let rects = self.card_rects(ctx.bounds);

		let mut needs_redraw = false;
		let mut needs_layout = false;

		for (i, (entry, base_card)) in self.entries.iter().zip(rects.iter()).enumerate() {
			let dt = now.duration_since(entry.last_tick.get()).as_secs_f32().min(0.1);
			entry.last_tick.set(now);

			let is_hovered = self.hovered_index == Some(i);
			let dur_secs = entry.toast.duration.as_secs_f32();

			if !entry.dismissing.get() && dur_secs > 0.0 {
				if !is_hovered {
					let next_elapsed = entry.elapsed_secs.get() + dt;
					entry.elapsed_secs.set(next_elapsed);
					if next_elapsed >= dur_secs {
						entry.begin_dismiss();
						needs_layout = true;
					}
				}
				needs_redraw = true;
			}

			if entry.progress.is_animating() {
				needs_redraw = true;
			} else if entry.dismissing.get() && entry.progress.value() <= 0.001 {
				needs_layout = true;
				continue;
			}

			let t = entry.progress.value().clamp(0.0, 1.0);
			if t <= 0.001 {
				continue;
			}

			let slide_x = if entry.toast.style == ToastStyle::Compact {
				0.0
			} else {
				self.position.slide_dir_x() * (1.0 - t) * 28.0
			};
			let slide_y = if entry.toast.style == ToastStyle::Compact {
				let dir_y = if self.position.is_top() { -1.0 } else { 1.0 };
				dir_y * (1.0 - t) * 10.0
			} else if self.position.slide_dir_x() == 0.0 {
				let dir_y = if self.position.is_top() { -1.0 } else { 1.0 };
				dir_y * (1.0 - t) * 18.0
			} else {
				0.0
			};

			let card = Rect::new(
				base_card.x() + slide_x,
				base_card.y() + slide_y,
				base_card.width(),
				base_card.height(),
			);

			let accent = match entry.toast.kind {
				ToastKind::Info => monet[MonetRole::Primary],
				ToastKind::Success => Color::from_oklch(0.72, 0.14, 145.0),
				ToastKind::Warning => Color::from_oklch(0.78, 0.14, 75.0),
				ToastKind::Error => monet[MonetRole::Error],
			};

			if entry.toast.style == ToastStyle::Compact {
				let mut bg = monet[MonetRole::SurfaceContainerHighest];
				bg.a *= 0.96 * t;
				let mut border = monet[MonetRole::SurfaceOutlineVariant];
				border.a *= 0.55 * t;
				let shadow = Color::new(0.0, 0.0, 0.0, 0.26 * t);
				canvas.draw(
					RectShape::new(card, bg)
						.radius(card.height() * 0.5)
						.border(border, ctx.theme.stroke.thin)
						.shadow(shadow, Vec2::new(0.0, 3.0), 10.0),
				);

				let has_dot = entry.toast.kind != ToastKind::Info;
				let dot_space = if has_dot { 14.0 } else { 0.0 };
				let text_w = (card.width() - 36.0 - dot_space).max(16.0);
				let msg_font = Font::of(entry.toast.font, entry.toast.font_size);
				let fitted = msg_font.fit(&entry.toast.message, text_w);
				let (mw, mh) = msg_font.measure_text(&fitted);
				let content_w = mw + dot_space;
				let start_x = card.x() + (card.width() - content_w) * 0.5;

				if has_dot {
					let mut dot_col = accent;
					dot_col.a *= t;
					let d = 7.5;
					canvas.draw(
						RectShape::new(
							Rect::new(start_x, card.y() + (card.height() - d) * 0.5, d, d),
							dot_col,
						)
						.radius(d * 0.5),
					);
				}

				let mut msg_col = monet[MonetRole::OnSurface];
				msg_col.a *= t;
				canvas.draw(TextShape::new(
					&fitted,
					msg_font,
					entry.toast.font_size,
					Vec2::new(start_x + dot_space, card.y() + (card.height() - mh) * 0.5),
					msg_col,
				));
				continue;
			}

			let mut bg = monet[MonetRole::SurfaceContainerHigh];
			bg.a *= t;
			let mut border = monet[MonetRole::SurfaceOutlineVariant];
			border.a *= t;
			let shadow = Color::new(0.0, 0.0, 0.0, 0.36 * t);

			canvas.draw(
				RectShape::new(card, bg)
					.radius(ctx.theme.radius.medium)
					.border(border, ctx.theme.stroke.thin)
					.shadow(shadow, Vec2::new(0.0, 4.0), 14.0),
			);

			// Left severity accent bar
			let mut bar_col = accent;
			bar_col.a *= t;
			let bar_rect = Rect::new(card.x() + 6.0, card.y() + 8.0, 3.5, (card.height() - 16.0).max(0.0));
			canvas.draw(RectShape::new(bar_rect, bar_col).radius(2.0));

			// Countdown progress line along bottom edge
			if dur_secs > 0.0 {
				let remaining = (1.0 - entry.elapsed_secs.get() / dur_secs).clamp(0.0, 1.0);
				if remaining > 0.005 {
					let prog_w = (card.width() - 24.0).max(0.0) * remaining;
					let mut prog_col = accent;
					prog_col.a *= 0.65 * t;
					canvas.draw(RectShape::new(Rect::new(card.x() + 12.0, card.max.y - 3.0, prog_w, 2.0), prog_col).radius(1.0));
				}
			}

			// Text area
			let text_x = card.x() + 18.0;
			let right_pad = if entry.toast.closable { 34.0 } else { TOAST_PADDING_X };
			let text_w = (card.width() - 18.0 - right_pad).max(0.0);
			let text_clip = Rect::new(text_x, card.y(), text_w, card.height());

			canvas.push_clip(text_clip);

			let mut text_y = card.y() + TOAST_PADDING_Y;
			if let Some(title) = &entry.toast.title {
				let title_size = entry.toast.font_size + 1.0;
				let title_font = Font::of(entry.toast.font, title_size);
				let mut title_col = monet[MonetRole::OnSurface];
				title_col.a *= t;
				let (_, th) = title_font.measure_text(title);
				canvas.draw(TextShape::new(
					&title_font.fit(title, text_w),
					title_font,
					title_size,
					Vec2::new(text_x, text_y),
					title_col,
				));
				text_y += th + 4.0;
			}

			let msg_font = Font::of(entry.toast.font, entry.toast.font_size);
			let mut msg_col = if entry.toast.title.is_some() {
				monet[MonetRole::OnSurfaceVariant]
			} else {
				monet[MonetRole::OnSurface]
			};
			msg_col.a *= t;
			canvas.draw(TextShape::new(
				&msg_font.fit(&entry.toast.message, text_w),
				msg_font,
				entry.toast.font_size,
				Vec2::new(text_x, text_y),
				msg_col,
			));

			canvas.pop_clip();

			// Close button
			if entry.toast.closable {
				let close_r = Self::close_rect(card);
				let close_hov = self.hovered_close == Some(i);
				if close_hov {
					let mut hbg = monet[MonetRole::SurfaceContainerHighest];
					hbg.a *= t;
					canvas.draw(RectShape::new(close_r, hbg).radius(close_r.height() * 0.5));
				}
				let mut icon_col = if close_hov {
					monet[MonetRole::OnSurface]
				} else {
					monet[MonetRole::OnSurfaceVariant]
				};
				icon_col.a *= t;
				draw_close_x(canvas, close_r.center(), 3.8, 1.35, icon_col);
			}
		}

		if needs_layout {
			ctx.request_layout();
		}
		if needs_redraw {
			ctx.request_redraw();
		}
	}

	// The bounds include the margins and the offset from the bottom.
	fn is_hit(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> bool {
		let cards = self.card_rects(bounds);
		self.entries.iter().zip(cards).any(|(entry, card)| Self::takes_pointer(&entry.toast) && card.contains_point(pos))
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = self.last_bounds.get();
		let rects = self.card_rects(bounds);

		match event {
			InputEvent::PointerMoved { position } => {
				let mut new_hov = None;
				let mut new_close = None;
				for (i, &card) in rects.iter().enumerate() {
					if !Self::takes_pointer(&self.entries[i].toast) {
						continue;
					}
					if card.contains_point(*position) {
						new_hov = Some(i);
						if self.entries[i].toast.closable && Self::close_rect(card).contains_point(*position) {
							new_close = Some(i);
						}
						break;
					}
				}
				if new_hov != self.hovered_index || new_close != self.hovered_close {
					self.hovered_index = new_hov;
					self.hovered_close = new_close;
					ctx.request_redraw();
				}
				if new_hov.is_some() {
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}

			InputEvent::PointerLeft => {
				if self.hovered_index.is_some() || self.hovered_close.is_some() {
					self.hovered_index = None;
					self.hovered_close = None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::Click { position } => {
				for (i, &card) in rects.iter().enumerate() {
					if !Self::takes_pointer(&self.entries[i].toast) {
						continue;
					}
					if card.contains_point(*position) {
						if self.entries[i].toast.closable {
							self.entries[i].dismissing.set(true);
							self.entries[i]
								.progress
								.set_target(0.0, Duration::from_millis(160), Easing::Accelerate);
							ctx.request_layout();
							ctx.request_redraw();
						}
						return EventResponse::Handled;
					}
				}
				EventResponse::Ignored
			}

			_ => EventResponse::Ignored,
		}
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_card_keeps_the_pointer_from_what_is_underneath() {
		let window = Vec2::new(412.0, 915.0);
		let hits = |toast: Toast| {
			let mut tree = UiTree::new();
			let page = tree.insert_root(crate::Stack::default());
			let host_id = Toast::push(&mut tree, toast);
			tree.layout_all(window);
			let host = tree.get_widget::<ToastHost>(host_id).unwrap();
			let card = host.card_rects(tree.bounds(host_id))[0];
			// The toast itself, right beside it, and all the way down to the edge of the window.
			let places = [card.center(), Vec2::new(card.x() - 4.0, card.center().y), Vec2::new(206.0, card.max.y + 4.0), Vec2::new(206.0, 910.0)];
			places.map(|pos| {
				let hit = tree.hit_test(pos);
				assert!(hit == Some(page) || hit == Some(host_id));
				hit == Some(host_id)
			})
		};
		let toast = || Toast::builder().message("Beğenildi");
		assert_eq!(hits(toast().compact().bottom_offset(150.0).build()), [false; 4]);
		assert_eq!(hits(toast().compact().closable(true).bottom_offset(150.0).build()), [true, false, false, false]);
		assert_eq!(hits(toast().bottom_offset(150.0).build()), [true, false, false, false]);
	}

	#[test]
	fn compact_toast_is_tight_capsule_and_card_stays_full() {
		let mut tree = UiTree::new();
		let host_id = Toast::show_compact(&mut tree, "Beğenildi");
		tree.layout_all(Vec2::new(412.0, 915.0));

		let host = tree.get_widget::<ToastHost>(host_id).unwrap();
		assert_eq!(host.position, ToastPosition::BottomCenter);
		assert_eq!(host.entries.len(), 1);
		assert_eq!(host.entries[0].toast.style, ToastStyle::Compact);
		assert!(!host.entries[0].toast.closable);
		assert!(host.entries[0].card_width < 220.0, "compact width was {}", host.entries[0].card_width);
		assert!(host.entries[0].card_height <= 48.0, "compact height was {}", host.entries[0].card_height);

		let mut tree2 = UiTree::new();
		let card_host_id = Toast::show(&mut tree2, "Normal toast message");
		tree2.layout_all(Vec2::new(412.0, 915.0));

		let card_host = tree2.get_widget::<ToastHost>(card_host_id).unwrap();
		assert_eq!(card_host.entries[0].toast.style, ToastStyle::Card);
		assert_eq!(card_host.entries[0].card_width, 320.0);
		assert!(card_host.entries[0].card_height >= 48.0);
	}
}
