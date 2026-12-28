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
	BoxConstraints, ButtonState, Cursor, DragPayload, DragPreview, Direction, DrawCtx, DropEffect, EventCtx, EventResponse, InputEvent, IntoMethod,
	LayoutCtx, MethodCallback, Modifiers, MouseButton, ObjectID, PropertyCtx, PropertyError, PropertyValue, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::{DColor, MonetRole};

use crate::scroll::ScrollState;


pub type TreePath = Vec<usize>;

/// Typed payload data attached to `DragPayload` when dragging an item from a [`TreeView`].
#[derive(Clone, Debug)]
pub struct TreeDragData {
	pub source_tree: ObjectID,
	pub source_path: TreePath,
	pub id: String,
	pub label: String,
}


#[derive(Clone, Debug, PartialEq)]
pub struct TreeItem {
	pub id: String,
	pub label: String,
	pub expanded: bool,
	pub badge: Option<String>,
	pub color: Option<DColor>,
	pub children: Vec<TreeItem>,
}

impl TreeItem {
	pub fn new(label: impl Into<String>) -> Self {
		let label = label.into();
		Self {
			id: label.clone(),
			label,
			expanded: false,
			badge: None,
			color: None,
			children: Vec::new(),
		}
	}

	pub fn with_id(mut self, id: impl Into<String>) -> Self {
		self.id = id.into();
		self
	}

	pub fn expanded(mut self, expanded: bool) -> Self {
		self.expanded = expanded;
		self
	}

	pub fn badge(mut self, badge: impl Into<String>) -> Self {
		self.badge = Some(badge.into());
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.color = Some(color.into());
		self
	}

	pub fn children(mut self, children: Vec<TreeItem>) -> Self {
		self.children = children;
		self
	}

	pub fn child(mut self, item: TreeItem) -> Self {
		self.children.push(item);
		self
	}

	fn matches_filter(&self, filter_lower: &str) -> bool {
		if filter_lower.is_empty() {
			return true;
		}
		if self.label.to_ascii_lowercase().contains(filter_lower) {
			return true;
		}
		self.children.iter().any(|c| c.matches_filter(filter_lower))
	}
}


#[derive(Clone, Debug)]
struct VisibleRow {
	path: TreePath,
	depth: usize,
	label: String,
	badge: Option<String>,
	color: Option<DColor>,
	has_children: bool,
	expanded: bool,
}

pub struct TreeView {
	pub items: Vec<TreeItem>,
	pub row_height: f32,
	pub indent: f32,
	pub padding: f32,
	pub filter: String,
	pub draggable: bool,
	pub drag_kind: String,
	pub show_guides: bool,
	pub background: Option<DColor>,
	pub corner_radius: Option<f32>,
	pub border_width: f32,
	pub border_color: Option<DColor>,
	pub font: Option<FontId>,
	pub font_size: f32,

	pub selected: Option<TreePath>,
	/// With `multi_select`: every selected item, `selected` included.
	pub selection: Vec<TreePath>,
	/// Ctrl+click adds an item to the selection or takes it out, Shift+click selects a range.
	pub multi_select: bool,
	pub scroll: ScrollState,

	pub on_selected: Option<MethodCallback>,
	/// The ids of the moved item and its new parent.
	pub on_reparented: Option<MethodCallback>,
	/// Id and label of an item without children that was double-clicked, or Enter pressed on it.
	pub on_activated: Option<MethodCallback>,
	/// Right click: id and label of the item (empty strings below the last one), then the position in the window.
	pub on_context: Option<MethodCallback>,
	/// The ids of all selected items, after a click that changed more than one of them.
	pub on_selection_changed: Option<MethodCallback>,

	visible_rows: Vec<VisibleRow>,
	hovered_row: Option<usize>,
	pressed_row: Option<(TreePath, bool)>,
	drop_target_path: Option<TreePath>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for TreeView {
	fn default() -> Self {
		Self {
			items: Vec::new(),
			row_height: 26.0,
			indent: 18.0,
			padding: 6.0,
			filter: String::new(),
			draggable: true,
			drag_kind: "nimbus/tree_item".to_string(),
			show_guides: true,
			background: None,
			corner_radius: None,
			border_width: 0.0,
			border_color: None,
			font: None,
			font_size: 13.5,
			selected: None,
			selection: Vec::new(),
			multi_select: false,
			scroll: ScrollState::new(),
			on_selected: None,
			on_reparented: None,
			on_activated: None,
			on_context: None,
			on_selection_changed: None,
			visible_rows: Vec::new(),
			hovered_row: None,
			pressed_row: None,
			drop_target_path: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl TreeView {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn builder() -> TreeViewBuilder {
		TreeViewBuilder::new()
	}

	pub fn item_at(&self, path: &[usize]) -> Option<&TreeItem> {
		if path.is_empty() {
			return None;
		}
		let mut cur = self.items.get(path[0])?;
		for &idx in &path[1..] {
			cur = cur.children.get(idx)?;
		}
		Some(cur)
	}

	pub fn item_at_mut(&mut self, path: &[usize]) -> Option<&mut TreeItem> {
		if path.is_empty() {
			return None;
		}
		let mut cur = self.items.get_mut(path[0])?;
		for &idx in &path[1..] {
			cur = cur.children.get_mut(idx)?;
		}
		Some(cur)
	}

	pub fn toggle_expanded(&mut self, path: &[usize]) -> bool {
		if let Some(item) = self.item_at_mut(path)
			&& !item.children.is_empty()
		{
			item.expanded = !item.expanded;
			return true;
		}
		false
	}

	/// Moves the item at `source` to become a child of `target`
	pub fn reparent(&mut self, source: &[usize], target: &[usize]) -> bool {
		if source.is_empty() || target.is_empty() {
			return false;
		}
		if source == target || target.starts_with(source) {
			return false;
		}

		// Compute adjusted target path after removing `source`
		let mut adjusted_target = target.to_vec();
		let src_parent = &source[..source.len() - 1];
		let src_idx = source[source.len() - 1];
		if adjusted_target.len() > src_parent.len()
			&& adjusted_target[..src_parent.len()] == *src_parent
			&& adjusted_target[src_parent.len()] > src_idx
		{
			adjusted_target[src_parent.len()] -= 1;
		}

		let Some(removed) = self.remove_at(source) else {
			return false;
		};

		if let Some(dest) = self.item_at_mut(&adjusted_target) {
			dest.expanded = true;
			dest.children.push(removed);
			let mut new_path = adjusted_target;
			new_path.push(dest.children.len() - 1);
			self.selected = Some(new_path);
			true
		} else {
			self.items.push(removed);
			false
		}
	}

	fn remove_at(&mut self, path: &[usize]) -> Option<TreeItem> {
		if path.is_empty() {
			return None;
		}
		if path.len() == 1 {
			if path[0] < self.items.len() {
				return Some(self.items.remove(path[0]));
			}
			return None;
		}
		let parent = self.item_at_mut(&path[..path.len() - 1])?;
		let idx = path[path.len() - 1];
		if idx < parent.children.len() {
			Some(parent.children.remove(idx))
		} else {
			None
		}
	}

	fn rebuild_visible_rows(&mut self) {
		self.visible_rows.clear();
		let filter_lower = self.filter.trim().to_ascii_lowercase();
		let mut path = Vec::new();
		Self::collect_rows(&self.items, 0, &filter_lower, &mut path, &mut self.visible_rows);
	}

	fn collect_rows(items: &[TreeItem], depth: usize, filter_lower: &str, path: &mut TreePath, out: &mut Vec<VisibleRow>) {
		for (i, item) in items.iter().enumerate() {
			if !item.matches_filter(filter_lower) {
				continue;
			}
			path.push(i);
			let has_children = !item.children.is_empty();
			let effective_expanded = item.expanded || !filter_lower.is_empty();
			out.push(VisibleRow {
				path: path.clone(),
				depth,
				label: item.label.clone(),
				badge: item.badge.clone(),
				color: item.color,
				has_children,
				expanded: effective_expanded,
			});
			if has_children && effective_expanded {
				Self::collect_rows(&item.children, depth + 1, filter_lower, path, out);
			}
			path.pop();
		}
	}

	fn row_at_y(&self, bounds: Rect<f32>, y: f32) -> Option<usize> {
		if y < bounds.y() + self.padding || y > bounds.max.y - self.padding {
			return None;
		}
		let rel_y = y - (bounds.y() + self.padding) + self.scroll.offset;
		if rel_y < 0.0 {
			return None;
		}
		let idx = (rel_y / self.row_height).floor() as usize;
		if idx < self.visible_rows.len() { Some(idx) } else { None }
	}

	fn select(&mut self, path: TreePath) {
		let had_more = self.selection.len() > 1;
		self.selection = vec![path.clone()];
		self.selected = Some(path.clone());
		if let Some(item) = self.item_at(&path)
			&& let Some(cb) = &self.on_selected
		{
			cb.call2(item.id.clone(), item.label.clone());
		}
		if had_more {
			self.report_selection();
		}
	}

	fn report_selection(&self) {
		if let Some(cb) = &self.on_selection_changed {
			let ids = self.selection.iter().filter_map(|p| self.item_at(p)).map(|i| PropertyValue::String(i.id.clone()));
			cb.call(&[PropertyValue::Array(ids.collect())]);
		}
	}

	fn is_in_selection(&self, path: &[usize]) -> bool {
		self.selected.as_deref() == Some(path) || (self.multi_select && self.selection.iter().any(|p| p == path))
	}

	fn click(&mut self, path: TreePath, modifiers: Modifiers) {
		if self.selection.is_empty() {
			self.selection.extend(self.selected.clone());
		}
		if self.multi_select && modifiers.ctrl {
			match self.selection.iter().position(|p| *p == path) {
				Some(i) if self.selection.len() > 1 => {
					self.selection.remove(i);
					self.selected = self.selection.last().cloned();
				}
				Some(_) => {}
				None => {
					self.selection.push(path.clone());
					self.selected = Some(path);
				}
			}
			self.report_selection();
			return;
		}
		let row_of = |p: &TreePath| self.visible_rows.iter().position(|r| r.path == *p);
		if self.multi_select
			&& modifiers.shift
			&& let Some(from) = self.selected.as_ref().and_then(row_of)
			&& let Some(to) = row_of(&path)
		{
			self.selection = self.visible_rows[from.min(to)..=from.max(to)].iter().map(|r| r.path.clone()).collect();
			self.report_selection();
			return;
		}
		self.select(path);
	}

	fn activate(&self, path: &[usize]) {
		if let (Some(item), Some(cb)) = (self.item_at(path), &self.on_activated) {
			cb.call2(item.id.clone(), item.label.clone());
		}
	}

	fn handle_key(&mut self, ctx: &mut EventCtx, key_name: &str) -> EventResponse {
		if ctx.modifiers().blocks_text() || self.visible_rows.is_empty() {
			return EventResponse::Ignored;
		}
		let last = self.visible_rows.len() - 1;
		let page = (self.last_bounds.get().height() / self.row_height).max(1.0) as usize;
		let current = self.visible_rows.iter().position(|row| Some(&row.path) == self.selected.as_ref());
		let row = current.map(|i| self.visible_rows[i].clone());
		let to = match key_name {
			"ArrowDown" => current.map_or(0, |i| i + 1),
			"ArrowUp" => current.map_or(last, |i| i.saturating_sub(1)),
			"PageDown" => current.map_or(0, |i| i + page),
			"PageUp" => current.map_or(0, |i| i.saturating_sub(page)),
			"Home" => 0,
			"End" => last,
			"ArrowRight" | "ArrowLeft" | "Enter" | "Space" | " " => {
				let Some(row) = row else { return EventResponse::Ignored };
				let toggles = match key_name {
					"ArrowRight" => row.has_children && !row.expanded,
					"ArrowLeft" => row.has_children && row.expanded,
					_ => row.has_children,
				};
				if toggles {
					self.toggle_expanded(&row.path);
					ctx.request_layout();
					return EventResponse::Handled;
				}
				match (key_name, current) {
					("ArrowRight", Some(i)) if row.has_children => i + 1,
					("ArrowLeft", Some(i)) if row.path.len() > 1 => {
						let parent = &row.path[..row.path.len() - 1];
						self.visible_rows.iter().position(|r| r.path == parent).unwrap_or(i)
					}
					("ArrowLeft" | "ArrowRight", _) => return EventResponse::Handled,
					("Enter", _) if self.on_activated.is_some() => {
						self.activate(&row.path);
						return EventResponse::Handled;
					}
					_ => return EventResponse::Ignored,
				}
			}
			_ => return EventResponse::Ignored,
		};
		let to = to.min(last);
		if current != Some(to) {
			self.select(self.visible_rows[to].path.clone());
		}
		let top = self.padding + to as f32 * self.row_height;
		self.scroll.show(top - self.padding, top + self.row_height + self.padding);
		ctx.request_layout();
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn chevron_rect(&self, bounds: Rect<f32>, row_idx: usize, depth: usize) -> Rect<f32> {
		let y = bounds.y() + self.padding + row_idx as f32 * self.row_height - self.scroll.offset;
		let x = bounds.x() + self.padding + depth as f32 * self.indent + 2.0;
		Rect::new(x, y, 18.0, self.row_height)
	}
}

fn draw_chevron(canvas: &mut Canvas2D, center: Vec2<f32>, expanded: bool, color: Color) {
	let s = 3.5;
	if expanded {
		// Downward chevron (v)
		let a = Vec2::new(center.x - s, center.y - s * 0.45);
		let b = Vec2::new(center.x, center.y + s * 0.55);
		let c = Vec2::new(center.x + s, center.y - s * 0.45);
		canvas.draw(CurveShape::line(a, b, 1.6, color));
		canvas.draw(CurveShape::line(b, c, 1.6, color));
	} else {
		// Rightward chevron (>)
		let a = Vec2::new(center.x - s * 0.45, center.y - s);
		let b = Vec2::new(center.x + s * 0.55, center.y);
		let c = Vec2::new(center.x - s * 0.45, center.y + s);
		canvas.draw(CurveShape::line(a, b, 1.6, color));
		canvas.draw(CurveShape::line(b, c, 1.6, color));
	}
}

impl Widget for TreeView {
	fn semantics(&self) -> Option<Semantics> {
		let selected = self.visible_rows.iter().position(|row| Some(&row.path) == self.selected.as_ref());
		Some(Semantics::new(Role::Tree, "").item(self.visible_rows.iter().map(|row| row.label.as_str()), selected))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		self.rebuild_visible_rows();
		let content_h = self.visible_rows.len() as f32 * self.row_height + self.padding * 2.0;
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			240.0
		};
		let h = if constraints.max_height.is_finite() && constraints.min_height >= constraints.max_height {
			constraints.max_height
		} else {
			content_h.max(60.0).min(constraints.max_height)
		};
		let final_size = constraints.constrain(Vec2::new(w, h));
		self.scroll.update(content_h, final_size.y);
		self.scroll.sync();
		final_size
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let bounds = ctx.bounds;
		if bounds.width() <= 2.0 || bounds.height() <= 2.0 {
			return;
		}

		let theme = ctx.theme;
		let monet = &theme.monet;
		let radius = self.corner_radius.unwrap_or(theme.radius.small);

		if let Some(bg) = self.background {
			let mut shape = RectShape::new(bounds, bg.get(monet)).radius(radius);
			if self.border_width > 0.0 {
				let bcol = self
					.border_color
					.map(|c| c.get(monet))
					.unwrap_or_else(|| monet[MonetRole::SurfaceOutlineVariant]);
				shape = shape.border(bcol, self.border_width);
			}
			canvas.draw(shape);
		} else if self.border_width > 0.0 {
			let bcol = self
				.border_color
				.map(|c| c.get(monet))
				.unwrap_or_else(|| monet[MonetRole::SurfaceOutlineVariant]);
			canvas.draw(
				RectShape::new(bounds, Color::TRANSPARENT)
					.radius(radius)
					.border(bcol, self.border_width),
			);
		}

		let font = Font::of(self.font, self.font_size);
		let badge_font = Font::of(self.font, 10.5);

		let inner_clip = Rect::new(
			bounds.x() + 1.0,
			bounds.y() + 1.0,
			(bounds.width() - 2.0).max(0.0),
			(bounds.height() - 2.0).max(0.0),
		);
		canvas.push_clip(inner_clip);

		let row_r = theme.radius.xsmall;
		let mut guide_col = monet[MonetRole::SurfaceOutlineVariant];
		guide_col.a = 0.45;

		for (i, row) in self.visible_rows.iter().enumerate() {
			let y = bounds.y() + self.padding + i as f32 * self.row_height - self.scroll.offset;
			if y + self.row_height < bounds.y() || y > bounds.max.y {
				continue;
			}

			let row_rect = Rect::new(
				bounds.x() + self.padding,
				y + 1.0,
				(bounds.width() - self.padding * 2.0).max(0.0),
				(self.row_height - 2.0).max(1.0),
			);

			let is_selected = self.is_in_selection(&row.path);
			let is_hovered = self.hovered_row == Some(i);
			let is_drop_target = self.drop_target_path.as_ref() == Some(&row.path);

			if is_drop_target {
				let mut fill = monet[MonetRole::Primary];
				fill.a = 0.22;
				canvas.draw(
					RectShape::new(row_rect, fill)
						.radius(row_r)
						.border(monet[MonetRole::Primary], theme.stroke.thick),
				);
			} else if is_selected {
				canvas.draw(RectShape::new(row_rect, monet[MonetRole::Primary]).radius(row_r));
			} else if is_hovered {
				canvas.draw(RectShape::new(row_rect, monet[MonetRole::SurfaceContainerHigh]).radius(row_r));
			}

			// Indent guides
			if self.show_guides && row.depth > 0 {
				for d in 0..row.depth {
					let gx = bounds.x() + self.padding + d as f32 * self.indent + 11.0;
					canvas.draw(RectShape::new(Rect::new(gx, y, 1.0, self.row_height), guide_col));
				}
			}

			let chev_r = self.chevron_rect(bounds, i, row.depth);
			let fg = if is_selected {
				monet[MonetRole::OnPrimary]
			} else {
				monet[MonetRole::OnSurface]
			};

			if row.has_children {
				draw_chevron(canvas, chev_r.center(), row.expanded, fg);
			}

			let mut text_x = chev_r.max.x + 2.0;
			if let Some(dot_col) = row.color {
				canvas.draw(RectShape::new(Rect::new(text_x, row_rect.center().y - 3.5, 7.0, 7.0), dot_col.get(monet)).radius(3.5));
				text_x += 12.0;
			}

			let badge = row.badge.as_deref().and_then(|badge| {
				let (bw, bh) = badge_font.measure_text(badge);
				let x = row_rect.max.x - bw - 8.0;
				(x > text_x + 24.0).then_some((badge, x, bh))
			});
			let text_end = badge.map_or(row_rect.max.x, |(_, x, _)| x) - 6.0;
			let label = font.fit(&row.label, text_end - text_x);
			let (_, th) = font.measure_text(&label);
			canvas.draw(TextShape::new(
				&label,
				font,
				self.font_size,
				Vec2::new(text_x, row_rect.center().y - th * 0.5),
				fg,
			));

			if let Some((badge, x, height)) = badge {
				let bcol = if is_selected {
					monet[MonetRole::OnPrimaryContainer]
				} else {
					monet[MonetRole::OnSurfaceVariant]
				};
				canvas.draw(TextShape::new(
					badge,
					badge_font,
					10.5,
					Vec2::new(x, row_rect.center().y - height * 0.5),
					bcol,
				));
			}
		}

		self.scroll.draw(canvas, bounds, true, theme);
		if self.scroll.is_animating() {
			ctx.request_layout();
			ctx.request_redraw();
		}

		canvas.pop_clip();
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, _direction: Direction) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);

		if let InputEvent::PointerScroll { .. } | InputEvent::TouchScroll { .. } | InputEvent::TouchScrollEnd = event {
			return self.scroll.handle_event(ctx, event, bounds, true);
		}

		match event {
			InputEvent::PointerMoved { position } => {
				let hov = self.row_at_y(bounds, position.y);
				if hov != self.hovered_row {
					self.hovered_row = hov;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::Key {
				key_name, pressed: true, ..
			} => self.handle_key(ctx, key_name),

			InputEvent::PointerLeft => {
				if self.hovered_row.is_some() {
					self.hovered_row = None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if let Some(row_idx) = self.row_at_y(bounds, position.y) {
					let row = self.visible_rows[row_idx].clone();
					let chev_r = self.chevron_rect(bounds, row_idx, row.depth);
					let hit_chevron = row.has_children && chev_r.contains_point(*position);
					self.pressed_row = Some((row.path.clone(), hit_chevron));

					if self.draggable && !hit_chevron {
						let item_id = self
							.item_at(&row.path)
							.and_then(|it| (!it.id.is_empty()).then(|| it.id.clone()))
							.unwrap_or_else(|| row.label.clone());
						let mut payload = DragPayload::new(
							self.drag_kind.clone(),
							TreeDragData {
								source_tree: ctx.node_id(),
								source_path: row.path.clone(),
								id: item_id.clone(),
								label: row.label.clone(),
							},
						);
						payload.value = Some(PropertyValue::String(item_id));
						payload.preview = DragPreview::Label(row.label.clone());
						ctx.begin_drag(*position, payload);
					}

					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				if let Some((pressed_path, hit_chevron)) = self.pressed_row.take() {
					if bounds.contains_point(*position)
						&& let Some(row_idx) = self.row_at_y(bounds, position.y)
						&& self.visible_rows[row_idx].path == pressed_path
					{
						let row = self.visible_rows[row_idx].clone();
						let chev_r = self.chevron_rect(bounds, row_idx, row.depth);
						if hit_chevron {
							if row.has_children && chev_r.contains_point(*position) && self.toggle_expanded(&row.path) {
								ctx.request_layout();
								ctx.request_redraw();
							}
							return EventResponse::Handled;
						}

						self.click(row.path.clone(), ctx.modifiers());
						if ctx.click_count() == 2 {
							if row.has_children {
								self.toggle_expanded(&row.path);
								ctx.request_layout();
							} else {
								self.activate(&row.path);
							}
						}
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Right,
				state: ButtonState::Pressed,
				position,
			} if self.on_context.is_some() => {
				let path = self.row_at_y(bounds, position.y).map(|i| self.visible_rows[i].path.clone());
				if let Some(path) = path.clone().filter(|p| !self.is_in_selection(p)) {
					self.select(path);
				}
				let (id, label) = path.and_then(|p| self.item_at(&p)).map(|i| (i.id.clone(), i.label.clone())).unwrap_or_default();
				if let Some(cb) = &self.on_context {
					cb.call(&[id.into(), label.into(), position.x.into(), position.y.into()]);
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::DragEnter { position, payload } | InputEvent::DragOver { position, payload } => {
				if let Some(data) = payload.data.downcast_ref::<TreeDragData>()
					&& data.source_tree == ctx.node_id()
				{
					let target = self.row_at_y(bounds, position.y).and_then(|idx| {
						let p = &self.visible_rows[idx].path;
						if p != &data.source_path && !p.starts_with(&data.source_path) {
							Some(p.clone())
						} else {
							None
						}
					});
					if target.is_some() {
						ctx.set_drop_effect(DropEffect::Move);
					} else {
						ctx.set_drop_effect(DropEffect::None);
					}
					if self.drop_target_path != target {
						self.drop_target_path = target;
						ctx.request_redraw();
					}
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::DragLeave => {
				if self.drop_target_path.take().is_some() {
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::Drop { position, payload } => {
				self.drop_target_path = None;
				self.pressed_row = None;
				if let Some(data) = payload.data.downcast_ref::<TreeDragData>()
					&& data.source_tree == ctx.node_id()
				{
					if let Some(idx) = self.row_at_y(bounds, position.y) {
						let target_path = self.visible_rows[idx].path.clone();
						if target_path != data.source_path && !target_path.starts_with(&data.source_path) {
							let target_id = self.item_at(&target_path).map(|i| i.id.clone()).unwrap_or_default();
							if self.reparent(&data.source_path, &target_path) {
								if let Some(cb) = &self.on_reparented {
									cb.call2(data.id.clone(), target_id);
								}
								ctx.request_layout();
							}
						}
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::DragEnded { .. } => {
				self.pressed_row = None;
				if self.drop_target_path.take().is_some() {
					ctx.request_redraw();
				}
				EventResponse::Handled
			}

			InputEvent::PointerCancel => {
				if self.pressed_row.take().is_some() || self.drop_target_path.take().is_some() {
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}

			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		Cursor::Default
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"items" => {
				if let Some(arr) = value.as_array() {
					self.items = parse_tree_items(arr);
				} else {
					return Err(PropertyError::InvalidValue {
						expected: "array of tree items",
					});
				}
			}
			"row_height" => self.row_height = value.expect_f32()?.clamp(18.0, 64.0),
			"indent" => self.indent = value.expect_f32()?.clamp(8.0, 48.0),
			"paddings" => self.padding = value.expect_f32()?.max(0.0),
			"filter" => self.filter = value.expect_str()?.to_string(),
			"draggable" => self.draggable = value.expect_bool()?,
			"drag_kind" => self.drag_kind = value.expect_str()?.to_string(),
			"multi_select" => self.multi_select = value.expect_bool()?,
			"show_guides" => self.show_guides = value.expect_bool()?,
			"background" => self.background = Some(value.expect_dcolor()?),
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?.max(0.0)),
			"border_width" => self.border_width = value.expect_f32()?.max(0.0),
			"border_color" => self.border_color = Some(value.expect_dcolor()?),
			"font_size" => self.font_size = value.expect_f32()?.clamp(9.0, 28.0),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_selected" | "on_reparented" | "on_activated" | "on_context" | "on_selection_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let slot = match method_name {
			"on_selected" => &mut self.on_selected,
			"on_reparented" => &mut self.on_reparented,
			"on_activated" => &mut self.on_activated,
			"on_context" => &mut self.on_context,
			"on_selection_changed" => &mut self.on_selection_changed,
			_ => return false,
		};
		*slot = Some(callback);
		true
	}
}

fn parse_tree_items(arr: &[PropertyValue]) -> Vec<TreeItem> {
	let mut out = Vec::with_capacity(arr.len());
	for val in arr {
		if let Some(s) = val.as_str() {
			out.push(TreeItem::new(s));
		} else if let Some(obj) = val.as_object() {
			let label = obj
				.get("text")
				.or_else(|| obj.get("label"))
				.or_else(|| obj.get("name"))
				.and_then(|v| v.as_str())
				.unwrap_or("Item")
				.to_string();
			let mut item = TreeItem::new(label);
			if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
				item.id = id.to_string();
			}
			if let Some(exp) = obj.get("expanded").and_then(|v| v.as_bool()) {
				item.expanded = exp;
			}
			if let Some(badge) = obj.get("badge").and_then(|v| v.as_str()) {
				item.badge = Some(badge.to_string());
			}
			if let Some(col) = obj.get("color").and_then(|v| v.resolve_dcolor()) {
				item.color = Some(col);
			}
			if let Some(children) = obj.get("items").or_else(|| obj.get("children")).and_then(|v| v.as_array()) {
				item.children = parse_tree_items(children);
			}
			out.push(item);
		}
	}
	out
}


#[derive(Default)]
pub struct TreeViewBuilder {
	inner: TreeView,
}

impl TreeViewBuilder {
	pub fn new() -> Self {
		Self {
			inner: TreeView::default(),
		}
	}

	pub fn items(mut self, items: Vec<TreeItem>) -> Self {
		self.inner.items = items;
		self
	}

	pub fn row_height(mut self, height: f32) -> Self {
		self.inner.row_height = height.clamp(18.0, 64.0);
		self
	}

	pub fn indent(mut self, indent: f32) -> Self {
		self.inner.indent = indent.clamp(8.0, 48.0);
		self
	}

	pub fn draggable(mut self, draggable: bool) -> Self {
		self.inner.draggable = draggable;
		self
	}

	pub fn color(mut self, color: impl Into<DColor>) -> Self {
		self.inner.background = Some(color.into());
		self
	}

	pub fn on_selected<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_selected = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_reparented<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_reparented = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> TreeView {
		self.inner
	}
}

impl From<TreeViewBuilder> for TreeView {
	fn from(builder: TreeViewBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn clicks_select_one_several_or_a_range() {
		let items = ["A", "B", "C", "D"].map(TreeItem::new).to_vec();
		let mut tv = TreeView { items, multi_select: true, ..Default::default() };
		tv.rebuild_visible_rows();
		let (ctrl, shift) = (Modifiers { ctrl: true, ..Default::default() }, Modifiers { shift: true, ..Default::default() });
		tv.click(vec![1], Modifiers::default());
		tv.click(vec![3], shift);
		assert_eq!(tv.selection, [[1], [2], [3]]);
		tv.click(vec![2], ctrl);
		tv.click(vec![0], ctrl);
		assert_eq!((tv.selection.clone(), tv.selected.clone()), (vec![vec![1], vec![3], vec![0]], Some(vec![0])));
		tv.click(vec![2], Modifiers::default());
		assert_eq!(tv.selection, [[2]]);
	}

	#[test]
	fn test_treeview_flatten_filter_and_reparent() {
		let mut tv = TreeView::builder()
			.items(vec![
				TreeItem::new("Root")
					.expanded(true)
					.child(TreeItem::new("Camera"))
					.child(TreeItem::new("Player").expanded(true).child(TreeItem::new("Sword"))),
				TreeItem::new("Environment"),
			])
			.build();

		tv.rebuild_visible_rows();
		assert_eq!(tv.visible_rows.len(), 5);

		// Cannot reparent a node into its own descendant
		assert!(!tv.reparent(&[0], &[0, 1]));

		// Move "Camera" ([0, 0]) into "Environment" ([1])
		assert!(tv.reparent(&[0, 0], &[1]));
		assert_eq!(tv.items[0].children.len(), 1);
		assert_eq!(tv.items[1].children.len(), 1);
		assert_eq!(tv.items[1].children[0].label, "Camera");

		// Filter matches ancestor + matching leaf
		tv.filter = "sword".to_string();
		tv.rebuild_visible_rows();
		assert_eq!(tv.visible_rows.len(), 3); // Root -> Player -> Sword
	}
}
