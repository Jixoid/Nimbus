// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::any::Any;
use nimbus_math::{Color, Rect, Vec2};
use nimbus_platform::ime::ImeState;
use nimbus_render2d::Canvas2D;
use nimbus_theme::Theme;

use crate::draw::DrawCtx;
use crate::event::{Cursor, EventCtx, EventResponse, InputEvent};
use crate::layout::{BoxConstraints, LayoutCtx};
use crate::method::MethodCallback;
use crate::nav::Direction;
use crate::semantics::Semantics;
use crate::shortcut::Shortcut;
use crate::text_touch::TextSelection;
use crate::property::{PropertyCtx, PropertyError, PropertyValue};
use crate::id::ObjectID;


pub trait AsAny: 'static {
	fn as_any(&self) -> &dyn Any;
	fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: 'static> AsAny for T {
	fn as_any(&self) -> &dyn Any {
		self
	}

	fn as_any_mut(&mut self) -> &mut dyn Any {
		self
	}
}

pub trait Widget: AsAny + 'static {
	fn name(&self) -> &'static str {
		std::any::type_name::<Self>()
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32>;

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D);

	fn draw_foreground(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	/// The color behind everything the widget draws. That of the page continues under the system bars.
	fn background_color(&self, theme: &Theme) -> Option<Color> {
		let _ = theme;
		None
	}

	fn should_draw_children(&self) -> bool {
		true
	}

	fn children_stretch(&self) -> Option<([f32; 2], [f32; 2])> {
		None
	}

	/// Optional `(origin, scale, offset)` transform applied to all drawn children.
	fn children_transform(&self) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		self.children_stretch().map(|(origin, scale)| (origin, scale, [0.0, 0.0]))
	}

	/// Optional `(origin, scale, offset)` transform applied to a single direct child (e.g. page transitions).
	fn child_transform(&self, _child: ObjectID) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		None
	}

	/// Optional radii (top left, top right, bottom right, bottom left) that a single direct child is clipped with.
	fn child_corners(&self, _child: ObjectID) -> Option<[f32; 4]> {
		None
	}

	/// Returns `true` when this widget can handle a system back navigation event right now.
	fn wants_back(&self) -> bool {
		false
	}

	/// Whether the pointer at `pos`, inside `bounds`, is on this widget. Where it is not, what lies underneath gets it.
	/// For widgets whose bounds are larger than what they show; children are asked first.
	fn is_hit(&self, _bounds: Rect<f32>, _pos: Vec2<f32>) -> bool {
		true
	}

	fn blocks_touch_scroll(&self, _delta: Vec2<f32>) -> bool {
		false
	}

	fn cursor(&self) -> Cursor {
		Cursor::Default
	}

	fn ime_state(&self) -> Option<ImeState> {
		None
	}

	fn accepts_text_input(&self) -> bool {
		self.ime_state().is_some()
	}

	/// Whether a pen that moves over the text field writes into it, where the system reads handwriting.
	fn takes_handwriting(&self) -> bool {
		false
	}

	/// Where the selection is, for the handles that a finger drags. The widget then takes [`InputEvent::LongPress`] and
	/// [`InputEvent::MoveTextHandle`].
	fn text_selection(&self) -> Option<TextSelection> {
		None
	}

	/// What it is and says, for a screen reader. `None` for what is only there for its looks or for its children.
	fn semantics(&self) -> Option<Semantics> {
		None
	}

	/// Tab stops here.
	fn focusable(&self) -> bool {
		self.accepts_text_input()
	}

	/// Whether the widget has a use for this arrow of a gamepad, which else moves the focus.
	fn owns_arrow(&self, direction: Direction) -> bool {
		let _ = direction;
		false
	}

	/// Whether the widget itself shows that it has the focus, so that it gets no ring.
	fn draws_focus(&self) -> bool {
		self.accepts_text_input()
	}

	/// A menu bar leaves the focus in the text field that its commands are for.
	fn takes_focus_on_press(&self) -> bool {
		true
	}

	/// A key goes to the focused widget, then to its parents until one of them handles it.
	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		let _ = (ctx, event);
		EventResponse::Ignored
	}

	/// Offered to every reachable widget when the focused widget and the registered shortcuts leave a key.
	fn handle_shortcut(&mut self, ctx: &mut EventCtx, pressed: &Shortcut) -> EventResponse {
		let _ = (ctx, pressed);
		EventResponse::Ignored
	}

	/// Scrolls until `target`, the bounds of a focused descendant, is inside `bounds`.
	fn reveal(&mut self, ctx: &mut EventCtx, bounds: Rect<f32>, target: Rect<f32>) {
		let _ = (ctx, bounds, target);
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, ctx: &PropertyCtx) -> Result<(), PropertyError> {
		let _ = (key, value, ctx);
		Err(PropertyError::NotFound)
	}

	/// Called after one or more [`set_property`](Self::set_property), which come in any order. Limits that depend on several
	/// properties belong here, such as a value that has to be between a minimum and a maximum.
	fn finish_properties(&mut self) {}

	fn is_method(&self, name: &str) -> bool {
		let _ = name;
		false
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		let _ = (method_name, callback);
		false
	}

	fn handle_message(&mut self, ctx: &mut EventCtx, name: &str, payload: &PropertyValue) -> bool {
		let _ = (ctx, name, payload);
		false
	}
}

impl Widget for Box<dyn Widget> {
	fn name(&self) -> &'static str {
		(**self).name()
	}

	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		(**self).layout(ctx, constraints)
	}

	fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		(**self).draw(ctx, canvas);
	}

	fn draw_foreground(&self, ctx: &DrawCtx, canvas: &mut Canvas2D) {
		(**self).draw_foreground(ctx, canvas);
	}

	fn background_color(&self, theme: &Theme) -> Option<Color> {
		(**self).background_color(theme)
	}

	fn should_draw_children(&self) -> bool {
		(**self).should_draw_children()
	}

	fn children_stretch(&self) -> Option<([f32; 2], [f32; 2])> {
		(**self).children_stretch()
	}

	fn children_transform(&self) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		(**self).children_transform()
	}

	fn child_transform(&self, child: ObjectID) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
		(**self).child_transform(child)
	}

	fn child_corners(&self, child: ObjectID) -> Option<[f32; 4]> {
		(**self).child_corners(child)
	}

	fn wants_back(&self) -> bool {
		(**self).wants_back()
	}

	fn is_hit(&self, bounds: Rect<f32>, pos: Vec2<f32>) -> bool {
		(**self).is_hit(bounds, pos)
	}

	fn blocks_touch_scroll(&self, delta: Vec2<f32>) -> bool {
		(**self).blocks_touch_scroll(delta)
	}

	fn cursor(&self) -> Cursor {
		(**self).cursor()
	}

	fn ime_state(&self) -> Option<ImeState> {
		(**self).ime_state()
	}

	fn accepts_text_input(&self) -> bool {
		(**self).accepts_text_input()
	}

	fn takes_handwriting(&self) -> bool {
		(**self).takes_handwriting()
	}

	fn text_selection(&self) -> Option<TextSelection> {
		(**self).text_selection()
	}

	fn semantics(&self) -> Option<Semantics> {
		(**self).semantics()
	}

	fn focusable(&self) -> bool {
		(**self).focusable()
	}

	fn owns_arrow(&self, direction: Direction) -> bool {
		(**self).owns_arrow(direction)
	}

	fn draws_focus(&self) -> bool {
		(**self).draws_focus()
	}

	fn takes_focus_on_press(&self) -> bool {
		(**self).takes_focus_on_press()
	}

	fn handle_event(&mut self, ctx: &mut EventCtx, event: &InputEvent) -> EventResponse {
		(**self).handle_event(ctx, event)
	}

	fn handle_shortcut(&mut self, ctx: &mut EventCtx, pressed: &Shortcut) -> EventResponse {
		(**self).handle_shortcut(ctx, pressed)
	}

	fn reveal(&mut self, ctx: &mut EventCtx, bounds: Rect<f32>, target: Rect<f32>) {
		(**self).reveal(ctx, bounds, target);
	}

	fn set_property(&mut self, key: &str, value: &PropertyValue, ctx: &PropertyCtx) -> Result<(), PropertyError> {
		(**self).set_property(key, value, ctx)
	}

	fn finish_properties(&mut self) {
		(**self).finish_properties();
	}

	fn is_method(&self, name: &str) -> bool {
		(**self).is_method(name)
	}

	fn bind_method(&mut self, method_name: &str, callback: MethodCallback) -> bool {
		(**self).bind_method(method_name, callback)
	}

	fn handle_message(&mut self, ctx: &mut EventCtx, name: &str, payload: &PropertyValue) -> bool {
		(**self).handle_message(ctx, name, payload)
	}
}
