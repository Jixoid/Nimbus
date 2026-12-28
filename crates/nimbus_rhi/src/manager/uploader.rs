// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::debug_assert_matches;
use std::ops::Range;

use crate::{Buffer, Image2, RhiResult, TransferTime};


pub trait Uploader: Send + Sync {
	fn upload_buffer(&self, desc: UploadBufferBuilder);
	fn try_upload_image2(&self, desc: UploadImage2Builder) -> RhiResult<()>;

	#[track_caller]
	fn upload_image2(&self, desc: UploadImage2Builder) {
		self.try_upload_image2(desc).expect("RHI: failed to upload image2");
	}
}


/// Upload Buffer Builder
pub struct UploadBufferBuilder<'a> {
	pub dest: &'a mut dyn Buffer,
	pub time: Option<TransferTime>,
	pub src: &'a [u8],
}

impl<'a> UploadBufferBuilder<'a> {
	pub fn new(dest: &'a mut dyn Buffer, src: &'a [u8]) -> Self {
		Self { dest, time: None, src }
	}

	pub fn upload(self, uploader: &dyn Uploader) {
		uploader.upload_buffer(self);
	}


	pub fn time(mut self, time: TransferTime) -> Self {
		debug_assert_matches!(self.time, None);
		self.time = Some(time);
		self
	}
}


/// Upload Image2 Builder
pub struct UploadImage2Builder<'a> {
	pub dest: &'a mut dyn Image2,
	pub time: Option<TransferTime>,
	pub src: &'a [u8],
	pub rows: Option<Range<u32>>,
}

impl<'a> UploadImage2Builder<'a> {
	pub fn new(dest: &'a mut dyn Image2, src: &'a [u8]) -> Self {
		Self { dest, time: None, src, rows: None }
	}

	pub fn upload(self, uploader: &dyn Uploader) {
		uploader.upload_image2(self);
	}

	/// `src` is only these rows, and the others stay. The whole image has to have been uploaded before.
	pub fn rows(mut self, rows: Range<u32>) -> Self {
		self.rows = Some(rows);
		self
	}

	pub fn try_upload(self, uploader: &dyn Uploader) -> RhiResult<()> {
		uploader.try_upload_image2(self)
	}


	pub fn time(mut self, time: TransferTime) -> Self {
		debug_assert_matches!(self.time, None);
		self.time = Some(time);
		self
	}
}
