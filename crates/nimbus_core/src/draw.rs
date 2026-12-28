// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::cell::Cell;
use std::time::Duration;
use nimbus_except::Instant;
use nimbus_math::Rect;
use nimbus_theme::Theme;
use crate::ObjectID;


pub struct DrawCtx<'a> {
	pub node_id: ObjectID,
	pub bounds: Rect<f32>,
	pub theme: &'a Theme,
	pub hovered: bool,
	pub pressed: bool,
	pub focused: bool,
	/// Whether the focus came from the keyboard or a gamepad, and shows.
	pub focus_visible: bool,
	pub(crate) redraw_requested: &'a Cell<bool>,
	pub(crate) layout_requested: &'a Cell<bool>,
	pub(crate) wake_at: &'a Cell<Option<Instant>>,
}

impl<'a> DrawCtx<'a> {
	#[inline]
	pub fn request_redraw(&self) {
		self.redraw_requested.set(true);
	}

	#[inline]
	pub fn request_layout(&self) {
		self.layout_requested.set(true);
	}

	/// Draws again after `delay`; the window sleeps until then.
	pub fn request_redraw_after(&self, delay: Duration) {
		let at = Instant::now() + delay;
		if self.wake_at.get().is_none_or(|current| at < current) {
			self.wake_at.set(Some(at));
		}
	}

	#[inline]
	pub fn with_bounds(&self, bounds: Rect<f32>) -> Self {
		Self {
			node_id: self.node_id,
			bounds,
			theme: self.theme,
			hovered: self.hovered,
			pressed: self.pressed,
			focused: self.focused,
			focus_visible: self.focus_visible,
			redraw_requested: self.redraw_requested,
			layout_requested: self.layout_requested,
			wake_at: self.wake_at,
		}
	}
}
