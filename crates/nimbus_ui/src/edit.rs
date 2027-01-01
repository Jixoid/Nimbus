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
	MethodCallback, MouseButton, PenGesture, PropertyCtx, PropertyValue, TextSelection, Widget,
};
use nimbus_math::{Color, Rect, Vec2};
use nimbus_render2d::{Canvas2D, Font, FontId, RectShape, TextShape};
use nimbus_theme::MonetRole;

use crate::text_editor::{LineStyle, TextEdit, TextEditor};


const PADDING: f32 = 12.0;


/// A text field of one line.
pub struct Edit {
	pub editor: TextEditor,
	pub title: String,
	/// Shown while the field is empty.
	pub placeholder: String,
	/// Shows dots and copies nothing.
	pub password: bool,
	pub font: Option<FontId>,
	pub font_size: f32,
	pub border_radius: Option<f32>,
	pub on_changed: Option<MethodCallback>,
	/// Enter, or the focus leaving a changed field.
	pub on_submit: Option<MethodCallback>,
	/// Enter only.
	pub on_enter: Option<MethodCallback>,

	/// For a widget that draws something around the text: room at the left and right, and no border.
	pub(crate) inside: Option<(f32, f32)>,
	scroll_x: Cell<f32>,
	last_bounds: Cell<Rect<f32>>,
	is_dragging: bool,
	dirty: bool,
}

impl Default for Edit {
	fn default() -> Self {
		Self {
			editor: TextEditor::default(),
			title: String::new(),
			placeholder: String::new(),
			password: false,
			font: None,
			font_size: 15.0,
			border_radius: None,
			on_changed: None,
			on_submit: None,
			on_enter: None,
			inside: None,
			scroll_x: Cell::new(0.0),
			last_bounds: Cell::new(Rect::ZERO),
			is_dragging: false,
			dirty: false,
		}
	}
}

impl Edit {
	pub fn set_text(&mut self, text: impl Into<String>) {
		self.editor.set_text(text);
	}

	pub fn text(&self) -> &str {
		self.editor.text()
	}

	fn style(&self) -> LineStyle {
		LineStyle {
			font: self.font,
			font_size: self.font_size,
			mask: self.password.then_some('\u{2022}'),
		}
	}

	fn text_area(&self, bounds: Rect<f32>) -> Rect<f32> {
		let top = if self.title.is_empty() { 0.0 } else { 5.0 };
		let (left, right) = self.inside.unwrap_or((PADDING, PADDING));
		Rect::new(
			bounds.x() + left,
			bounds.y() + top,
			(bounds.width() - left - right).max(0.0),
			(bounds.height() - top).max(0.0),
		)
	}

	fn position_at(&self, x: f32) -> usize {
		let area = self.text_area(self.last_bounds.get());
		self.editor.position_at(x, area, &self.style(), self.scroll_x.get())
	}

	fn changed(&mut self) {
		self.dirty = true;
		if let Some(cb) = &mut self.on_changed {
			cb.call1(self.editor.text().to_string());
		}
	}

	fn submit(&mut self) {
		self.dirty = false;
		if let Some(cb) = &mut self.on_submit {
			cb.call1(self.editor.text().to_string());
		}
	}
}

impl Widget for Edit {
	fn semantics(&self) -> Option<Semantics> {
		let name = if self.title.is_empty() { &self.placeholder } else { &self.title };
		Some(if self.password {
			Semantics::new(Role::PasswordField, name)
		} else {
			Semantics::new(Role::TextField, name).value(self.editor.text())
		})
	}

	fn layout(&mut self, _ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		constraints.constrain(Vec2::new(160.0, 40.0))
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		self.last_bounds.set(ctx.bounds);

		let theme = ctx.theme;
		let monet = &theme.monet;

		let border_color = if ctx.focused || ctx.hovered {
			monet[MonetRole::Primary]
		} else {
			monet[MonetRole::PrimaryOutline]
		};

		let bounds = ctx.bounds;
		let has_title = !self.title.is_empty();

		let box_bounds = if has_title {
			Rect::new(bounds.x(), bounds.y() + 5.0, bounds.width(), (bounds.height() - 5.0).max(0.0))
		} else {
			bounds
		};

		let stroke_w = ctx.theme.stroke.thick;
		let border_radius = self.border_radius.unwrap_or(ctx.theme.radius.small);
		if self.inside.is_none() {
			canvas.draw(
				RectShape::new(box_bounds, Color::TRANSPARENT)
					.border(border_color, stroke_w)
					.radius(border_radius),
			);
		}


		if has_title {
			let (title_w, _) = Font::of(self.font, 12.0).measure_text(&self.title);
			let notch_rect = Rect::new(
				box_bounds.x() + 10.0,
				box_bounds.y() - stroke_w * 0.5,
				title_w + 8.0,
				stroke_w + 1.0,
			);
			canvas.draw(RectShape::new(notch_rect, monet[MonetRole::SurfaceContainer]));

			let title_font = Font::of(self.font, 12.0);
			let title_color = if ctx.focused {
				monet[MonetRole::Primary]
			} else {
				monet[MonetRole::OnSurface]
			};
			canvas.draw(TextShape::new(
				&self.title,
				title_font,
				12.0,
				Vec2::new(box_bounds.x() + 14.0, bounds.y() - 2.0),
				title_color,
			));
		}

		let area = self.text_area(bounds);
		if self.text().is_empty() && !self.placeholder.is_empty() {
			let mut color = monet[MonetRole::OnSurfaceVariant];
			color.a *= 0.7;
			let (_, height) = Font::of(self.font, self.font_size).measure_text(&self.placeholder);
			let position = Vec2::new(area.x(), area.center().y - height * 0.5);
			canvas.push_clip(area);
			canvas.draw(TextShape::new(
				&self.placeholder,
				self.style().font(),
				self.font_size,
				position,
				color,
			));
			canvas.pop_clip();
		}
		self.editor.draw_line(ctx, canvas, area, &self.style(), &self.scroll_x);
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		self.last_bounds.set(ctx.bounds());
		let touched = self.editor.touch_point(ctx, event).map(|at| self.position_at(at.x));
		// A double click must not tell where the words of a password end.
		if self.editor.handle_touch(ctx, event, touched, !self.password) {
			self.is_dragging = false;
			ctx.request_redraw();
			return EventResponse::Handled;
		}
		match event {
			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Pressed,
				position,
			} => {
				let clicks = if self.password && ctx.click_count() == 2 {
					3
				} else {
					ctx.click_count()
				};
				self.is_dragging = clicks == 1;
				self.editor.press(self.position_at(position.x), clicks, ctx.modifiers().shift);
			}

			InputEvent::PointerMoved { position } if self.is_dragging => {
				self.editor.move_to(self.position_at(position.x), true);
			}

			InputEvent::PointerButton {
				button: MouseButton::Left,
				state: ButtonState::Released,
				..
			}
			| InputEvent::PointerCancel => self.is_dragging = false,

			InputEvent::Click { .. } => {}

			InputEvent::Key {
				key_name, pressed: true, ..
			} if key_name == "Enter" && !ctx.modifiers().blocks_text() => {
				self.submit();
				if let Some(cb) = &self.on_enter {
					cb.call1(self.editor.text().to_string());
				}
			}

			InputEvent::Key {
				key_name,
				text,
				pressed: true,
			} => {
				if self.password && self.editor.has_selection() && ctx.modifiers().command() && matches!(key_name.as_str(), "c" | "C" | "x" | "X") {
					return EventResponse::Handled;
				}
				match self.editor.handle_key(ctx, key_name, text.as_deref(), |_, _| true) {
					TextEdit::Ignored => return EventResponse::Ignored,
					TextEdit::Moved => {}
					TextEdit::Changed => {
						self.changed();
					}
				}
			}

			InputEvent::PenGesture(gesture) => {
				let ends = gesture.ends().map(|at| self.position_at(at.x));
				// It must not tell where the words of a password end.
				let gesture = PenGesture { by_word: gesture.by_word && !self.password, ..gesture.clone() };
				if self.editor.pen_gesture(&gesture, ends) == TextEdit::Changed {
					self.changed();
				}
			}

			InputEvent::ImeSetSelection { start_utf16, end_utf16 } => self.editor.set_ime_selection(*start_utf16, *end_utf16),

			// By Tab, not by a press.
			InputEvent::FocusGained if !self.is_dragging && ctx.focus_visible() => self.editor.select_all(),
			InputEvent::FocusGained => {}

			InputEvent::FocusLost => {
				self.is_dragging = false;
				if self.dirty {
					self.submit();
				}
			}

			_ => return EventResponse::Ignored,
		}
		ctx.request_redraw();
		EventResponse::Handled
	}

	fn cursor(&self) -> Cursor {
		Cursor::Text
	}

	fn takes_handwriting(&self) -> bool {
		true
	}

	fn text_selection(&self) -> Option<TextSelection> {
		let (area, style, scroll_x) = (self.text_area(self.last_bounds.get()), self.style(), self.scroll_x.get());
		let caret_at = |position| self.editor.caret_in_line(position, area, &style, scroll_x);
		Some(self.editor.text_selection(area, self.password, caret_at))
	}

	fn ime_state(&self) -> Option<ImeState> {
		Some(self.editor.ime_state(if self.password { ImeInputType::Password } else { ImeInputType::Text }))
	}

	fn set_property(&mut self, name: &str, value: &PropertyValue, _ctx: &PropertyCtx) -> Result<(), nimbus_core::PropertyError> {
		match name {
			"text" => {
				self.editor.set_text(value.expect_str()?);
				self.dirty = false;
			}
			"title" => self.title = value.expect_str()?.to_string(),
			"placeholder" => self.placeholder = value.expect_str()?.to_string(),
			"password" => self.password = value.expect_bool()?,
			"read_only" => self.editor.read_only = value.expect_bool()?,
			"font_size" => self.font_size = value.expect_f32()?,
			"border_radius" => self.border_radius = Some(value.expect_f32()?),
			_ => return Err(nimbus_core::PropertyError::NotFound),
		}
		Ok(())
	}

	fn is_method(&self, name: &str) -> bool {
		matches!(name, "on_changed" | "on_submit" | "on_enter")
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		match method_name {
			"on_changed" => {
				self.on_changed = Some(callback);
				true
			}
			"on_enter" => {
				self.on_enter = Some(callback);
				true
			}
			"on_submit" => {
				self.on_submit = Some(callback);
				true
			}
			_ => false,
		}
	}
}

impl Edit {
	pub fn builder() -> EditBuilder {
		EditBuilder::new()
	}
}


#[derive(Default)]
pub struct EditBuilder {
	inner: Edit,
}

impl EditBuilder {
	pub fn new() -> Self {
		Self { inner: Edit::default() }
	}

	pub fn text(mut self, text: impl Into<String>) -> Self {
		self.inner.editor.set_text(text);
		self
	}

	pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
		self.inner.placeholder = placeholder.into();
		self
	}

	pub fn password(mut self, password: bool) -> Self {
		self.inner.password = password;
		self
	}

	pub fn read_only(mut self, read_only: bool) -> Self {
		self.inner.editor.read_only = read_only;
		self
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.inner.title = title.into();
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

	pub fn border_radius(mut self, radius: f32) -> Self {
		self.inner.border_radius = Some(radius);
		self
	}

	pub fn on_changed<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_changed = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_enter<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_enter = Some(MethodCallback::new(callback));
		self
	}

	pub fn on_submit<M, F: IntoMethod<M>>(mut self, callback: F) -> Self {
		self.inner.on_submit = Some(MethodCallback::new(callback));
		self
	}

	pub fn build(self) -> Edit {
		self.inner
	}
}

impl From<EditBuilder> for Edit {
	fn from(builder: EditBuilder) -> Self {
		builder.build()
	}
}
