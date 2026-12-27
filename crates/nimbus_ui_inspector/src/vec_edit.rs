// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use nimbus_core::Instant;

use nimbus_core::{
	BoxConstraints, ButtonState, Cursor, DrawCtx, EventCtx, EventResponse, ImeInputType, ImeState, InputEvent, IntoMethod, LayoutCtx,
	MethodCallback, MouseButton, PropertyCtx, PropertyError, PropertyValue, TextSelection, Widget,
};
use nimbus_math::{Color, Rect, Vec2, Vec3, Vec4};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;
use nimbus_ui::{LineStyle, TextEdit, TextEditor};


pub(crate) const AXIS_COLORS: [Color; 4] = [
	Color::new(0.92, 0.34, 0.36, 1.0), // X - Red
	Color::new(0.28, 0.78, 0.44, 1.0), // Y - Green
	Color::new(0.32, 0.60, 0.96, 1.0), // Z - Blue
	Color::new(0.72, 0.46, 0.95, 1.0), // W - Purple
];
pub(crate) const AXIS_LABELS: [&str; 4] = ["X", "Y", "Z", "W"];
const AXIS_LETTER_W: f32 = 22.0;
const DRAG_THRESHOLD: f32 = 4.0;


#[derive(Clone, Debug)]
struct ScrubState {
	axis: usize,
	start_x: f32,
	start_val: f32,
	dragging: bool,
}


pub struct VecEdit<const N: usize> {
	pub values: [f32; N],
	pub default_values: [f32; N],
	pub step: f32,
	pub decimals: usize,
	pub suffix: String,
	pub min: Option<f32>,
	pub max: Option<f32>,
	pub uniform: bool,
	pub row_height: f32,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub on_changed: Option<MethodCallback>,

	hovered_axis: Option<usize>,
	editing_axis: Option<usize>,
	editor: TextEditor,
	scroll_x: Cell<f32>,
	scrub: Option<ScrubState>,
	last_click: Option<(Instant, usize)>,
	last_bounds: Cell<Rect<f32>>,
}

impl<const N: usize> Default for VecEdit<N> {
	fn default() -> Self {
		Self {
			values: [0.0; N],
			default_values: [0.0; N],
			step: 0.05,
			decimals: 2,
			suffix: String::new(),
			min: None,
			max: None,
			uniform: false,
			row_height: 32.0,
			font: None,
			font_size: 13.0,
			on_changed: None,
			hovered_axis: None,
			editing_axis: None,
			editor: TextEditor::default(),
			scroll_x: Cell::new(0.0),
			scrub: None,
			last_click: None,
			last_bounds: Cell::new(Rect::ZERO),
		}
	}
}

impl<const N: usize> VecEdit<N> {
	pub fn new(values: [f32; N]) -> Self {
		Self {
			values,
			default_values: values,
			..Default::default()
		}
	}

	pub fn set_values(&mut self, values: [f32; N]) {
		for i in 0..N {
			self.values[i] = self.clamp_val(values[i]);
		}
	}

	pub fn is_editing(&self) -> bool {
		self.editing_axis.is_some()
	}

	/// Commits any active text edit and clears editing/hover/scrub state.
	pub fn blur(&mut self) {
		self.commit_edit();
		self.scrub = None;
		self.hovered_axis = None;
	}

	fn clamp_val(&self, v: f32) -> f32 {
		let mut out = v;
		if let Some(lo) = self.min {
			out = out.max(lo);
		}
		if let Some(hi) = self.max {
			out = out.min(hi);
		}
		out
	}

	fn emit_changed(&self) {
		if let Some(cb) = &self.on_changed {
			let args: Vec<PropertyValue> = self.values.iter().map(|&v| PropertyValue::Number(v as f64)).collect();
			cb.call(&args);
		}
	}

	fn segment_rects(&self, bounds: Rect<f32>) -> [Rect<f32>; N] {
		let seg_w = (bounds.width() / N.max(1) as f32).max(24.0);
		let mut rects = [Rect::ZERO; N];
		for (i, r) in rects.iter_mut().enumerate() {
			let x0 = bounds.x() + i as f32 * seg_w;
			let w = if i + 1 == N { (bounds.max.x - x0).max(0.0) } else { seg_w };
			*r = Rect::new(x0, bounds.y(), w, bounds.height());
		}
		rects
	}

	fn begin_edit(&mut self, axis: usize) {
		self.editing_axis = Some(axis);
		self.editor = TextEditor::new(format!("{:.*}", self.decimals, self.values[axis]));
		self.editor.select_all();
	}

	fn commit_edit(&mut self) {
		if let Some(axis) = self.editing_axis.take()
			&& let Ok(parsed) = self.editor.text().trim().parse::<f32>()
		{
			let clamped = self.clamp_val(parsed);
			if self.uniform {
				self.values = [clamped; N];
			} else {
				self.values[axis] = clamped;
			}
			self.emit_changed();
		}
	}

	fn cancel_edit(&mut self) {
		self.editing_axis = None;
	}

	fn style(&self) -> LineStyle {
		LineStyle {
			font: self.font,
			font_size: self.font_size,
			mask: None,
		}
	}

	fn text_rect(segment: Rect<f32>) -> Rect<f32> {
		let letter_w = AXIS_LETTER_W.min(segment.width() * 0.30);
		Rect::new(
			segment.x() + letter_w + 2.0,
			segment.y() + 2.0,
			(segment.width() - letter_w - 8.0).max(0.0),
			(segment.height() - 4.0).max(0.0),
		)
	}

	/// Of the number that is typed.
	fn typed_rect(&self) -> Option<Rect<f32>> {
		Some(Self::text_rect(self.segment_rects(self.last_bounds.get())[self.editing_axis?]))
	}

	/// A finger that rests edits the number under it; in that one it moves the caret and selects.
	fn handle_touch(&mut self, ctx: &EventCtx, event: &InputEvent, segments: &[Rect<f32>; N]) -> bool {
		let axis_at = |at: Vec2<f32>| segments.iter().position(|r| r.contains_point(at));
		let starts = matches!(event, InputEvent::LongPress { .. } | InputEvent::PointerButton { state: ButtonState::Pressed, .. });
		let touched = self.editor.touch_point(ctx, event);
		if let (InputEvent::LongPress { position }, None | Some(ScrubState { dragging: false, .. })) = (event, &self.scrub)
			&& let Some(axis) = axis_at(*position).filter(|axis| self.editing_axis != Some(*axis))
		{
			self.scrub = None;
			self.commit_edit();
			self.begin_edit(axis);
			return true;
		}
		let touched = touched.filter(|at| self.editing_axis.is_some() && (!starts || axis_at(*at) == self.editing_axis));
		let area = self.typed_rect().unwrap_or_default();
		let at = touched.map(|at| self.editor.position_at(at.x, area, &self.style(), self.scroll_x.get()));
		self.editor.handle_touch(ctx, event, at, true)
	}

	fn format_value(&self, v: f32) -> String {
		if self.suffix.is_empty() {
			format!("{:.*}", self.decimals, v)
		} else {
			format!("{:.*}{}", self.decimals, v, self.suffix)
		}
	}
}

impl<const N: usize> Widget for VecEdit<N> {
	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		let w = if constraints.max_width.is_finite() {
			constraints.max_width
		} else {
			240.0
		};
		constraints.constrain(Vec2::new(w, self.row_height))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);
		let bounds = ctx.bounds;
		if bounds.width() <= 4.0 || bounds.height() <= 4.0 {
			return;
		}

		let theme = ctx.theme;
		let monet = &theme.monet;
		let font = Font::of(self.font, self.font_size);
		let axis_font = Font::of(self.font, 12.0);

		let r = theme.radius.small.min(bounds.height() * 0.4);
		let is_active = self.editing_axis.is_some() || self.scrub.as_ref().is_some_and(|s| s.dragging);
		let is_hovered = self.hovered_axis.is_some();

		let border_col = if is_active {
			monet[MonetRole::Primary]
		} else if is_hovered {
			monet[MonetRole::SurfaceOutline]
		} else {
			monet[MonetRole::PrimaryOutline]
		};
		let border_w = if is_active {
			theme.stroke.thick
		} else {
			theme.stroke.thin.max(1.0)
		};

		// Single unified Godot-style card container
		canvas.draw(
			RectShape::new(bounds, monet[MonetRole::SurfaceContainerLow])
				.radius(r)
				.border(border_col, border_w),
		);

		let segments = self.segment_rects(bounds);
		let mut divider_col = monet[MonetRole::SurfaceOutlineVariant];
		divider_col.a = 0.65;

		for (i, seg) in segments.iter().enumerate() {
			let seg_editing = self.editing_axis == Some(i);
			let seg_scrubbing = self.scrub.as_ref().is_some_and(|s| s.axis == i && s.dragging);
			let seg_hovered = self.hovered_axis == Some(i);

			// Subtle per-segment highlight inside the unified card
			if seg_editing || seg_scrubbing || seg_hovered {
				let inner = Rect::new(
					seg.x() + if i == 0 { border_w } else { 0.5 },
					seg.y() + border_w,
					(seg.width() - if i == 0 { border_w } else { 0.5 } - if i + 1 == N { border_w } else { 0.5 }).max(0.0),
					(seg.height() - border_w * 2.0).max(0.0),
				);
				let inner_r = (r - border_w).max(0.0);
				let corners = [
					if i == 0 { inner_r } else { 0.0 },
					if i + 1 == N { inner_r } else { 0.0 },
					if i + 1 == N { inner_r } else { 0.0 },
					if i == 0 { inner_r } else { 0.0 },
				];
				let mut hl = if seg_editing || seg_scrubbing {
					monet[MonetRole::Primary]
				} else {
					monet[MonetRole::OnSurface]
				};
				hl.a = if seg_editing || seg_scrubbing { 0.10 } else { 0.05 };
				canvas.draw(RectShape::new(inner, hl).radius4(corners));
			}

			// Internal vertical divider between segments
			if i > 0 {
				canvas.draw(RectShape::new(
					Rect::new(seg.x() - 0.5, seg.y() + 5.0, 1.0, (seg.height() - 10.0).max(0.0)),
					divider_col,
				));
			}

			// Colored axis letter only (no background block, no accent bar)
			let axis_col = AXIS_COLORS[i % AXIS_COLORS.len()];
			let lbl = AXIS_LABELS[i % AXIS_LABELS.len()];
			let letter_w = AXIS_LETTER_W.min(seg.width() * 0.30);
			let (lw, lh) = Font::of(self.font, 12.0).measure_text(lbl);
			canvas.draw(TextShape::new(
				lbl,
				axis_font,
				12.0,
				Vec2::new(seg.x() + 6.0 + (letter_w - 6.0 - lw).max(0.0) * 0.5, seg.center().y - lh * 0.5),
				axis_col,
			));

			// Value text + selection + accurate caret
			let text_area = Self::text_rect(*seg);
			if seg_editing {
				self.editor.draw_line(ctx, canvas, text_area, &self.style(), &self.scroll_x);
				continue;
			}
			let display = self.format_value(self.values[i]);
			let (_, th) = Font::of(self.font, self.font_size).measure_text(&display);
			canvas.push_clip(text_area);
			canvas.draw(TextShape::new(
				&display,
				font,
				self.font_size,
				Vec2::new(text_area.x(), text_area.center().y - th * 0.5),
				monet[MonetRole::OnSurface],
			));
			canvas.pop_clip();
		}
	}

	fn focusable(&self) -> bool {
		true
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let bounds = ctx.bounds();
		self.last_bounds.set(bounds);
		let segments = self.segment_rects(bounds);
		if self.handle_touch(ctx, event, &segments) {
			ctx.request_redraw();
			return EventResponse::Handled;
		}

		match event {
			// The finger scrolls instead.
			InputEvent::PointerCancel => {
				self.scrub = None;
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::PointerMoved { position } => {
				if let Some(scrub) = &mut self.scrub {
					let dx = position.x - scrub.start_x;
					let started_drag = if !scrub.dragging && dx.abs() >= DRAG_THRESHOLD {
						scrub.dragging = true;
						true
					} else {
						false
					};
					let dragging = scrub.dragging;
					let axis = scrub.axis;
					let start_val = scrub.start_val;
					if started_drag {
						self.cancel_edit();
					}
					if dragging {
						let sign = dx.signum();
						let mag = dx.abs();
						let accel = 1.0 + (mag / 140.0).powf(1.35);
						let delta = sign * mag * accel * self.step * 0.25;
						let new_val = self.clamp_val(start_val + delta);
						if self.uniform {
							let ratio_delta = new_val - self.values[axis];
							let (lo, hi) = (self.min, self.max);
							for v in &mut self.values {
								let mut nv = *v + ratio_delta;
								if let Some(min_v) = lo {
									nv = nv.max(min_v);
								}
								if let Some(max_v) = hi {
									nv = nv.min(max_v);
								}
								*v = nv;
							}
						} else {
							self.values[axis] = new_val;
						}
						self.emit_changed();
						ctx.request_redraw();
					}
					return EventResponse::Handled;
				}

				let hov = segments.iter().position(|r| r.contains_point(*position));
				if hov != self.hovered_axis {
					self.hovered_axis = hov;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerLeft => {
				if self.hovered_axis.is_some() {
					self.hovered_axis = None;
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				if let Some(axis) = segments.iter().position(|r| r.contains_point(*position)) {
					let seg = segments[axis];
					let letter_w = AXIS_LETTER_W.min(seg.width() * 0.30);

					// Double-click on axis letter resets component to default
					let now = Instant::now();
					let is_double = self
						.last_click
						.is_some_and(|(t, prev_ax)| prev_ax == axis && now.duration_since(t).as_millis() < 350);
					self.last_click = Some((now, axis));

					if is_double && position.x <= seg.x() + letter_w {
						let def = self.default_values[axis];
						if self.uniform {
							self.values = self.default_values;
						} else {
							self.values[axis] = def;
						}
						self.cancel_edit();
						self.emit_changed();
						ctx.request_redraw();
						return EventResponse::Handled;
					}

					if self.editing_axis.is_some() && self.editing_axis != Some(axis) {
						self.commit_edit();
					}

					self.scrub = Some(ScrubState {
						axis,
						start_x: position.x,
						start_val: self.values[axis],
						dragging: false,
					});
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				if self.editing_axis.is_some() {
					self.commit_edit();
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			} => {
				if let Some(scrub) = self.scrub.take() {
					if !scrub.dragging {
						self.begin_edit(scrub.axis);
					}
					ctx.request_redraw();
					return EventResponse::Handled;
				}
				EventResponse::Ignored
			}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				let Some(axis) = self.editing_axis else {
					return EventResponse::Ignored;
				};
				match key_name.as_str() {
					"ArrowUp" => {
						let base = self.editor.text().trim().parse::<f32>().unwrap_or(self.values[axis]);
						let nv = self.clamp_val(base + self.step);
						if self.uniform {
							self.values = [nv; N];
						} else {
							self.values[axis] = nv;
						}
						self.begin_edit(axis);
						self.emit_changed();
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					"ArrowDown" => {
						let base = self.editor.text().trim().parse::<f32>().unwrap_or(self.values[axis]);
						let nv = self.clamp_val(base - self.step);
						if self.uniform {
							self.values = [nv; N];
						} else {
							self.values[axis] = nv;
						}
						self.begin_edit(axis);
						self.emit_changed();
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					"Tab" => {
						let next = if ctx.modifiers().shift {
							axis.checked_sub(1)
						} else {
							Some(axis + 1)
						};
						self.commit_edit();
						ctx.request_redraw();
						// Past the last axis Tab leaves the field.
						let Some(next) = next.filter(|&next| next < N) else {
							return EventResponse::Ignored;
						};
						self.begin_edit(next);
						return EventResponse::Handled;
					}
					"Enter" => {
						self.commit_edit();
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					"Escape" => {
						self.cancel_edit();
						ctx.request_redraw();
						return EventResponse::Handled;
					}
					_ => {
						let accept = |before: &str, c: char| {
							c.is_ascii_digit() || (c == '.' && !before.contains('.')) || (matches!(c, '-' | '+') && before.is_empty())
						};
						if self.editor.handle_key(ctx, key_name, text.as_deref(), accept) != TextEdit::Ignored {
							ctx.request_redraw();
							return EventResponse::Handled;
						}
					}
				}
				EventResponse::Ignored
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } if self.editing_axis.is_some() => {
				self.editor.set_ime_selection(*start_utf16, *end_utf16);
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::FocusGained if ctx.focus_visible() => {
				self.begin_edit(if ctx.modifiers().shift { N - 1 } else { 0 });
				ctx.request_redraw();
				EventResponse::Handled
			}

			InputEvent::FocusLost => {
				if self.editing_axis.is_some() || self.scrub.is_some() {
					self.blur();
					ctx.request_redraw();
				}
				EventResponse::Ignored
			}

			_ => EventResponse::Ignored,
		}
	}

	fn cursor(&self) -> Cursor {
		if self.scrub.as_ref().is_some_and(|s| s.dragging) {
			Cursor::EwResize
		} else if self.editing_axis.is_some() {
			Cursor::Text
		} else {
			Cursor::Default
		}
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let (area, style, scroll_x) = (self.typed_rect()?, self.style(), self.scroll_x.get());
		let caret_at = |position| self.editor.caret_in_line(position, area, &style, scroll_x);
		Some(self.editor.text_selection(area, false, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		self.editing_axis?;
		Some(self.editor.ime_state(ImeInputType::Decimal))
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), PropertyError> {
		match key {
			"value" => {
				let arr = value.expect_array()?;
				for (i, item) in arr.iter().take(N).enumerate() {
					if let Some(v) = item.as_f32() {
						self.values[i] = self.clamp_val(v);
					}
				}
			}
			"default" => {
				let arr = value.expect_array()?;
				for (i, item) in arr.iter().take(N).enumerate() {
					if let Some(v) = item.as_f32() {
						self.default_values[i] = v;
					}
				}
			}
			"step" => self.step = value.expect_f32()?.max(0.0001),
			"decimals" => self.decimals = (value.expect_f32()?.max(0.0) as usize).min(6),
			"suffix" => self.suffix = value.expect_str()?.to_string(),
			"min" => self.min = Some(value.expect_f32()?),
			"max" => self.max = Some(value.expect_f32()?),
			"uniform" => self.uniform = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?.clamp(9.0, 24.0),
			_ => return Err(PropertyError::NotFound),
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


pub type Vec2Edit = VecEdit<2>;
pub type Vec3Edit = VecEdit<3>;
pub type Vec4Edit = VecEdit<4>;

impl Vec2Edit {
	pub fn vec2(&self) -> Vec2<f32> {
		Vec2::new(self.values[0], self.values[1])
	}
}

impl Vec3Edit {
	pub fn vec3(&self) -> Vec3<f32> {
		Vec3::new(self.values[0], self.values[1], self.values[2])
	}
}

impl Vec4Edit {
	pub fn vec4(&self) -> Vec4<f32> {
		Vec4::new(self.values[0], self.values[1], self.values[2], self.values[3])
	}
}

impl<const N: usize> VecEdit<N> {
	pub fn with_step(mut self, step: f32) -> Self {
		self.step = step.max(0.0001);
		self
	}

	pub fn with_suffix(mut self, suffix: impl Into<String>) -> Self {
		self.suffix = suffix.into();
		self
	}

	pub fn with_on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.on_changed = Some(MethodCallback::new(callback));
		self
	}
}


#[cfg(test)]
mod tests {
	use nimbus_core::{TextHandle, UiTree};

	use super::*;

	#[test]
	fn a_finger_that_rests_edits_the_number_under_it() {
		let mut tree = UiTree::new();
		let id = tree.insert_root(Vec3Edit::new([1.5, 2.5, 3.5]));
		tree.layout_all(Vec2::new(300.0, 32.0));
		tree.set_focus(Some(id));
		let selected = |tree: &UiTree| tree.get_widget::<Vec3Edit>(id).unwrap().editor.selected_text().to_string();
		tree.dispatch_key(&InputEvent::LongPress { position: Vec2::new(150.0, 16.0) });
		assert_eq!((tree.get_widget::<Vec3Edit>(id).unwrap().editing_axis, selected(&tree)), (Some(1), "2.50".into()));
		let bar = tree.get_widget::<Vec3Edit>(id).unwrap().text_selection().unwrap().start;
		assert!(bar.x() > 100.0 && bar.x() < 150.0, "in the second part");
		tree.dispatch_key(&InputEvent::MoveTextHandle { handle: TextHandle::End, position: Vec2::new(0.0, 16.0) });
		assert_eq!(selected(&tree), "2");
		tree.dispatch_key(&InputEvent::LongPress { position: Vec2::new(250.0, 16.0) });
		assert_eq!(selected(&tree), "3.50");
	}

	#[test]
	fn a_scroll_that_starts_on_a_number_does_not_change_it() {
		let mut tree = UiTree::new();
		let id = tree.insert_root(Vec3Edit::new([1.5, 2.5, 3.5]));
		tree.layout_all(Vec2::new(300.0, 32.0));
		tree.dispatch_pointer_button(MouseButton::Left, ButtonState::Pressed, Vec2::new(150.0, 16.0));
		tree.cancel_pressed();
		tree.dispatch_pointer_move(Vec2::new(250.0, 16.0));
		assert_eq!(tree.get_widget::<Vec3Edit>(id).unwrap().values, [1.5, 2.5, 3.5]);
	}
}
