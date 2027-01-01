// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_core::{BoxConstraints, DrawCtx, EventCtx, EventResponse, LayoutCtx, Shortcut, Widget};
use nimbus_math::{Insets, Vec2};
use nimbus_render2d::Canvas2D;

use crate::padding::layout_padded;


/// The keys of a page or of the whole application, for as long as it is shown. They come here only when neither the focused
/// widget, such as a text field, nor a shortcut of the window has a use for them.
pub struct ShortcutScope {
	handler: Box<dyn FnMut(&Shortcut) -> bool + Send>,
}

impl ShortcutScope {
	/// `handler` tells whether it had a use for what was pressed.
	pub fn new(handler: impl FnMut(&Shortcut) -> bool + Send + 'static) -> Self {
		Self { handler: Box::new(handler) }
	}
}

impl Widget for ShortcutScope {
	fn layout(&mut self, ctx: &mut LayoutCtx, constraints: BoxConstraints) -> Vec2<f32> {
		layout_padded(ctx, constraints, Insets::ZERO)
	}

	fn draw(&self, _ctx: &DrawCtx, _canvas: &mut Canvas2D) {}

	fn handle_shortcut(&mut self, _ctx: &mut EventCtx, pressed: &Shortcut) -> EventResponse {
		if (self.handler)(pressed) { EventResponse::Handled } else { EventResponse::Ignored }
	}
}
