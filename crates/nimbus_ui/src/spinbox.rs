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
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, TextSelection, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::text_editor::{LineStyle, TextEdit, TextEditor};


const STEPPER_WIDTH: f32 = 28.0;
const TEXT_PADDING: f32 = 10.0;
const SCRUB_THRESHOLD_PX: f32 = 4.0;

fn scrub_step_delta(rel_x: f32, widget_width: f32, finite_range_steps: Option<f64>) -> f64 {
	let abs_dx = (rel_x as f64).abs();
	if abs_dx <= f64::EPSILON {
		return 0.0;
	}

	let base_steps = 0.16 * abs_dx.powf(1.55);
	let range_boost = match finite_range_steps {
		Some(total_steps) if total_steps > 100.0 && widget_width > 1.0 => (total_steps / (widget_width as f64 * 1.5)).clamp(1.0, 25.0),
		_ => 1.0,
	};

	(base_steps * range_boost).copysign(rel_x as f64)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum StepperPart {
	None,
	Up,
	Down,
}

fn draw_arrow_icon(canvas: &mut Canvas2D, center: Vec2<f32>, size: f32, up: bool, thickness: f32, color: Color) {
	let half_h = size * 0.5;
	let tip_y = if up { -half_h } else { half_h };
	let base_y = if up { half_h } else { -half_h };
	let steps = (size / 0.35).ceil().max(10.0) as usize;
	let r = thickness * 0.5;

	for i in 0..=steps {
		let t = i as f32 / steps as f32;
		let lx = -size * (1.0 - t);
		let rx = size * (1.0 - t);
		let y = base_y + (tip_y - base_y) * t;

		canvas.draw(RectShape::new(Rect::new(center.x + lx - r, center.y + y - r, thickness, thickness), color).radius(r));
		if i < steps {
			canvas.draw(RectShape::new(Rect::new(center.x + rx - r, center.y + y - r, thickness, thickness), color).radius(r));
		}
	}
}

fn box_bounds_for(bounds: Rect<f32>, has_title: bool) -> Rect<f32> {
	if has_title {
		Rect::new(bounds.x(), bounds.y() + 5.0, bounds.width(), (bounds.height() - 5.0).max(0.0))
	} else {
		bounds
	}
}

/// Left of the stepper buttons.
fn text_area_for(box_bounds: Rect<f32>) -> Rect<f32> {
	let width = stepper_rects(box_bounds).0.x() - box_bounds.x() - TEXT_PADDING * 2.0;
	Rect::new(box_bounds.x() + TEXT_PADDING, box_bounds.y(), width.max(0.0), box_bounds.height())
}

fn stepper_rects(box_bounds: Rect<f32>) -> (Rect<f32>, Rect<f32>) {
	let w = STEPPER_WIDTH.min(box_bounds.width() * 0.4);
	let x = box_bounds.max.x - w;
	let half_h = box_bounds.height() * 0.5;
	let up = Rect::new(x, box_bounds.y(), w, half_h);
	let down = Rect::new(x, box_bounds.y() + half_h, w, (box_bounds.height() - half_h).max(0.0));
	(up, down)
}

fn hit_stepper(box_bounds: Rect<f32>, pos: Vec2<f32>) -> StepperPart {
	let (up, down) = stepper_rects(box_bounds);
	if up.contains_point(pos) {
		StepperPart::Up
	} else if down.contains_point(pos) {
		StepperPart::Down
	} else {
		StepperPart::None
	}
}

#[allow(clippy::too_many_arguments)]
fn draw_spinbox_chrome(
	ctx: &DrawCtx,
	canvas: &mut Canvas2D,
	title: &str,
	display_text: &str,
	editor: Option<&TextEditor>,
	scroll_x: &Cell<f32>,
	style: LineStyle,
	corner_radius: Option<f32>,
	hovered_part: StepperPart,
	pressed_part: StepperPart,
) {
	let monet = &ctx.theme.monet;
	let bounds = ctx.bounds;
	let has_title = !title.is_empty();
	let box_bounds = box_bounds_for(bounds, has_title);

	let border_color = if ctx.focused || ctx.hovered {
		monet[MonetRole::Primary]
	} else {
		monet[MonetRole::PrimaryOutline]
	};

	let (up_rect, down_rect) = stepper_rects(box_bounds);

	// Outer border
	let stroke_w = ctx.theme.stroke.thick;
	let resolved_radius = corner_radius.unwrap_or(ctx.theme.radius.small);
	canvas.draw(
		RectShape::new(box_bounds, Color::TRANSPARENT)
			.border(border_color, stroke_w)
			.radius(resolved_radius),
	);

	// Minimalist Qt-style stepper arrow icons (color-only hover & press feedback)
	let up_icon_col = if pressed_part == StepperPart::Up {
		monet[MonetRole::Primary]
	} else if hovered_part == StepperPart::Up {
		monet[MonetRole::OnSurface]
	} else {
		monet[MonetRole::OnSurfaceVariant]
	};
	let down_icon_col = if pressed_part == StepperPart::Down {
		monet[MonetRole::Primary]
	} else if hovered_part == StepperPart::Down {
		monet[MonetRole::OnSurface]
	} else {
		monet[MonetRole::OnSurfaceVariant]
	};
	let up_center = Vec2::new(up_rect.center().x, up_rect.center().y + 3.0);
	let down_center = Vec2::new(down_rect.center().x, down_rect.center().y - 3.0);
	draw_arrow_icon(canvas, up_center, 3.6, true, 1.35, up_icon_col);
	draw_arrow_icon(canvas, down_center, 3.6, false, 1.35, down_icon_col);


	// Optional floating title notch (matches Edit)
	if has_title {
		let (title_w, _) = Font::of(style.font, 12.0).measure_text(title);
		let notch_rect = Rect::new(box_bounds.x() + 10.0, box_bounds.y() - 1.0, title_w + 8.0, 3.0);
		canvas.draw(RectShape::new(notch_rect, monet[MonetRole::SurfaceContainer]));

		let title_font = Font::of(style.font, 12.0);
		let title_color = if ctx.focused {
			monet[MonetRole::Primary]
		} else {
			monet[MonetRole::OnSurface]
		};
		canvas.draw(TextShape::new(
			title,
			title_font,
			12.0,
			Vec2::new(box_bounds.x() + 14.0, bounds.y() - 2.0),
			title_color,
		));
	}

	let view_clip = text_area_for(box_bounds);

	match editor {
		Some(editor) => editor.draw_line(ctx, canvas, view_clip, &style, scroll_x),
		None => {
			scroll_x.set(0.0);
			let (_, height) = Font::of(style.font, style.font_size).measure_text(display_text);
			let position = Vec2::new(view_clip.x(), view_clip.center().y - height * 0.5);
			canvas.push_clip(view_clip);
			canvas.draw(TextShape::new(
				display_text,
				style.font(),
				style.font_size,
				position,
				monet[MonetRole::OnSurface],
			));
			canvas.pop_clip();
		}
	}
}


// SpinBox (int)

pub struct SpinBox {
	pub value: i64,
	pub min: i64,
	pub max: i64,
	pub step: i64,
	pub title: String,
	pub prefix: String,
	pub suffix: String,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub corner_radius: Option<f32>,
	pub on_changed: Option<MethodCallback>,
	pub on_submit: Option<MethodCallback>,

	editor: TextEditor,
	scroll_x: Cell<f32>,
	last_bounds: Cell<Rect<f32>>,
	hovered_part: StepperPart,
	pressed_part: StepperPart,
	is_dragging_text: bool,
	scrub_candidate: bool,
	scrub_active: bool,
	scrub_origin_x: f32,
	scrub_last_x: f32,
	scrub_accum: f64,
	focused: bool,
	editing: bool,
	dirty: bool,
	/// The value that Escape goes back to.
	value_before: i64,
}

impl Default for SpinBox {
	fn default() -> Self {
		Self {
			value: 0,
			min: i64::MIN,
			max: i64::MAX,
			step: 1,
			title: String::new(),
			prefix: String::new(),
			suffix: String::new(),
			font: None,
			font_size: 15.0,
			corner_radius: None,
			on_changed: None,
			on_submit: None,
			editor: TextEditor::default(),
			scroll_x: Cell::new(0.0),
			last_bounds: Cell::new(Rect::ZERO),
			hovered_part: StepperPart::None,
			pressed_part: StepperPart::None,
			is_dragging_text: false,
			scrub_candidate: false,
			scrub_active: false,
			scrub_origin_x: 0.0,
			scrub_last_x: 0.0,
			scrub_accum: 0.0,
			focused: false,
			editing: false,
			dirty: false,
			value_before: 0,
		}
	}
}

impl SpinBox {
	pub fn new(value: i64) -> Self {
		let mut s = Self::default();
		s.set_value(value);
		s
	}

	pub fn builder() -> SpinBoxBuilder {
		SpinBoxBuilder::new()
	}

	pub fn set_value(&mut self, value: i64) {
		let clamped = value.clamp(self.min, self.max);
		self.value = clamped;
		self.show_value();
		self.dirty = false;
	}

	fn display_text(&self) -> String {
		if self.focused && self.editing {
			self.editor.text().to_string()
		} else {
			format!("{}{}{}", self.prefix, self.value, self.suffix)
		}
	}

	fn style(&self) -> LineStyle {
		LineStyle {
			font: self.font,
			font_size: self.font_size,
			mask: None,
		}
	}

	fn text_area(&self) -> Rect<f32> {
		text_area_for(box_bounds_for(self.last_bounds.get(), !self.title.is_empty()))
	}

	fn position_at(&self, x: f32) -> usize {
		self.editor.position_at(x, self.text_area(), &self.style(), self.scroll_x.get())
	}

	fn show_value(&mut self) {
		self.editor = TextEditor::new(self.value.to_string());
	}

	fn begin_edit(&mut self) {
		self.editing = true;
		self.value_before = self.value;
		self.show_value();
		self.editor.select_all();
	}

	fn cancel_edit(&mut self) {
		self.editing = false;
		self.dirty = false;
		if self.value != self.value_before {
			self.value = self.value_before;
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
		}
		self.show_value();
	}

	fn apply_step(&mut self, delta_steps: i64) -> bool {
		let step = self.step.max(1);
		let next = self
			.value
			.saturating_add(step.saturating_mul(delta_steps))
			.clamp(self.min, self.max);
		if next != self.value {
			self.value = next;
			self.show_value();
			self.dirty = true;
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
			true
		} else {
			false
		}
	}

	fn commit_buffer(&mut self, fire_submit: bool) {
		let trimmed = self.editor.text().trim();
		if let Ok(parsed) = trimmed.parse::<i64>() {
			let clamped = parsed.clamp(self.min, self.max);
			let changed = clamped != self.value;
			self.value = clamped;
			self.show_value();
			if changed && let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
		} else {
			self.show_value();
		}

		if fire_submit {
			self.dirty = false;
			if let Some(cb) = &mut self.on_submit {
				cb.call1(self.value);
			}
		}
	}

	fn sync_live_parse(&mut self) {
		if let Ok(parsed) = self.editor.text().trim().parse::<i64>() {
			let clamped = parsed.clamp(self.min, self.max);
			if clamped != self.value {
				self.value = clamped;
				if let Some(cb) = &mut self.on_changed {
					cb.call1(self.value);
				}
			}
		}
	}
}

impl Widget for SpinBox {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::SpinBox, &self.title).number(self.value as f64, self.min as f64, self.max as f64, Some(self.step as f64)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(160.0, 40.0))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let display = self.display_text();
		draw_spinbox_chrome(
			ctx,
			canvas,
			&self.title,
			&display,
			(ctx.focused && self.editing).then_some(&self.editor),
			&self.scroll_x,
			self.style(),
			self.corner_radius,
			self.hovered_part,
			self.pressed_part,
		);
	}

	fn blocks_touch_scroll(&self, delta: Vec2<f32>) -> bool {
		!self.editing && self.scrub_candidate && delta.x.abs() > delta.y.abs()
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);
		let box_bounds = box_bounds_for(bounds, !self.title.is_empty());

		let is_on_stepper = match event {
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } | InputEvent::LongPress { position } => {
				hit_stepper(box_bounds, *position) != StepperPart::None
			}
			_ => false,
		};
		if matches!(event, InputEvent::LongPress { .. }) && !is_on_stepper && !self.editing {
			self.scrub_candidate = false;
			self.begin_edit();
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		let touched = self.editor.touch_point(ctx, event).filter(|_| self.editing && !is_on_stepper);
		let touched = touched.map(|at| self.position_at(at.x));
		if self.editor.handle_touch(ctx, event, touched, true) {
			self.is_dragging_text = false;
			ctx.request_redraw();
			return EventResponse::Handled;
		}

		match event {
			InputEvent::FocusGained => {
				self.focused = true;
				if ctx.focus_visible() {
					self.begin_edit();
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::FocusLost => {
				self.focused = false;
				self.editing = false;
				self.is_dragging_text = false;
				self.scrub_candidate = false;
				self.scrub_active = false;
				self.pressed_part = StepperPart::None;
				let should_submit = self.dirty;
				self.commit_buffer(should_submit);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerLeft => {
				if self.hovered_part != StepperPart::None {
					self.hovered_part = StepperPart::None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerMoved { position } => {
				let part = hit_stepper(box_bounds, *position);
				let mut handled = false;
				if part != self.hovered_part {
					self.hovered_part = part;
					ctx.request_redraw();
					handled = true;
				}
				if self.scrub_candidate {
					let total_dx = position.x - self.scrub_origin_x;
					if !self.scrub_active && total_dx.abs() >= SCRUB_THRESHOLD_PX {
						self.scrub_active = true;
						self.scrub_last_x = position.x;
						self.scrub_accum = 0.0;
					}
					if self.scrub_active {
						let rel_x = position.x - self.scrub_last_x;
						self.scrub_last_x = position.x;
						let step = self.step.max(1);
						let finite_range = if self.min > i64::MIN / 2 && self.max < i64::MAX / 2 {
							Some((self.max - self.min) as f64 / step as f64)
						} else {
							None
						};
						self.scrub_accum += scrub_step_delta(rel_x, box_bounds.width(), finite_range);
						let whole_steps = self.scrub_accum.trunc() as i64;
						if whole_steps != 0 {
							self.scrub_accum -= whole_steps as f64;
							let next = self
								.value
								.saturating_add(step.saturating_mul(whole_steps))
								.clamp(self.min, self.max);
							if next != self.value {
								self.value = next;
								self.show_value();
								self.dirty = true;
								if let Some(cb) = &mut self.on_changed {
									cb.call1(self.value);
								}
							} else {
								self.scrub_accum = 0.0;
							}
						}
						ctx.request_redraw();
						return EventResponse::Handled;
					}
				}
				if self.is_dragging_text {
					self.editor.move_to(self.position_at(position.x), true);
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if handled { EventResponse::Handled } else { EventResponse::Ignored }
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position,
			} => match state {
				ButtonState::Pressed => {
					let part = hit_stepper(box_bounds, *position);
					match part {
						StepperPart::Up => {
							self.pressed_part = StepperPart::Up;
							ctx.request_redraw();
							EventResponse::Handled
						}
						StepperPart::Down => {
							self.pressed_part = StepperPart::Down;
							ctx.request_redraw();
							EventResponse::Handled
						}
						StepperPart::None => {
							if !self.editing {
								// Unfocused (or not in text-edit mode): horizontal drag scrubs the value
								self.scrub_candidate = true;
								self.scrub_active = false;
								self.scrub_origin_x = position.x;
								self.scrub_last_x = position.x;
								self.scrub_accum = 0.0;
							} else {
								self.is_dragging_text = ctx.click_count() == 1;
								let position = self.position_at(position.x);
								self.editor.press(position, ctx.click_count(), ctx.modifiers().shift);
							}
							ctx.request_redraw();
							EventResponse::Handled
						}
					}
				}
				ButtonState::Released => {
					let mut handled = false;
					if self.pressed_part != StepperPart::None {
						let part = self.pressed_part;
						self.pressed_part = StepperPart::None;
						if hit_stepper(box_bounds, *position) == part {
							match part {
								StepperPart::Up => {
									self.apply_step(1);
								}
								StepperPart::Down => {
									self.apply_step(-1);
								}
								StepperPart::None => {}
							}
						}
						handled = true;
					}
					if self.scrub_candidate {
						let was_scrubbing = self.scrub_active;
						self.scrub_candidate = false;
						self.scrub_active = false;
						if was_scrubbing {
							if self.dirty {
								self.commit_buffer(true);
							}
						} else {
							// Plain click without horizontal drag enters text-editing mode
							self.begin_edit();
						}
						handled = true;
					}
					if self.is_dragging_text {
						self.is_dragging_text = false;
						handled = true;
					}
					if handled {
						ctx.request_redraw();
						EventResponse::Handled
					} else {
						EventResponse::Ignored
					}
				}
			},

			InputEvent::PointerCancel => {
				self.pressed_part = StepperPart::None;
				self.scrub_candidate = false;
				self.scrub_active = false;
				self.is_dragging_text = false;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				match key_name.as_str() {
					"ArrowUp" | "ArrowDown" => {
						self.apply_step(if key_name == "ArrowUp" { 1 } else { -1 });
						if self.editing {
							self.editor.select_all();
						}
					}
					"Enter" if self.editing => {
						self.commit_buffer(true);
						self.begin_edit();
					}
					"Enter" => self.begin_edit(),
					"Escape" if self.editing => self.cancel_edit(),
					_ => {
						if !self.editing {
							self.show_value();
							self.editor.select_all();
						}
						let min = self.min;
						let accept = |before: &str, c: char| c.is_ascii_digit() || (c == '-' && min < 0 && before.is_empty());
						let edit = self.editor.handle_key(ctx, key_name, text.as_deref(), accept);
						if edit == TextEdit::Ignored {
							return EventResponse::Ignored;
						}
						if !self.editing {
							self.editing = true;
							self.value_before = self.value;
						}
						if edit == TextEdit::Changed {
							self.dirty = true;
							self.sync_live_parse();
						}
					}
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } if self.editing => {
				self.editor.set_ime_selection(*start_utf16, *end_utf16);
				ctx.request_redraw();
				EventResponse::Handled
			}

			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.set_value(value.expect_f64()?.round() as i64),
			"min" => {
				self.min = value.expect_f64()?.round() as i64;
				if self.max < self.min {
					self.max = self.min;
				}
				self.set_value(self.value);
			}
			"max" => {
				self.max = value.expect_f64()?.round() as i64;
				if self.min > self.max {
					self.min = self.max;
				}
				self.set_value(self.value);
			}
			"step" => self.step = (value.expect_f64()?.round() as i64).max(1),
			"title" => self.title = value.expect_str()?.to_string(),
			"prefix" => self.prefix = value.expect_str()?.to_string(),
			"suffix" => self.suffix = value.expect_str()?.to_string(),
			"font_size" => self.font_size = value.expect_f32()?,
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_submit")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => {
				self.on_changed = Some(callback);
				true
			}
			"on_submit" => {
				self.on_submit = Some(callback);
				true
			}
			_ => false,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.scrub_active {
			Cursor::EwResize
		} else if self.editing {
			Cursor::Text
		} else {
			Cursor::Default
		}
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let (area, style, scroll_x) = (self.text_area(), self.style(), self.scroll_x.get());
		let caret_at = |position| self.editor.caret_in_line(position, area, &style, scroll_x);
		self.editing.then(|| self.editor.text_selection(area, false, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		if !self.editing {
			return None;
		}
		Some(self.editor.ime_state(ImeInputType::Integer))
	}
}


#[derive(Default)]
pub struct SpinBoxBuilder {
	inner: SpinBox,
}

impl SpinBoxBuilder {
	pub fn new() -> Self {
		Self { inner: SpinBox::default() }
	}

	pub fn value(mut self, value: i64) -> Self {
		self.inner.set_value(value);
		self
	}

	pub fn min(mut self, min: i64) -> Self {
		self.inner.min = min;
		if self.inner.max < min {
			self.inner.max = min;
		}
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn max(mut self, max: i64) -> Self {
		self.inner.max = max;
		if self.inner.min > max {
			self.inner.min = max;
		}
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn range(mut self, min: i64, max: i64) -> Self {
		self.inner.min = min.min(max);
		self.inner.max = min.max(max);
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn step(mut self, step: i64) -> Self {
		self.inner.step = step.max(1);
		self
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
		self.inner.prefix = prefix.into();
		self
	}

	pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
		self.inner.suffix = suffix.into();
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

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.inner.corner_radius = Some(radius);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_submit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_submit = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> SpinBox {
		self.inner
	}
}

impl From<SpinBoxBuilder> for SpinBox {
	fn from(builder: SpinBoxBuilder) -> Self {
		builder.build()
	}
}


// FloatSpinBox (float)

pub struct FloatSpinBox {
	pub value: f64,
	pub min: f64,
	pub max: f64,
	pub step: f64,
	pub decimals: usize,
	pub title: String,
	pub prefix: String,
	pub suffix: String,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub corner_radius: Option<f32>,
	pub on_changed: Option<MethodCallback>,
	pub on_submit: Option<MethodCallback>,

	editor: TextEditor,
	scroll_x: Cell<f32>,
	last_bounds: Cell<Rect<f32>>,
	hovered_part: StepperPart,
	pressed_part: StepperPart,
	is_dragging_text: bool,
	scrub_candidate: bool,
	scrub_active: bool,
	scrub_origin_x: f32,
	scrub_last_x: f32,
	scrub_accum: f64,
	focused: bool,
	editing: bool,
	dirty: bool,
	/// The value that Escape goes back to.
	value_before: f64,
}

impl Default for FloatSpinBox {
	fn default() -> Self {
		Self {
			value: 0.0,
			min: f64::NEG_INFINITY,
			max: f64::INFINITY,
			step: 0.1,
			decimals: 2,
			title: String::new(),
			prefix: String::new(),
			suffix: String::new(),
			font: None,
			font_size: 15.0,
			corner_radius: None,
			on_changed: None,
			on_submit: None,
			editor: TextEditor::default(),
			scroll_x: Cell::new(0.0),
			last_bounds: Cell::new(Rect::ZERO),
			hovered_part: StepperPart::None,
			pressed_part: StepperPart::None,
			is_dragging_text: false,
			scrub_candidate: false,
			scrub_active: false,
			scrub_origin_x: 0.0,
			scrub_last_x: 0.0,
			scrub_accum: 0.0,
			focused: false,
			editing: false,
			dirty: false,
			value_before: 0.0,
		}
	}
}

impl FloatSpinBox {
	pub fn new(value: f64) -> Self {
		let mut s = Self::default();
		s.set_value(value);
		s
	}

	pub fn builder() -> FloatSpinBoxBuilder {
		FloatSpinBoxBuilder::new()
	}

	fn round_to_decimals(&self, val: f64) -> f64 {
		let factor = 10.0f64.powi(self.decimals.min(10) as i32);
		let r = (val * factor).round() / factor;
		if r == 0.0 { 0.0 } else { r }
	}

	fn format_value(&self, val: f64) -> String {
		format!("{:.*}", self.decimals.min(10), val)
	}

	pub fn set_value(&mut self, value: f64) {
		let clamped = if value.is_finite() {
			self.round_to_decimals(value.clamp(self.min, self.max))
		} else {
			0.0f64.clamp(self.min, self.max)
		};
		self.value = clamped;
		self.show_value();
		self.dirty = false;
	}

	fn display_text(&self) -> String {
		if self.focused && self.editing {
			self.editor.text().to_string()
		} else {
			format!("{}{}{}", self.prefix, self.format_value(self.value), self.suffix)
		}
	}

	fn style(&self) -> LineStyle {
		LineStyle {
			font: self.font,
			font_size: self.font_size,
			mask: None,
		}
	}

	fn text_area(&self) -> Rect<f32> {
		text_area_for(box_bounds_for(self.last_bounds.get(), !self.title.is_empty()))
	}

	fn position_at(&self, x: f32) -> usize {
		self.editor.position_at(x, self.text_area(), &self.style(), self.scroll_x.get())
	}

	fn show_value(&mut self) {
		self.editor = TextEditor::new(self.format_value(self.value));
	}

	fn begin_edit(&mut self) {
		self.editing = true;
		self.value_before = self.value;
		self.show_value();
		self.editor.select_all();
	}

	fn cancel_edit(&mut self) {
		self.editing = false;
		self.dirty = false;
		if self.value != self.value_before {
			self.value = self.value_before;
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
		}
		self.show_value();
	}

	fn apply_step(&mut self, delta_steps: f64) -> bool {
		let step = if self.step > 0.0 && self.step.is_finite() { self.step } else { 0.1 };
		let next = self.round_to_decimals((self.value + step * delta_steps).clamp(self.min, self.max));
		if (next - self.value).abs() > f64::EPSILON {
			self.value = next;
			self.show_value();
			self.dirty = true;
			if let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
			true
		} else {
			false
		}
	}

	fn commit_buffer(&mut self, fire_submit: bool) {
		let normalized = self.editor.text().trim().replace(',', ".");
		if let Ok(parsed) = normalized.parse::<f64>()
			&& parsed.is_finite()
		{
			let clamped = self.round_to_decimals(parsed.clamp(self.min, self.max));
			let changed = (clamped - self.value).abs() > f64::EPSILON;
			self.value = clamped;
			self.show_value();
			if changed && let Some(cb) = &mut self.on_changed {
				cb.call1(self.value);
			}
		} else {
			self.show_value();
		}

		if fire_submit {
			self.dirty = false;
			if let Some(cb) = &mut self.on_submit {
				cb.call1(self.value);
			}
		}
	}

	fn sync_live_parse(&mut self) {
		let normalized = self.editor.text().trim().replace(',', ".");
		if let Ok(parsed) = normalized.parse::<f64>()
			&& parsed.is_finite()
		{
			let clamped = parsed.clamp(self.min, self.max);
			if (clamped - self.value).abs() > f64::EPSILON {
				self.value = clamped;
				if let Some(cb) = &mut self.on_changed {
					cb.call1(self.value);
				}
			}
		}
	}
}

impl Widget for FloatSpinBox {
	fn semantics(&self) -> Option<Semantics> {
		Some(Semantics::new(Role::SpinBox, &self.title).number(self.value, self.min, self.max, Some(self.step)))
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(160.0, 40.0))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let display = self.display_text();
		draw_spinbox_chrome(
			ctx,
			canvas,
			&self.title,
			&display,
			(ctx.focused && self.editing).then_some(&self.editor),
			&self.scroll_x,
			self.style(),
			self.corner_radius,
			self.hovered_part,
			self.pressed_part,
		);
	}

	fn blocks_touch_scroll(&self, delta: Vec2<f32>) -> bool {
		!self.editing && self.scrub_candidate && delta.x.abs() > delta.y.abs()
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);
		let box_bounds = box_bounds_for(bounds, !self.title.is_empty());

		let is_on_stepper = match event {
			InputEvent::PointerButton { state: ButtonState::Pressed, position, .. } | InputEvent::LongPress { position } => {
				hit_stepper(box_bounds, *position) != StepperPart::None
			}
			_ => false,
		};
		if matches!(event, InputEvent::LongPress { .. }) && !is_on_stepper && !self.editing {
			self.scrub_candidate = false;
			self.begin_edit();
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		let touched = self.editor.touch_point(ctx, event).filter(|_| self.editing && !is_on_stepper);
		let touched = touched.map(|at| self.position_at(at.x));
		if self.editor.handle_touch(ctx, event, touched, true) {
			self.is_dragging_text = false;
			ctx.request_redraw();
			return EventResponse::Handled;
		}

		match event {
			InputEvent::FocusGained => {
				self.focused = true;
				if ctx.focus_visible() {
					self.begin_edit();
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::FocusLost => {
				self.focused = false;
				self.editing = false;
				self.is_dragging_text = false;
				self.scrub_candidate = false;
				self.scrub_active = false;
				self.pressed_part = StepperPart::None;
				let should_submit = self.dirty;
				self.commit_buffer(should_submit);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerLeft => {
				if self.hovered_part != StepperPart::None {
					self.hovered_part = StepperPart::None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerMoved { position } => {
				let part = hit_stepper(box_bounds, *position);
				let mut handled = false;
				if part != self.hovered_part {
					self.hovered_part = part;
					ctx.request_redraw();
					handled = true;
				}
				if self.scrub_candidate {
					let total_dx = position.x - self.scrub_origin_x;
					if !self.scrub_active && total_dx.abs() >= SCRUB_THRESHOLD_PX {
						self.scrub_active = true;
						self.scrub_last_x = position.x;
						self.scrub_accum = 0.0;
					}
					if self.scrub_active {
						let rel_x = position.x - self.scrub_last_x;
						self.scrub_last_x = position.x;
						let step = if self.step > 0.0 && self.step.is_finite() { self.step } else { 0.1 };
						let finite_range = if self.min.is_finite() && self.max.is_finite() {
							Some((self.max - self.min) / step)
						} else {
							None
						};
						self.scrub_accum += scrub_step_delta(rel_x, box_bounds.width(), finite_range);
						let whole_steps = self.scrub_accum.trunc();
						if whole_steps.abs() >= 1.0 {
							self.scrub_accum -= whole_steps;
							let next = self.round_to_decimals((self.value + step * whole_steps).clamp(self.min, self.max));
							if (next - self.value).abs() > f64::EPSILON {
								self.value = next;
								self.show_value();
								self.dirty = true;
								if let Some(cb) = &mut self.on_changed {
									cb.call1(self.value);
								}
							} else {
								self.scrub_accum = 0.0;
							}
						}
						ctx.request_redraw();
						return EventResponse::Handled;
					}
				}
				if self.is_dragging_text {
					self.editor.move_to(self.position_at(position.x), true);
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if handled { EventResponse::Handled } else { EventResponse::Ignored }
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state,
				position,
			} => match state {
				ButtonState::Pressed => {
					let part = hit_stepper(box_bounds, *position);
					match part {
						StepperPart::Up => {
							self.pressed_part = StepperPart::Up;
							ctx.request_redraw();
							EventResponse::Handled
						}
						StepperPart::Down => {
							self.pressed_part = StepperPart::Down;
							ctx.request_redraw();
							EventResponse::Handled
						}
						StepperPart::None => {
							if !self.editing {
								// Unfocused (or not in text-edit mode): horizontal drag scrubs the value
								self.scrub_candidate = true;
								self.scrub_active = false;
								self.scrub_origin_x = position.x;
								self.scrub_last_x = position.x;
								self.scrub_accum = 0.0;
							} else {
								self.is_dragging_text = ctx.click_count() == 1;
								let position = self.position_at(position.x);
								self.editor.press(position, ctx.click_count(), ctx.modifiers().shift);
							}
							ctx.request_redraw();
							EventResponse::Handled
						}
					}
				}
				ButtonState::Released => {
					let mut handled = false;
					if self.pressed_part != StepperPart::None {
						let part = self.pressed_part;
						self.pressed_part = StepperPart::None;
						if hit_stepper(box_bounds, *position) == part {
							match part {
								StepperPart::Up => {
									self.apply_step(1.0);
								}
								StepperPart::Down => {
									self.apply_step(-1.0);
								}
								StepperPart::None => {}
							}
						}
						handled = true;
					}
					if self.scrub_candidate {
						let was_scrubbing = self.scrub_active;
						self.scrub_candidate = false;
						self.scrub_active = false;
						if was_scrubbing {
							if self.dirty {
								self.commit_buffer(true);
							}
						} else {
							// Plain click without horizontal drag enters text-editing mode
							self.begin_edit();
						}
						handled = true;
					}
					if self.is_dragging_text {
						self.is_dragging_text = false;
						handled = true;
					}
					if handled {
						ctx.request_redraw();
						EventResponse::Handled
					} else {
						EventResponse::Ignored
					}
				}
			},

			InputEvent::PointerCancel => {
				self.pressed_part = StepperPart::None;
				self.scrub_candidate = false;
				self.scrub_active = false;
				self.is_dragging_text = false;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				match key_name.as_str() {
					"ArrowUp" | "ArrowDown" => {
						self.apply_step(if key_name == "ArrowUp" { 1.0 } else { -1.0 });
						if self.editing {
							self.editor.select_all();
						}
					}
					"Enter" if self.editing => {
						self.commit_buffer(true);
						self.begin_edit();
					}
					"Enter" => self.begin_edit(),
					"Escape" if self.editing => self.cancel_edit(),
					_ => {
						if !self.editing {
							self.show_value();
							self.editor.select_all();
						}
						let min = self.min;
						let decimals = self.decimals;
						let accept = |before: &str, c: char| {
							c.is_ascii_digit()
								|| (c == '-' && min < 0.0 && before.is_empty())
								|| (matches!(c, '.' | ',') && decimals > 0 && !before.contains(['.', ',']))
						};
						let edit = self.editor.handle_key(ctx, key_name, text.as_deref(), accept);
						if edit == TextEdit::Ignored {
							return EventResponse::Ignored;
						}
						if !self.editing {
							self.editing = true;
							self.value_before = self.value;
						}
						if edit == TextEdit::Changed {
							self.dirty = true;
							self.sync_live_parse();
						}
					}
				}
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } if self.editing => {
				self.editor.set_ime_selection(*start_utf16, *end_utf16);
				ctx.request_redraw();
				EventResponse::Handled
			}

			_ => EventResponse::Ignored,
		}
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => self.set_value(value.expect_f64()?),
			"min" => {
				self.min = value.expect_f64()?;
				if self.max < self.min {
					self.max = self.min;
				}
				self.set_value(self.value);
			}
			"max" => {
				self.max = value.expect_f64()?;
				if self.min > self.max {
					self.min = self.max;
				}
				self.set_value(self.value);
			}
			"step" => {
				let s = value.expect_f64()?;
				if s > 0.0 && s.is_finite() {
					self.step = s;
				}
			}
			"decimals" => {
				self.decimals = (value.expect_f64()?.max(0.0).round() as usize).min(10);
				self.set_value(self.value);
			}
			"title" => self.title = value.expect_str()?.to_string(),
			"prefix" => self.prefix = value.expect_str()?.to_string(),
			"suffix" => self.suffix = value.expect_str()?.to_string(),
			"font_size" => self.font_size = value.expect_f32()?,
			"corner_radius" => self.corner_radius = Some(value.expect_f32()?),
			_ => return Err(PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_submit")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => {
				self.on_changed = Some(callback);
				true
			}
			"on_submit" => {
				self.on_submit = Some(callback);
				true
			}
			_ => false,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.scrub_active {
			Cursor::EwResize
		} else if self.editing {
			Cursor::Text
		} else {
			Cursor::Default
		}
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let (area, style, scroll_x) = (self.text_area(), self.style(), self.scroll_x.get());
		let caret_at = |position| self.editor.caret_in_line(position, area, &style, scroll_x);
		self.editing.then(|| self.editor.text_selection(area, false, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		if !self.editing {
			return None;
		}
		Some(self.editor.ime_state(ImeInputType::Decimal))
	}
}


#[derive(Default)]
pub struct FloatSpinBoxBuilder {
	inner: FloatSpinBox,
}

impl FloatSpinBoxBuilder {
	pub fn new() -> Self {
		Self {
			inner: FloatSpinBox::default(),
		}
	}

	pub fn value(mut self, value: f64) -> Self {
		self.inner.set_value(value);
		self
	}

	pub fn min(mut self, min: f64) -> Self {
		self.inner.min = min;
		if self.inner.max < min {
			self.inner.max = min;
		}
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn max(mut self, max: f64) -> Self {
		self.inner.max = max;
		if self.inner.min > max {
			self.inner.min = max;
		}
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn range(mut self, min: f64, max: f64) -> Self {
		self.inner.min = min.min(max);
		self.inner.max = min.max(max);
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn step(mut self, step: f64) -> Self {
		if step > 0.0 && step.is_finite() {
			self.inner.step = step;
		}
		self
	}

	pub fn decimals(mut self, decimals: usize) -> Self {
		self.inner.decimals = decimals.min(10);
		self.inner.set_value(self.inner.value);
		self
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
		self
	}

	pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
		self.inner.prefix = prefix.into();
		self
	}

	pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
		self.inner.suffix = suffix.into();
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

	pub fn corner_radius(mut self, radius: f32) -> Self {
		self.inner.corner_radius = Some(radius);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_submit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_submit = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> FloatSpinBox {
		self.inner
	}
}

impl From<FloatSpinBoxBuilder> for FloatSpinBox {
	fn from(builder: FloatSpinBoxBuilder) -> Self {
		builder.build()
	}
}
