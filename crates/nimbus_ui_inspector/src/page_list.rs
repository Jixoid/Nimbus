// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;

use nimbus_core::{BoxConstraints, Cursor, DrawCtx, EventCtx, EventResponse, InputEvent, LayoutCtx, Widget};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, RectShape, TextShape};
use nimbus_theme::MonetRole;


const WIDTH: f32 = 176.0;
const ROW: f32 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub enum PageEntry {
	Heading(String),
	Page(usize, String),
	/// A page about something that is not available.
	Dim(usize, String),
}

/// The list of the pages of a large dialog, such as settings.
pub struct PageList {
	entries: Vec<PageEntry>,
	pub selected: usize,
	hovered: Option<usize>,
	/// Where it was drawn.
	bounds: Cell<Rect<f32>>,
	on_select: Box<dyn Fn(usize)>,
}

impl PageList {
	pub fn new(entries: Vec<PageEntry>, selected: usize, on_select: impl Fn(usize) + 'static) -> Self {
		Self { entries, selected, hovered: None, bounds: Cell::new(Rect::ZERO), on_select: Box::new(on_select) }
	}

	pub fn set_entries(&mut self, entries: Vec<PageEntry>) {
		self.entries = entries;
		self.hovered = None;
	}

	fn row(&self, i: usize) -> Rect<f32> {
		let bounds = self.bounds.get();
		Rect::new(bounds.x(), bounds.y() + i as f32 * ROW, bounds.width(), ROW)
	}

	fn page_at(&self, at: Vec2<f32>) -> Option<usize> {
		self.entries.iter().enumerate().find_map(|(i, entry)| match entry {
			PageEntry::Page(page, _) | PageEntry::Dim(page, _) if self.row(i).contains_point(at) => Some(*page),
			_ => None,
		})
	}
}

impl Widget for PageList {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(WIDTH, self.entries.len() as f32 * ROW))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.bounds.set(ctx.bounds);
		let (monet, radius) = (&ctx.theme.monet, ctx.theme.radius);
		for (i, entry) in self.entries.iter().enumerate() {
			let row = self.row(i);
			let (text, size, color) = match entry {
				PageEntry::Heading(text) => (text.as_str(), 11.5, monet[MonetRole::Primary]),
				PageEntry::Page(page, text) | PageEntry::Dim(page, text) => {
					let is_on = *page == self.selected;
					if is_on || self.hovered == Some(*page) {
						let role = if is_on { MonetRole::Primary } else { MonetRole::SurfaceContainerHighest };
						canvas.draw(RectShape::new(row, monet[role]).radius(radius.small));
					}
					let mut color = monet[if is_on { MonetRole::OnPrimary } else { MonetRole::OnSurface }];
					color.a *= if matches!(entry, PageEntry::Dim(..)) { 0.5 } else { 1.0 };
					(text.as_str(), 13.5, color)
				}
			};
			let font = Font::of(None, size);
			let y = row.center().y - font.measure_text(text).1 * 0.5;
			canvas.draw(TextShape::new(text, font, size, Vec2::new(row.x() + 10.0, y), color));
		}
	}

	fn cursor(&self) -> Cursor {
		if self.hovered.is_some() { Cursor::Pointer } else { Cursor::Default }
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let hovered = match event {
			InputEvent::PointerMoved { position } => self.page_at(*position),
			InputEvent::PointerLeft => None,
			// With the click, as a finger may also scroll the list.
			InputEvent::Click { position } => {
				if let Some(page) = self.page_at(*position) {
					self.selected = page;
					(self.on_select)(page);
					ctx.request_redraw();
				}
				return EventResponse::Handled;
			}
			InputEvent::PointerButton { .. } => return EventResponse::Handled,
			_ => return EventResponse::Ignored,
		};
		if hovered != self.hovered {
			self.hovered = hovered;
			ctx.request_redraw();
		}
		EventResponse::Ignored
	}
}
