// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::fs;
use std::path::{Path, PathBuf};

use nimbus_except::*;
use nimbus_rhi::Device;


/// The saved pipelines of one GPU and driver: `<dir>/<key>.bin`. Deleting it costs only the time to compile them again.
pub(crate) struct PipelineCacheFile {
	path: PathBuf,
	saved_len: usize,
}

impl PipelineCacheFile {
	/// Call before any pipeline is created.
	pub(crate) fn open(device: &dyn Device, dir: &Path) -> Option<Self> {
		let path = dir.join(format!("{}.bin", device.pipeline_cache_key()?));
		let mut saved_len = 0;
		if let Ok(data) = fs::read(&path) {
			if device.load_pipeline_cache(&data) {
				saved_len = data.len();
			} else {
				nimbus_warn!("Ignoring the saved pipelines in {}: they do not fit this GPU", path.display());
			}
		}
		Some(Self { path, saved_len })
	}

	pub(crate) fn save(&mut self, device: &dyn Device) {
		let Some(data) = device.pipeline_cache_data() else { return };
		if data.is_empty() || data.len() == self.saved_len {
			return;
		}
		self.saved_len = data.len();
		if let Err(e) = write(&self.path, &data) {
			nimbus_warn!("Could not save the pipelines to {}: {e}", self.path.display());
		}
	}
}

/// Another start must never read half a file.
fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
	if let Some(dir) = path.parent() {
		fs::create_dir_all(dir)?;
	}
	let part = path.with_extension(format!("tmp{}", std::process::id()));
	fs::write(&part, data)?;
	fs::rename(&part, path)
}
