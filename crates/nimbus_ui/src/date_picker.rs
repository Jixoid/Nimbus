// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{
	BoxConstraints, Direction, DrawCtx, EventCtx, EventResponse, InputEvent, IntoMethod, LayoutCtx, MethodCallback, PropertyCtx, PropertyError,
	PropertyValue, Role, Semantics, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, CurveShape, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;


const ROWS: usize = 6;
const MONTHS: [&str; 12] =
	["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Days since the first of January 1970 in the Gregorian calendar.
fn day_number(year: i32, month: u32, day: u32) -> i64 {
	let (year, month) = (i64::from(year) - i64::from(month <= 2), i64::from(month));
	let era = year.div_euclid(400);
	let year_of_era = year.rem_euclid(400);
	let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
	era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

fn days_in(year: i32, month: u32) -> u32 {
	match month {
		2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
		2 => 28,
		4 | 6 | 9 | 11 => 30,
		_ => 31,
	}
}

fn month_after(year: i32, month: u32, by: i32) -> (i32, u32) {
	let months = year * 12 + month as i32 - 1 + by;
	(months.div_euclid(12), months.rem_euclid(12) as u32 + 1)
}

/// The days of a month, one of which is chosen.
pub struct DatePicker {
	/// The year, the month from 1 to 12, and the day.
	date: (i32, u32, u32),
	/// The month that shows.
	shown: (i32, u32),
	/// Gets a ring. The application knows in which time zone it is.
	pub today: Option<(i32, u32, u32)>,
	/// 0 is Monday and 6 is Sunday.
	pub first_day: usize,
	pub months: [String; 12],
	/// From Monday on.
	pub weekdays: [String; 7],
	pub font: Option<FontId>,
	pub font_size: f32,
	pub on_changed: Option<MethodCallback>,
}

impl Default for DatePicker {
	fn default() -> Self {
		Self {
			date: (2000, 1, 1),
			shown: (2000, 1),
			today: None,
			first_day: 0,
			months: MONTHS.map(String::from),
			weekdays: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map(String::from),
			font: None,
			font_size: 14.0,
			on_changed: None,
		}
	}
}

impl DatePicker {
	pub fn builder() -> DatePickerBuilder {
		DatePickerBuilder::default()
	}

	pub fn date(&self) -> (i32, u32, u32) {
		self.date
	}

	/// Also shows its month. A day that the month does not have becomes its last one.
	pub fn set_date(&mut self, year: i32, month: u32, day: u32) {
		let month = month.clamp(1, 12);
		self.date = (year, month, day.clamp(1, days_in(year, month)));
		self.shown = (year, month);
	}

	/// The place of the first day of the month in its week.
	fn offset(&self) -> usize {
		// The day 0 was a Thursday.
		let weekday = (day_number(self.shown.0, self.shown.1, 1) + 3).rem_euclid(7) as usize;
		(weekday + 7 - self.first_day) % 7
	}

	/// The title, the names of the days and the weeks are equally high.
	fn cell(&self, bounds: Rect<f32>, row: usize, column: usize) -> Rect<f32> {
		let (width, height) = (bounds.width() / 7.0, bounds.height() / (ROWS + 2) as f32);
		Rect::new(bounds.x() + width * column as f32, bounds.y() + height * row as f32, width, height)
	}

	fn day_at(&self, row: usize, column: usize) -> Option<u32> {
		let day = ((row.checked_sub(2)? * 7 + column + 1).checked_sub(self.offset()))? as u32;
		(1..=days_in(self.shown.0, self.shown.1)).contains(&day).then_some(day)
	}

	fn choose(&mut self, year: i32, month: u32, day: u32) {
		self.set_date(year, month, day);
		if let Some(callback) = &self.on_changed {
			callback.call3(self.date.0, self.date.1, self.date.2);
		}
	}

	fn move_by(&mut self, days: i64) {
		let (mut year, mut month, day) = self.date;
		let mut day = i64::from(day) + days;
		while day < 1 {
			(year, month) = month_after(year, month, -1);
			day += i64::from(days_in(year, month));
		}
		while day > i64::from(days_in(year, month)) {
			day -= i64::from(days_in(year, month));
			(year, month) = month_after(year, month, 1);
		}
		self.choose(year, month, day as u32);
	}
}

impl Widget for DatePicker {
	fn semantics(&self) -> Option<Semantics> {
		let (year, month, day) = self.date;
		Some(Semantics::new(Role::SpinBox, "").value(format!("{day} {} {year}", self.months[month as usize - 1])))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let width = constraints.max_width.min(336.0);
		constraints.constrain(Vec2::new(width, (width / 7.0).min(44.0) * (ROWS + 2) as f32))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		let (monet, bounds) = (&ctx.theme.monet, ctx.bounds);
		let (main, faint) = (monet[MonetRole::OnSurface], monet[MonetRole::OnSurfaceVariant]);
		let write = |canvas: &mut Canvas2D, text: &str, size: f32, center: Vec2<f32>, color: Color| {
			let font = Font::of(self.font, size);
			let (width, height) = font.measure_text(text);
			canvas.draw(TextShape::new(text, font, size, center - Vec2::new(width, height) * 0.5, color));
		};
		let title = format!("{} {}", self.months[self.shown.1 as usize - 1], self.shown.0);
		write(canvas, &title, self.font_size * 1.15, self.cell(bounds, 0, 3).center(), main);
		for (column, way) in [(0, 1.0), (6, -1.0)] {
			let (at, size) = (self.cell(bounds, 0, column).center(), 5.0);
			for y in [-size, size] {
				canvas.draw(CurveShape::line(at + Vec2::new(size * 0.5 * way, y), at - Vec2::new(size * 0.5 * way, 0.0), 2.0, main));
			}
		}
		for column in 0..7 {
			write(canvas, &self.weekdays[(self.first_day + column) % 7], self.font_size * 0.86, self.cell(bounds, 1, column).center(), faint);
		}
		for (row, column) in (2..ROWS + 2).flat_map(|row| (0..7).map(move |column| (row, column))) {
			let Some(day) = self.day_at(row, column) else { continue };
			let cell = self.cell(bounds, row, column);
			let radius = cell.width().min(cell.height()) * 0.5 - 2.0;
			let circle = Rect::new(cell.center().x - radius, cell.center().y - radius, radius * 2.0, radius * 2.0);
			let date = (self.shown.0, self.shown.1, day);
			let color = if date == self.date {
				canvas.draw(RectShape::new(circle, monet[MonetRole::Primary]).radius(radius));
				monet[MonetRole::OnPrimary]
			} else if Some(date) == self.today {
				canvas.draw(RectShape::new(circle, Color::TRANSPARENT).radius(radius).border(monet[MonetRole::Primary], 1.5));
				monet[MonetRole::Primary]
			} else {
				main
			};
			write(canvas, &day.to_string(), self.font_size, cell.center(), color);
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn owns_arrow(&self, _direction: Direction) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		match event {
			InputEvent::Click { position } => {
				let bounds = ctx.bounds();
				let part = |at: f32, start: f32, size: f32, count: usize| (((at - start) / size * count as f32).max(0.0) as usize).min(count - 1);
				let column = part(position.x, bounds.x(), bounds.width(), 7);
				let row = part(position.y, bounds.y(), bounds.height(), ROWS + 2);
				match (row, column) {
					(0, 0) => self.shown = month_after(self.shown.0, self.shown.1, -1),
					(0, 6) => self.shown = month_after(self.shown.0, self.shown.1, 1),
					_ => match self.day_at(row, column) {
						Some(day) => self.choose(self.shown.0, self.shown.1, day),
						None => return EventResponse::Ignored,
					},
				}
			}
			InputEvent::Key {
				key_name, pressed: true, ..
			} => match key_name.as_str() {
				"ArrowLeft" => self.move_by(-1),
				"ArrowRight" => self.move_by(1),
				"ArrowUp" => self.move_by(-7),
				"ArrowDown" => self.move_by(7),
				"PageUp" | "PageDown" => {
					let (year, month) = month_after(self.date.0, self.date.1, if key_name == "PageUp" { -1 } else { 1 });
					self.choose(year, month, self.date.2);
				}
				_ => return EventResponse::Ignored,
			},
			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		let (year, month, day) = self.date;
		match key {
			"year" => self.set_date(value.expect_f32()? as i32, month, day),
			"month" => self.set_date(year, value.expect_f32()? as u32, day),
			"day" => self.set_date(year, month, value.expect_f32()? as u32),
			"first_day" => self.first_day = value.expect_f32()?.max(0.0) as usize % 7,
			"font_size" => self.font_size = value.expect_f32()?,
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		name == "on_changed"
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let is_known = self.is_method(method_name);
		if is_known {
			self.on_changed = Some(callback);
		}
		is_known
	}
}


#[derive(Default)]
pub struct DatePickerBuilder {
	inner: DatePicker,
}

impl DatePickerBuilder {
	/// The month is from 1 to 12.
	pub fn date(mut self, year: i32, month: u32, day: u32) -> Self {
		self.inner.set_date(year, month, day);
		self
	}

	pub fn today(mut self, year: i32, month: u32, day: u32) -> Self {
		self.inner.today = Some((year, month, day));
		self
	}

	/// 0 is Monday and 6 is Sunday.
	pub fn first_day(mut self, day: usize) -> Self {
		self.inner.first_day = day % 7;
		self
	}

	pub fn months(mut self, names: [impl Into<String>; 12]) -> Self {
		self.inner.months = names.map(Into::into);
		self
	}

	/// From Monday on.
	pub fn weekdays(mut self, names: [impl Into<String>; 7]) -> Self {
		self.inner.weekdays = names.map(Into::into);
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

	/// Gets the year, the month and the day.
	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> DatePicker {
		self.inner
	}
}


#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_day_is_under_its_weekday() {
		assert_eq!([day_number(1970, 1, 1), day_number(2000, 3, 1), day_number(1969, 12, 31)], [0, 11_017, -1]);
		// The first of January 2027 is a Friday, the one of August 2027 a Sunday.
		for (month, first_day, expected) in [(1, 0, 4), (1, 6, 5), (8, 0, 6), (8, 6, 0)] {
			let picker = DatePicker::builder().first_day(first_day).date(2027, month, 1).build();
			assert_eq!(picker.offset(), expected);
			assert_eq!(picker.day_at(2, expected), Some(1));
			assert_eq!((0..ROWS * 7).filter(|i| picker.day_at(2 + i / 7, i % 7).is_some()).count(), 31, "all of them are there");
		}
	}

	#[test]
	fn keys_go_over_the_ends_of_months() {
		let mut picker = DatePicker::builder().date(2028, 2, 31).build();
		assert_eq!(picker.date(), (2028, 2, 29));
		picker.move_by(1);
		assert_eq!(picker.date(), (2028, 3, 1));
		picker.move_by(-70);
		assert_eq!(picker.date(), (2027, 12, 22));
		assert_eq!(month_after(2027, 1, -1), (2026, 12));
	}
}
