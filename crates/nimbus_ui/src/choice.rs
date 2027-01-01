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
	Animated, BoxConstraints, ButtonState, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, MouseButton,
	PropertyCtx, PropertyValue, Spring, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::icon_button::IconDrawer;


/// Options beside each other, one of which is chosen. Labels that do not fit are shortened, the longest first.
pub struct Choice {
	pub tabs: Vec<String>,
	pub tab_id: i32,
	/// Drawn before the label of the tab with the same index. May be shorter than `tabs`.
	pub icons: Vec<Option<IconDrawer>>,
	pub icon_size: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	/// The default suits a mouse. A finger wants 40 or more.
	pub height: f32,
	/// Takes all the width there is, with options that are equally wide where the labels allow it.
	pub expand: bool,
	pub on_changed: Option<MethodCallback>,

	indicator: RefCell<Animated<Rect<f32>>>,
	hovered_tab: Option<usize>,
	pressed_tab: Option<usize>,
	last_bounds: Cell<Rect<f32>>,
}

impl Default for Choice {
	fn default() -> Self {
		Self {
			tabs: Vec::new(),
			tab_id: 0,
			icons: Vec::new(),
			icon_size: 18.0,
			font: None,
			font_size: 14.0,
			height: 28.0,
			expand: false,
			on_changed: None,
			indicator: RefCell::new(Animated::new(Rect::ZERO)),
			hovered_tab: None,
			pressed_tab: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

/// Between two options.
const GAP: f32 = 4.0;
/// Beside what is in an option.
const PADDING: f32 = 6.0;
const ICON_GAP: f32 = 6.0;

impl Choice {
	fn icon(&self, index: usize) -> Option<&IconDrawer> {
		self.icons.get(index)?.as_ref()
	}

	/// What the icon of an option takes of its width, with the gap to the label.
	fn icon_width(&self, index: usize) -> f32 {
		match self.icon(index) {
			Some(_) if self.tabs[index].is_empty() => self.icon_size,
			Some(_) => self.icon_size + ICON_GAP,
			None => 0.0,
		}
	}

	/// How wide each option wants to be.
	fn natural_widths(&self) -> Vec<f32> {
		let font = Font::of(self.font, self.font_size);
		let width = |(i, tab): (usize, &String)| self.icon_width(i) + font.measure_text(tab).0 + PADDING * 2.0;
		self.tabs.iter().enumerate().map(width).collect()
	}

	/// The left edge and the width of each option, in a widget that is `width` wide.
	fn segments(&self, width: f32) -> Vec<(f32, f32)> {
		let mut widths = self.natural_widths();
		if widths.is_empty() {
			return Vec::new();
		}
		let count = widths.len() as f32;
		let room = (width - GAP * (count - 1.0)).max(0.0);
		let wanted: f32 = widths.iter().sum();
		let share = room / count;
		// A width that went through a layout may have lost a little.
		if wanted > room + 0.5 {
			let most = most_for_each(&widths, room);
			widths.iter_mut().for_each(|width| *width = width.min(most));
		} else if self.expand && widths.iter().all(|width| *width <= share) {
			widths.fill(share);
		} else if self.expand {
			widths.iter_mut().for_each(|width| *width += (room - wanted).max(0.0) / count);
		}
		let mut x = 0.0;
		widths
			.into_iter()
			.map(|width| {
				let segment = (x, width);
				x += width + GAP;
				segment
			})
			.collect()
	}

	/// The option in a widget of this height, as wide as it was drawn the last time.
	pub fn local_tab_rect(&self, height: f32, index: usize) -> Option<Rect<f32>> {
		let drawn = self.last_bounds.get().width();
		let width = if drawn > 0.0 { drawn } else { f32::INFINITY };
		self.local_rect(Vec2::new(width, height), index)
	}

	fn local_rect(&self, size: Vec2<f32>, index: usize) -> Option<Rect<f32>> {
		let width = if size.x.is_finite() { size.x } else { self.natural_width() };
		let &(x, width) = self.segments(width).get(index)?;
		Some(Rect::new(x, 0.0, width, size.y))
	}

	fn natural_width(&self) -> f32 {
		let widths = self.natural_widths();
		widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32
	}

	pub fn tab_rect(&self, bounds: Rect<f32>, index: usize) -> Option<Rect<f32>> {
		self
			.local_rect(bounds.size(), index)
			.map(|r| Rect::new(bounds.x() + r.x(), bounds.y() + r.y(), r.width(), r.height()))
	}

	/// The option at `x`, or the one beside the gap there.
	pub fn tab_at_x(&self, bounds: Rect<f32>, x: f32) -> Option<usize> {
		let x = x - bounds.x();
		let is_at = |&(start, width): &(f32, f32)| x >= start - GAP * 0.5 && x <= start + width + GAP * 0.5;
		self.segments(bounds.width()).iter().position(is_at)
	}

	fn select(&mut self, index: usize) {
		if index >= self.tabs.len() || self.tab_id == index as i32 {
			return;
		}
		self.tab_id = index as i32;
		let bounds = self.last_bounds.get();
		// Before it was drawn, there is nowhere to come from.
		if let Some(target) = self.local_rect(bounds.size(), index).filter(|_| bounds.width() > 0.0) {
			self.indicator.get_mut().set_target_spring(target, Spring::INTERACTIVE);
		}
		if let Some(cb) = &mut self.on_changed {
			cb.call2(self.tab_id, self.tabs[index].clone());
		}
	}
}

impl Choice {
	fn draw_options(&self, ctx: &DrawCtx, canvas: &mut Canvas2D, segments: &[(f32, f32)], role: MonetRole) {
		let (bounds, color) = (ctx.bounds, ctx.theme.monet[role]);
		let font = Font::of(self.font, self.font_size);
		for (i, (tab, &(x, width))) in self.tabs.iter().zip(segments).enumerate() {
			let icon_width = self.icon_width(i);
			let label = font.fit(tab, (width - PADDING * 2.0 - icon_width).max(0.0));
			let (text_w, text_h) = font.measure_text(&label);
			let start = bounds.x() + x + (width - icon_width - text_w) * 0.5;
			if let Some(draw_icon) = self.icon(i) {
				let top = bounds.center().y - self.icon_size * 0.5;
				draw_icon(ctx, canvas, Rect::new(start, top, self.icon_size, self.icon_size), color);
			}
			let at = Vec2::new(start + icon_width, bounds.y() + (bounds.height() - text_h) * 0.5);
			canvas.draw(TextShape::new(&label, font, self.font_size, at, color));
		}
	}
}

/// The width that no option may be wider than, so that all of them fit in `room`. Those that want less keep what they have.
fn most_for_each(widths: &[f32], room: f32) -> f32 {
	let mut sorted = widths.to_vec();
	sorted.sort_by(f32::total_cmp);
	let mut left = room;
	for (i, width) in sorted.iter().enumerate() {
		let share = left / (sorted.len() - i) as f32;
		if *width > share {
			return share;
		}
		left -= width;
	}
	f32::INFINITY
}

impl Widget for Choice {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::Tabs, "").item(self.tabs.iter().map(String::as_str), usize::try_from(self.tab_id).ok()))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = if self.expand && constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			self.natural_width().ceil()
		};
		constraints.constrain(Vec2::new(width, self.height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let monet = &ctx.theme.monet;
		let bounds = ctx.bounds;
		let radius = ctx.theme.radius.large.min(bounds.height() * 0.5);

		canvas.draw(RectShape::new(bounds, monet[MonetRole::SurfaceContainerHigh]).radius(radius));

		let segments = self.segments(bounds.width());
		self.draw_options(ctx, canvas, &segments, MonetRole::OnSurface);

		// The chosen one: a pill that slides, with the same options in another color in it.
		let Some(&(x, width)) = usize::try_from(self.tab_id).ok().and_then(|index| segments.get(index)) else { return };
		let pill = {
			let target = Rect::new(x, 0.0, width, bounds.height());
			let mut indicator = self.indicator.borrow_mut();
			let now = *indicator.target();
			// On the first frame, and when the options or the width changed.
			if (now.min.x - target.min.x).abs() > 0.5 || (now.max.x - target.max.x).abs() > 0.5 || (now.max.y - target.max.y).abs() > 0.5 {
				indicator.snap_to(target);
			}
			if indicator.is_animating() {
				ctx.request_redraw();
			}
			let at = indicator.value();
			Rect::new(bounds.x() + at.x(), bounds.y() + at.y(), at.width(), at.height())
		};
		canvas.draw(RectShape::new(pill, monet[MonetRole::Primary]).radius(radius).noise(0.15));
		canvas.push_clip(pill);
		self.draw_options(ctx, canvas, &segments, MonetRole::OnPrimary);
		canvas.pop_clip();
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		direction.is_horizontal()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::Key {
				key_name, pressed: true, ..
			} if !ctx.modifiers().blocks_text() => {
				let current = self.tab_id.max(0) as usize;
				let next = match key_name.as_str() {
					"ArrowLeft" => current.saturating_sub(1),
					"ArrowRight" => current + 1,
					"Home" => 0,
					"End" => self.tabs.len().saturating_sub(1),
					_ => return EventResponse::Ignored,
				};
				self.select(next);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let bounds = self.last_bounds.get();
				self.pressed_tab = self.tab_at_x(bounds, position.x);
				if self.pressed_tab.is_some() {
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
				if let Some(pressed) = self.pressed_tab.take() {
					let bounds = self.last_bounds.get();
					if bounds.contains_point(*position) && self.tab_at_x(bounds, position.x) == Some(pressed) {
						self.select(pressed);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::PointerCancel => {
				if self.pressed_tab.take().is_some() {
					ctx.request_redraw();
					EventResponse::Handled
				} else {
					EventResponse::Ignored
				}
			}

			InputEvent::PointerMoved { position } => {
				let bounds = self.last_bounds.get();
				let hovered = self.tab_at_x(bounds, position.x);
				if hovered != self.hovered_tab {
					self.hovered_tab = hovered;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, name: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match name {
			"tabs" => {
				let arr = value.expect_array()?;
				let mut list = Vec::new();
				for item in arr {
					if let Some(s) = item.as_str() {
						list.push(s.to_string());
					}
				}
				self.tabs = list;
			}
			"tab_id" => self.tab_id = value.expect_f32()? as i32,
			"font_size" => self.font_size = value.expect_f32()?,
			"height" => self.height = value.expect_f32()?,
			"expand" => self.expand = value.expect_bool()?,
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		if method_name == "on_changed" {
			self.on_changed = Some(callback);
			true
		} else {
			false
		}
	}
}

impl Choice {
	pub fn builder() -> ChoiceBuilder {
		ChoiceBuilder::new()
	}
}


#[derive(Default)]
pub struct ChoiceBuilder {
	inner: Choice,
}

impl ChoiceBuilder {
	pub fn new() -> Self {
		Self { inner: Choice::default() }
	}

	pub fn tabs<I, S>(mut self, tabs: I) -> Self
	where
		I: IntoIterator<Item = S>,
		S: Into<String>,
	{
		self.inner.tabs = tabs.into_iter().map(Into::into).collect();
		self
	}

	pub fn tab(mut self, tab: impl Into<String>) -> Self {
		self.inner.tabs.push(tab.into());
		self
	}

	/// Another option, with an icon before its label.
	pub fn icon_tab(
		mut self,
		tab: impl Into<String>,
		drawer: impl Fn(&DrawCtx, &mut Canvas2D, Rect<f32>, Color) + Send + 'static,
	) -> Self {
		self.inner.icons.resize_with(self.inner.tabs.len(), || None);
		self.inner.icons.push(Some(Box::new(drawer)));
		self.inner.tabs.push(tab.into());
		self
	}

	pub fn icon_size(mut self, size: f32) -> Self {
		self.inner.icon_size = size;
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.inner.height = height;
		self
	}

	pub fn expand(mut self, expand: bool) -> Self {
		self.inner.expand = expand;
		self
	}

	pub fn tab_id(mut self, tab_id: i32) -> Self {
		self.inner.tab_id = tab_id;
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

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Choice {
		self.inner
	}
}

impl From<ChoiceBuilder> for Choice {
	fn from(builder: ChoiceBuilder) -> Self {
		builder.build()
	}
}


#[cfg(test)]
mod tests {
	use super::*;
	use nimbus_core::UiTree;
	use std::sync::{Arc, Mutex};

	const LABELS: [&str; 3] = ["Off", "A much longer label", "On"];

	/// Where the options are in a widget that is at most this wide.
	fn rects(choice: ChoiceBuilder, most: f32) -> Vec<Rect<f32>> {
		let mut tree = UiTree::new();
		let root = tree.insert_root(crate::Stack::default());
		let id = tree.insert_child(root, choice.build());
		tree.layout_all(Vec2::new(most, 100.0));
		let (bounds, choice) = (tree.bounds(id), tree.get_widget::<Choice>(id).unwrap());
		let rects: Vec<_> = (0..choice.tabs.len()).map(|i| choice.tab_rect(bounds, i).unwrap()).collect();
		assert!(rects.last().unwrap().max.x <= bounds.max.x + 0.5, "it all fits");
		for (i, rect) in rects.iter().enumerate() {
			assert_eq!(choice.tab_at_x(bounds, rect.center().x), Some(i));
		}
		rects
	}

	#[test]
	fn options_are_as_wide_as_their_labels() {
		let rects = rects(Choice::builder().tabs(LABELS), 1000.0);
		assert!(rects[1].width() > rects[0].width() * 2.0);
		assert_eq!(rects[0].height(), 28.0);
	}

	#[test]
	fn options_share_the_whole_width_when_they_expand() {
		let widths = |most: f32| rects(Choice::builder().tabs(LABELS).expand(true).height(44.0), most).iter().map(Rect::width).collect::<Vec<_>>();
		for width in widths(608.0) {
			assert!((width - 200.0).abs() < 0.01);
		}
		// Here a third is too little for the long one, which takes from the others what they do not need.
		let uneven = widths(260.0);
		assert!(uneven[1] > uneven[0] && (uneven.iter().sum::<f32>() - 252.0).abs() < 0.01);
	}

	#[test]
	fn only_labels_that_are_too_long_are_shortened() {
		let (natural, tight) = (rects(Choice::builder().tabs(LABELS), 1000.0), rects(Choice::builder().tabs(LABELS), 120.0));
		assert_eq!(tight[0].width(), natural[0].width());
		assert!((tight[2].width() - natural[2].width()).abs() < 0.01);
		assert!(tight[1].width() < natural[1].width());
		rects(Choice::builder().tabs(LABELS), 10.0);
	}

	#[test]
	fn an_icon_belongs_to_the_option_that_it_came_with() {
		let plain = rects(Choice::builder().tab("Day").tab("Night"), 1000.0);
		let icons = rects(Choice::builder().tab("Day").icon_tab("Night", |_, _, _, _| {}), 1000.0);
		assert_eq!(plain[0], icons[0]);
		assert!((icons[1].width() - plain[1].width() - 24.0).abs() < 0.01);
	}

	#[test]
	fn a_tap_chooses_also_between_two_options() {
		let log = Arc::new(Mutex::new(Vec::new()));
		let chosen = log.clone();
		let mut tree = UiTree::new();
		let on_changed = move |index: i32, label: String| chosen.lock().unwrap().push((index, label));
		let id = tree.insert_root(Choice::builder().tabs(["A", "B"]).expand(true).on_changed(on_changed).build());
		tree.layout_all(Vec2::new(204.0, 44.0));
		tree.get_widget::<Choice>(id).unwrap().last_bounds.set(Rect::new(0.0, 0.0, 204.0, 44.0));
		for x in [150.0, 101.0, 103.0] {
			for state in [ButtonState::Pressed, ButtonState::Released] {
				tree.dispatch_pointer_button(MouseButton::Left, state, Vec2::new(x, 20.0));
			}
		}
		assert_eq!(*log.lock().unwrap(), [(1, "B".into()), (0, "A".into()), (1, "B".into())]);
	}
}
