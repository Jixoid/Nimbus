// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use nimbus_math::Vec4;

use crate::{AsAny, CommandState, RecordCompute, RecordGraphics, RenderTarget};


pub trait Command: AsAny + Send {
	fn state(&self) -> CommandState;

	fn begin(&mut self);
	fn end(&mut self);

	fn begin_graphics(&mut self, target: &dyn RenderTarget, clear_color: Option<Vec4<f32>>) -> &mut dyn RecordGraphics;
	fn end_graphics(&mut self, target: &dyn RenderTarget);

	fn begin_compute(&mut self) -> &mut dyn RecordCompute;
	fn end_compute(&mut self);
}

impl dyn Command + '_ {
	pub fn record<R>(&mut self, f: impl FnOnce(&mut dyn Command) -> R) -> R {
		self.begin();
		let res = f(self);
		self.end();
		res
	}

	pub fn record_graphics<R>(
		&mut self,
		target: &dyn RenderTarget,
		clear_color: Option<Vec4<f32>>,
		f: impl FnOnce(&mut dyn RecordGraphics) -> R,
	) -> R {
		let res = {
			let rec = self.begin_graphics(target, clear_color);
			f(rec)
		};
		self.end_graphics(target);
		res
	}

	pub fn record_compute<R>(&mut self, f: impl FnOnce(&mut dyn RecordCompute) -> R) -> R {
		let res = {
			let rec = self.begin_compute();
			f(rec)
		};
		self.end_compute();
		res
	}
}
