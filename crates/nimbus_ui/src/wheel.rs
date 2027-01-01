// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Wheels that are turned to a value, for [`WheelPicker`](crate::WheelPicker), [`TimePicker`](crate::TimePicker) and
//! [`DurationPicker`](crate::DurationPicker).

use std::time::Duration;

use nimbus_core::{
	Animated, BoxConstraints, ButtonState, Direction, DrawCtx, EventCtx, EventResponse, Haptic, InputEvent, Instant, MouseButton, Spring, fling_distance,
};
use nimbus_math::{Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


/// Brings a wheel to rest, without swinging.
const STOP_SPRING: Spring = Spring { mass: 1.0, stiffness: 170.0, damping: 26.0 };
/// Points per second. A faster finger would spin past everything.
const MAX_SPEED: f32 = 3000.0;
/// Beside what is in a column.
const PADDING: f32 = 18.0;
const UNIT_GAP: f32 = 6.0;
/// A mouse has to move this far before it turns a wheel instead of clicking on it.
const DRAG_START: f32 = 4.0;
/// How much a touchpad scrolls for one step. One notch of a mouse wheel is more.
const SCROLL_STEP: f32 = 24.0;
/// Digits that come within this time are one number.
const TYPE_TIME: Duration = Duration::from_millis(1200);


pub(crate) struct Wheel {
	pub labels: Vec<String>,
	/// After the last one comes the first one again.
	pub wraps: bool,
	/// In labels. Of a wheel that wraps it may be anything.
	position: Animated<f32>,
}

impl Wheel {
	pub fn new(labels: impl IntoIterator<Item = String>, wraps: bool) -> Self {
		Self {
			labels: labels.into_iter().collect(),
			wraps,
			position: Animated::new(0.0),
		}
	}

	fn count(&self) -> f32 {
		self.labels.len().max(1) as f32
	}

	/// The label that is chosen, or will be when the wheel comes to rest.
	pub fn index(&self) -> usize {
		self.position.target().round().rem_euclid(self.count()) as usize
	}

	fn limit(&self, position: f32) -> f32 {
		if self.wraps { position } else { position.clamp(0.0, self.count() - 1.0) }
	}

	pub fn set(&mut self, index: usize, animate: bool) {
		let (index, from) = (index.min(self.labels.len().saturating_sub(1)) as f32, self.position.target().round());
		let mut way = index - from;
		if self.wraps {
			way = way.rem_euclid(self.count());
			if way > self.count() * 0.5 {
				way -= self.count();
			}
		}
		if animate {
			self.turn_to(from + way, 0.0);
		} else {
			self.position.snap_to(index);
		}
	}

	pub fn step(&mut self, by: f32) {
		self.turn_to(self.position.target().round() + by, 0.0);
	}

	/// `speed` is in labels per second.
	fn turn_to(&mut self, position: f32, speed: f32) {
		let position = self.limit(position);
		if position != *self.position.target() || speed != 0.0 {
			self.position.set_target_spring_from(position, STOP_SPRING, speed);
		}
	}

	fn drag(&mut self, by: f32) {
		self.position.snap_to(self.limit(self.position.value() - by));
	}

	/// Comes to rest on a label, as far away as a finger with this speed would throw it.
	fn settle(&mut self, speed: f32, row_height: f32) {
		let speed = speed.clamp(-MAX_SPEED, MAX_SPEED);
		let to = (self.position.value() - fling_distance(speed) / row_height).round();
		self.turn_to(to, -speed / row_height);
	}
}


/// One wheel with what is written beside it.
pub(crate) struct Column {
	pub wheel: Wheel,
	/// After the chosen label, such as "min".
	pub unit: String,
	/// Before this column, such as the colon of a time.
	pub separator: &'static str,
}

impl Column {
	pub fn new(wheel: Wheel) -> Self {
		Self { wheel, unit: String::new(), separator: "" }
	}
}

struct Press {
	column: usize,
	last: Vec2<f32>,
	moved: f32,
	/// It stopped a wheel that was turning, which is all it was for.
	has_stopped: bool,
}

/// Wheels beside each other, with everything that a finger, a mouse and keys do to them.
pub(crate) struct Wheels {
	pub columns: Vec<Column>,
	pub font: Option<FontId>,
	pub font_size: f32,
	/// How many labels show at once.
	pub rows: usize,
	/// The one that keys turn.
	active: usize,
	press: Option<Press>,
	/// The column that a finger turns, until it is lifted.
	touched: Option<usize>,
	scrolled: f32,
	typed: Option<(String, Instant)>,
}

impl Wheels {
	pub fn new(font_size: f32) -> Self {
		Self {
			columns: Vec::new(),
			font: None,
			font_size,
			rows: 5,
			active: 0,
			press: None,
			touched: None,
			scrolled: 0.0,
			typed: None,
		}
	}

	pub fn row_height(&self) -> f32 {
		(self.font_size * 1.75).ceil()
	}

	fn unit_font(&self) -> Font<'static> {
		Font::of(self.font, self.font_size * 0.6)
	}

	pub fn index(&self, column: usize) -> usize {
		self.columns.get(column).map_or(0, |column| column.wheel.index())
	}

	fn indices(&self) -> Vec<usize> {
		self.columns.iter().map(|column| column.wheel.index()).collect()
	}

	/// The left edge and the width of each column, which are together in the middle of `bounds`.
	fn places(&self, bounds: Rect<f32>) -> Vec<(f32, f32)> {
		let font = Font::of(self.font, self.font_size);
		let widths = self.columns.iter().map(|column| {
			let label = column.wheel.labels.iter().map(|label| font.measure_text(label).0).fold(0.0, f32::max);
			let unit = if column.unit.is_empty() { 0.0 } else { self.unit_font().measure_text(&column.unit).0 + UNIT_GAP };
			(label + unit + PADDING * 2.0).ceil()
		});
		let widths: Vec<f32> = widths.collect();
		let mut x = bounds.x() + (bounds.width() - widths.iter().sum::<f32>()) * 0.5;
		widths
			.into_iter()
			.map(|width| {
				x += width;
				(x - width, width)
			})
			.collect()
	}

	pub fn layout(&self, constraints: BoxConstraints) -> Vec2<f32> {
		let width = self.places(Rect::ZERO).iter().map(|(_, width)| width).sum();
		constraints.constrain(Vec2::new(width, self.row_height() * self.rows.max(1) as f32))
	}

	fn column_at(&self, bounds: Rect<f32>, x: f32) -> usize {
		let places = self.places(bounds);
		places.iter().position(|(start, width)| x < start + width).unwrap_or(places.len().saturating_sub(1))
	}

	pub fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (bounds, monet, row) = (ctx.bounds, &ctx.theme.monet, self.row_height());
		let band = Rect::new(bounds.x(), bounds.center().y - row * 0.5, bounds.width(), row);
		canvas.draw(RectShape::new(band, monet[MonetRole::SurfaceContainerHighest]).radius(ctx.theme.radius.medium.min(row * 0.5)));

		let (chosen, other) = (monet[MonetRole::OnSurface], monet[MonetRole::OnSurfaceVariant]);
		let font = Font::of(self.font, self.font_size);
		canvas.push_clip(bounds);
		for (i, (column, (x, width))) in self.columns.iter().zip(self.places(bounds)).enumerate() {
			let has_focus = ctx.focused && ctx.focus_visible && i == self.active;
			let chosen = if has_focus { monet[MonetRole::Primary] } else { chosen };
			let unit_width = if column.unit.is_empty() {
				0.0
			} else {
				let font = self.unit_font();
				let (unit_width, height) = font.measure_text(&column.unit);
				// On the line that the label stands on.
				let y = band.center().y + self.font_size * 0.36 - height * 0.5 - font.size() * 0.36;
				canvas.draw(TextShape::new(&column.unit, font, font.size(), Vec2::new(x + width - PADDING - unit_width, y), other));
				unit_width + UNIT_GAP
			};
			if !column.separator.is_empty() {
				let (width, height) = font.measure_text(column.separator);
				let at = Vec2::new(x - width * 0.5, band.center().y - height * 0.5);
				canvas.draw(TextShape::new(column.separator, font, self.font_size, at, monet[MonetRole::OnSurface]));
			}

			let wheel = &column.wheel;
			if wheel.labels.is_empty() {
				continue;
			}
			if wheel.position.is_animating() {
				ctx.request_redraw();
			}
			let at = wheel.position.value();
			let reach = self.rows as f32 * 0.5;
			for step in (at - reach).floor() as i32..=(at + reach).ceil() as i32 {
				if !wheel.wraps && !(0..wheel.labels.len() as i32).contains(&step) {
					continue;
				}
				let label = &wheel.labels[step.rem_euclid(wheel.labels.len() as i32) as usize];
				let distance = step as f32 - at;
				let mut color = chosen.lerp(&other, distance.abs().min(1.0));
				color.a *= (1.0 - (distance.abs() / (reach + 0.5)).powi(2)).clamp(0.0, 1.0);
				let (label_width, height) = font.measure_text(label);
				let at = Vec2::new(x + (width - unit_width - label_width) * 0.5, band.center().y + distance * row - height * 0.5);
				canvas.draw(TextShape::new(label, font, self.font_size, at, color));
			}
		}
		canvas.pop_clip();
	}

	/// Also tells whether another label is chosen now.
	pub fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> (EventResponse, bool) {
		let before = self.indices();
		let response = self.react(ctx, event);
		let has_changed = before != self.indices();
		if has_changed && ctx.is_touch() {
			ctx.vibrate(Haptic::Tick);
		}
		if response == EventResponse::Handled {
			ctx.request_redraw();
		}
		(response, has_changed)
	}

	fn react(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		if self.columns.is_empty() {
			return EventResponse::Ignored;
		}
		let (bounds, row) = (ctx.bounds(), self.row_height());
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let column = self.column_at(bounds, position.x);
				(self.active, self.typed) = (column, None);
				let wheel = &mut self.columns[column].wheel;
				let has_stopped = wheel.position.is_animating();
				wheel.drag(0.0);
				self.press = Some(Press { column, last: *position, moved: 0.0, has_stopped });
			}
			// A finger that moves scrolls instead.
			InputEvent::PointerMoved { position } if self.press.is_some() && !ctx.is_touch() => {
				let Some(press) = &mut self.press else { return EventResponse::Ignored };
				let way = position.y - press.last.y;
				press.moved += way.abs();
				press.last = *position;
				if press.moved > DRAG_START {
					self.columns[press.column].wheel.drag(way / row);
				}
			}
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				position,
			} => {
				let Some(press) = self.press.take() else { return EventResponse::Ignored };
				let wheel = &mut self.columns[press.column].wheel;
				wheel.settle(0.0, row);
				if press.moved <= DRAG_START && !press.has_stopped && bounds.contains_point(*position) {
					wheel.step(((position.y - bounds.center().y) / row).round());
				}
			}
			InputEvent::PointerCancel => {
				let Some(press) = self.press.take() else { return EventResponse::Ignored };
				if self.touched.is_none() {
					self.columns[press.column].wheel.settle(0.0, row);
				}
			}
			InputEvent::TouchScroll { delta } => {
				let column = match (self.touched, &self.press) {
					(Some(column), _) => column,
					(None, Some(press)) if delta.y.abs() > delta.x.abs() => press.column,
					_ => return EventResponse::Ignored,
				};
				self.touched = Some(column);
				self.columns[column].wheel.drag(delta.y / row);
			}
			InputEvent::TouchScrollEnd => {
				let Some(column) = self.touched.take() else { return EventResponse::Ignored };
				self.columns[column].wheel.settle(0.0, row);
			}
			InputEvent::PointerScroll { delta } => match ctx.fling_velocity() {
				// Where it stops is clear at once. The rest of the fling changes nothing.
				Some(velocity) => {
					self.columns[self.active].wheel.settle(velocity.y, row);
					return EventResponse::Ignored;
				}
				None => {
					self.scrolled += delta.y;
					if self.scrolled.abs() >= SCROLL_STEP {
						self.columns[self.active].wheel.step(-self.scrolled.signum());
						self.scrolled = 0.0;
					}
				}
			},
			InputEvent::Key {
				key_name, pressed: true, text,
			} if !ctx.modifiers().blocks_text() => return self.press_key(key_name, text.as_deref()),
			_ => return EventResponse::Ignored,
		}
		EventResponse::Handled
	}

	fn press_key(&mut self, key: &str, text: Option<&str>) -> EventResponse {
		if let Some(digit) = text.filter(|text| text.len() == 1 && text.as_bytes()[0].is_ascii_digit()) {
			return self.type_digit(digit);
		}
		self.typed = None;
		let wheel = &mut self.columns[self.active].wheel;
		match key {
			"ArrowUp" => wheel.step(-1.0),
			"ArrowDown" => wheel.step(1.0),
			"PageUp" => wheel.step(-(self.rows as f32)),
			"PageDown" => wheel.step(self.rows as f32),
			"Home" => wheel.set(0, true),
			"End" => wheel.set(usize::MAX, true),
			"ArrowLeft" if self.active > 0 => self.active -= 1,
			"ArrowRight" if self.active + 1 < self.columns.len() => self.active += 1,
			_ => return EventResponse::Ignored,
		}
		EventResponse::Handled
	}

	/// Turns to the number that is typed, and goes on with the next column when no other digit fits.
	fn type_digit(&mut self, digit: &str) -> EventResponse {
		let wheel = &mut self.columns[self.active].wheel;
		let before = self.typed.take().filter(|(_, at)| at.elapsed() < TYPE_TIME).map_or(String::new(), |(typed, _)| typed);
		let number = |label: &String| label.parse::<u32>().ok();
		let find = |typed: &str| {
			let typed = typed.parse().ok();
			wheel.labels.iter().position(|label| number(label).is_some() && number(label) == typed)
		};
		let longer = format!("{before}{digit}");
		let (typed, index) = match find(&longer) {
			Some(index) => (longer, Some(index)),
			None => (digit.to_string(), find(digit)),
		};
		let Some(index) = index.or_else(|| (digit == "0").then_some(wheel.index())) else { return EventResponse::Ignored };
		wheel.set(index, true);
		let longest = wheel.labels.iter().map(String::len).max().unwrap_or(0);
		if typed.len() >= longest && self.active + 1 < self.columns.len() {
			self.active += 1;
		} else {
			self.typed = Some((typed, Instant::now()));
		}
		EventResponse::Handled
	}

	pub fn owns_arrow(&self, direction: Direction) -> bool {
		match direction {
			Direction::Left => self.active > 0,
			Direction::Right => self.active + 1 < self.columns.len(),
			Direction::Up | Direction::Down => true,
		}
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	fn wheel(count: usize, wraps: bool) -> Wheel {
		Wheel::new((0..count).map(|i| i.to_string()), wraps)
	}

	#[test]
	fn a_wheel_that_wraps_takes_the_short_way() {
		let mut wheel = wheel(60, true);
		wheel.set(58, false);
		wheel.set(1, true);
		assert_eq!((*wheel.position.target(), wheel.index()), (61.0, 1));
		wheel.set(58, true);
		assert_eq!((*wheel.position.target(), wheel.index()), (58.0, 58));
		wheel.step(3.0);
		assert_eq!(wheel.index(), 1);
	}

	#[test]
	fn one_that_does_not_wrap_stops_at_its_ends() {
		let mut wheel = wheel(3, false);
		wheel.step(-1.0);
		assert_eq!(wheel.index(), 0);
		wheel.drag(-9.0);
		assert_eq!(wheel.index(), 2);
		wheel.settle(-3000.0, 40.0);
		assert_eq!(wheel.index(), 2);
	}

	#[test]
	fn a_faster_finger_throws_it_further_and_it_always_rests_on_a_label() {
		let thrown = |speed: f32| {
			let mut wheel = wheel(1000, true);
			wheel.drag(-0.4);
			wheel.settle(speed, 40.0);
			assert_eq!(wheel.position.target().fract(), 0.0);
			wheel.index()
		};
		assert_eq!(thrown(0.0), 0);
		assert!(thrown(-600.0) > 0 && thrown(-2000.0) > thrown(-600.0));
		assert_eq!(thrown(-9000.0), thrown(-3000.0));
	}
}
