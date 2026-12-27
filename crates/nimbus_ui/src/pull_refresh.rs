// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, EventCtx, EventResponse, InputEvent, LayoutCtx, ObjectID, Widget};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::icon_button::IconDrawer;
use crate::scroll::ScrollView;


/// Pull-to-refresh wrapper around a vertical `ScrollView`.
/// Triggers `on_refresh` when pulled past `trigger_distance` at the top edge (`offset <= 1.0`).
pub struct PullRefresh {
	scroll: ObjectID,
	pub refreshing: bool,
	pub trigger_distance: f32,
	pub label: String,
	pub font: Option<FontId>,
	pub icon: Option<IconDrawer>,
	armed: bool,
	fallback_pull: f32,
	pull_shown: f32,
	on_refresh: Box<dyn FnMut() + Send>,
}

impl PullRefresh {
	pub fn new(scroll: ObjectID, on_refresh: impl FnMut() + Send + 'static) -> Self {
		Self {
			scroll,
			refreshing: false,
			trigger_distance: 72.0,
			label: "Refreshing...".to_string(),
			font: None,
			icon: None,
			armed: false,
			fallback_pull: 0.0,
			pull_shown: 0.0,
			on_refresh: Box::new(on_refresh),
		}
	}

	pub fn label(mut self, label: impl Into<String>) -> Self {
		self.label = label.into();
		self
	}

	pub fn font(mut self, font: FontId) -> Self {
		self.font = Some(font);
		self
	}

	pub fn icon(mut self, drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, nimbus_math::Color) + Send + 'static) -> Self {
		self.icon = Some(Box::new(drawer));
		self
	}

	pub fn trigger_distance(mut self, px: f32) -> Self {
		self.trigger_distance = px.max(32.0);
		self
	}
}

impl Widget for PullRefresh {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let size = constraints.constrain(Vec2::new(
			constraints.max_width.min(4096.0),
			constraints.max_height.min(4096.0),
		));
		for child in ctx.children() {
			ctx.layout_child(child, BoxConstraints::tight(size));
			ctx.set_child_position(child, Vec2::ZERO);
		}
		if let Some(sv) = ctx.tree.get_widget::<ScrollView>(self.scroll) {
			let over = if sv.scroll_y.offset <= 1.0 {
				sv.scroll_y.overscroll.value().max(0.0)
			} else {
				0.0
			};
			let touching = sv.scroll_y.touch_scrolling;
			if touching && over >= self.trigger_distance && !self.refreshing {
				self.armed = true;
			} else if !touching && self.armed {
				self.armed = false;
				if !self.refreshing {
					self.refreshing = true;
					(self.on_refresh)();
				}
			} else if !touching && over < 2.0 {
				self.armed = false;
			}
			self.pull_shown = over.max(self.fallback_pull);
		} else {
			self.pull_shown = self.fallback_pull;
		}
		size
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn draw_foreground(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		if self.pull_shown < 8.0 && !self.refreshing {
			return;
		}
		let rect = ctx.bounds;
		let monet = &ctx.theme.monet;
		let top = ctx.bounds.y() + 12.0 + (self.pull_shown * 0.45).min(48.0);
		let active = self.armed || self.refreshing;
		let font = Font::of(self.font, 13.0);
		let (w, h) = if self.refreshing {
			let (lw, _) = font.measure_text(&self.label);
			((lw + 52.0).max(116.0), 36.0)
		} else {
			(38.0, 38.0)
		};
		let pill = Rect::new(rect.center().x - w * 0.5, top, w, h);
		let bg = if active {
			monet[MonetRole::PrimaryContainer]
		} else {
			monet[MonetRole::SurfaceContainerHigh]
		};
		let fg = if active {
			monet[MonetRole::OnPrimaryContainer]
		} else {
			monet[MonetRole::OnSurface]
		};
		canvas.draw(
			RectShape::new(pill, bg)
				.radius(h * 0.5)
				.shadow(monet[MonetRole::Shadow], Vec2::new(0.0, 2.0), 8.0),
		);

		if self.refreshing {
			if let Some(draw_icon) = &self.icon {
				draw_icon(ctx, canvas, Rect::new(pill.x() + 10.0, pill.center().y - 10.0, 20.0, 20.0), fg);
			}
			let (_, lh) = font.measure_text(&self.label);
			let tx = if self.icon.is_some() { pill.x() + 36.0 } else { pill.x() + 16.0 };
			canvas.draw(TextShape::new(&self.label, font, 13.0, Vec2::new(tx, pill.center().y - lh * 0.5), fg));
		} else if let Some(draw_icon) = &self.icon {
			let ir = Rect::new(pill.center().x - 11.0, pill.center().y - 11.0, 22.0, 22.0);
			draw_icon(ctx, canvas, ir, fg);
		} else {
			let dot = Rect::new(pill.center().x - 5.0, pill.center().y - 5.0, 10.0, 10.0);
			canvas.draw(RectShape::new(dot, fg).radius(5.0));
		}
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::TouchScroll { delta } if delta.y > 0.0 || self.fallback_pull > 0.0 => {
				self.fallback_pull = (self.fallback_pull + delta.y).clamp(0.0, 140.0);
				if self.fallback_pull >= self.trigger_distance && !self.refreshing {
					self.armed = true;
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			InputEvent::TouchScrollEnd if self.fallback_pull > 0.0 => {
				self.fallback_pull = 0.0;
				if self.armed && !self.refreshing {
					self.armed = false;
					self.refreshing = true;
					(self.on_refresh)();
				}
				ctx.request_redraw();
				EventResponse::Handled
			}
			_ => EventResponse::Ignored,
		}
	}
}
