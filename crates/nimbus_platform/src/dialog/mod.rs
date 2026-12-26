// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(target_os = "android")]
pub mod android;

#[cfg(target_os = "android")]
pub use android::init as init_android;

use std::io;
use std::path::{Path, PathBuf};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};


#[derive(Clone, Debug)]
pub struct FileFilter {
	pub name: String,
	pub extensions: Vec<String>,
}


#[derive(Clone, Debug)]
pub struct PickedFile {
	#[cfg(not(target_os = "android"))]
	pub(crate) path: PathBuf,
	#[cfg(target_os = "android")]
	pub(crate) uri: String,
	pub(crate) name: String,
	pub(crate) is_dir: bool,
}

impl PickedFile {
	#[cfg(not(target_os = "android"))]
	pub(crate) fn from_path(path: PathBuf) -> Self {
		let name = path
			.file_name()
			.map(|n| n.to_string_lossy().into_owned())
			.unwrap_or_else(|| path.to_string_lossy().into_owned());
		let is_dir = path.is_dir();
		Self { path, name, is_dir }
	}

	#[cfg(target_os = "android")]
	pub(crate) fn from_android(uri: String, name: String, is_dir: bool) -> Self {
		Self { uri, name, is_dir }
	}

	pub fn name(&self) -> &str {
		&self.name
	}

	pub fn is_dir(&self) -> bool {
		self.is_dir
	}

	pub fn path(&self) -> Option<&Path> {
		#[cfg(not(target_os = "android"))]
		{
			Some(&self.path)
		}
		#[cfg(target_os = "android")]
		{
			None
		}
	}

	pub fn uri(&self) -> &str {
		#[cfg(not(target_os = "android"))]
		{
			self.path.to_str().unwrap_or("")
		}
		#[cfg(target_os = "android")]
		{
			&self.uri
		}
	}

	pub fn open_read(&self) -> io::Result<std::fs::File> {
		#[cfg(not(target_os = "android"))]
		{
			std::fs::File::open(&self.path)
		}
		#[cfg(target_os = "android")]
		{
			android::open_content_fd(&self.uri, "r")
		}
	}

	pub fn open_write(&self) -> io::Result<std::fs::File> {
		#[cfg(not(target_os = "android"))]
		{
			std::fs::File::create(&self.path)
		}
		#[cfg(target_os = "android")]
		{
			android::open_content_fd(&self.uri, "wt")
		}
	}

	pub fn read(&self) -> io::Result<Vec<u8>> {
		use std::io::Read;
		let mut file = self.open_read()?;
		let mut buf = Vec::new();
		file.read_to_end(&mut buf)?;
		Ok(buf)
	}

	pub fn write(&self, data: &[u8]) -> io::Result<()> {
		use std::io::Write;
		let mut file = self.open_write()?;
		file.write_all(data)?;
		file.flush()
	}

	pub fn persist_permission(&self, write: bool) -> io::Result<()> {
		#[cfg(not(target_os = "android"))]
		{
			let _ = write;
			Ok(())
		}
		#[cfg(target_os = "android")]
		{
			android::take_persistable_permission(&self.uri, write)
		}
	}

	pub fn list_children(&self) -> io::Result<Vec<PickedFile>> {
		#[cfg(not(target_os = "android"))]
		{
			let mut out = Vec::new();
			for entry in std::fs::read_dir(&self.path)? {
				let entry = entry?;
				out.push(PickedFile::from_path(entry.path()));
			}
			Ok(out)
		}
		#[cfg(target_os = "android")]
		{
			android::list_tree_children(&self.uri)
		}
	}
}


#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum MessageLevel {
	#[default]
	Info,
	Warning,
	Error,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum MessageButtons {
	#[default]
	Ok,
	OkCancel,
	YesNo,
	YesNoCancel,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MessageResult {
	Ok,
	Cancel,
	Yes,
	No,
}


#[derive(Clone, Debug)]
pub(crate) struct RawParent {
	#[cfg(not(target_os = "android"))]
	pub window: raw_window_handle::RawWindowHandle,
	#[cfg(not(target_os = "android"))]
	pub display: raw_window_handle::RawDisplayHandle,
}

#[cfg(not(target_os = "android"))]
unsafe impl Send for RawParent {}
#[cfg(not(target_os = "android"))]
unsafe impl Sync for RawParent {}


#[derive(Default)]
pub struct FileDialog {
	pub(crate) title: Option<String>,
	pub(crate) directory: Option<PathBuf>,
	pub(crate) file_name: Option<String>,
	pub(crate) filters: Vec<FileFilter>,
	#[cfg_attr(target_os = "android", allow(dead_code))]
	pub(crate) parent: Option<RawParent>,
}

impl FileDialog {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.title = Some(title.into());
		self
	}

	pub fn directory(mut self, path: impl Into<PathBuf>) -> Self {
		self.directory = Some(path.into());
		self
	}

	pub fn file_name(mut self, name: impl Into<String>) -> Self {
		self.file_name = Some(name.into());
		self
	}

	pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
		self.filters.push(FileFilter {
			name: name.into(),
			extensions: extensions.iter().map(|s| (*s).to_string()).collect(),
		});
		self
	}

	#[allow(unused_mut)]
	pub fn parent<W: HasWindowHandle + HasDisplayHandle>(mut self, window: &W) -> Self {
		#[cfg(not(target_os = "android"))]
		{
			if let (Ok(wh), Ok(dh)) = (window.window_handle(), window.display_handle()) {
				self.parent = Some(RawParent {
					window: wh.as_raw(),
					display: dh.as_raw(),
				});
			}
		}
		#[cfg(target_os = "android")]
		let _ = window;
		self
	}

	pub fn pick_file_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		#[cfg(not(target_os = "android"))]
		desktop::pick_file_async(self, cb);
		#[cfg(target_os = "android")]
		android::pick_file_async(self, cb);
	}

	pub fn pick_files_async(self, cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static) {
		#[cfg(not(target_os = "android"))]
		desktop::pick_files_async(self, cb);
		#[cfg(target_os = "android")]
		android::pick_files_async(self, cb);
	}

	pub fn pick_folder_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		#[cfg(not(target_os = "android"))]
		desktop::pick_folder_async(self, cb);
		#[cfg(target_os = "android")]
		android::pick_folder_async(self, cb);
	}

	pub fn save_file_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		#[cfg(not(target_os = "android"))]
		desktop::save_file_async(self, cb);
		#[cfg(target_os = "android")]
		android::save_file_async(self, cb);
	}

	pub fn pick_file(self) -> Option<PickedFile> {
		let (tx, rx) = std::sync::mpsc::channel();
		self.pick_file_async(move |res| {
			let _ = tx.send(res);
		});
		rx.recv().ok().flatten()
	}

	pub fn pick_files(self) -> Option<Vec<PickedFile>> {
		let (tx, rx) = std::sync::mpsc::channel();
		self.pick_files_async(move |res| {
			let _ = tx.send(res);
		});
		rx.recv().ok().flatten()
	}

	pub fn pick_folder(self) -> Option<PickedFile> {
		let (tx, rx) = std::sync::mpsc::channel();
		self.pick_folder_async(move |res| {
			let _ = tx.send(res);
		});
		rx.recv().ok().flatten()
	}

	pub fn save_file(self) -> Option<PickedFile> {
		let (tx, rx) = std::sync::mpsc::channel();
		self.save_file_async(move |res| {
			let _ = tx.send(res);
		});
		rx.recv().ok().flatten()
	}
}


#[derive(Default)]
pub struct MessageDialog {
	pub(crate) title: Option<String>,
	pub(crate) description: Option<String>,
	pub(crate) level: MessageLevel,
	pub(crate) buttons: MessageButtons,
	#[cfg_attr(target_os = "android", allow(dead_code))]
	pub(crate) parent: Option<RawParent>,
}

impl MessageDialog {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn title(mut self, title: impl Into<String>) -> Self {
		self.title = Some(title.into());
		self
	}

	pub fn description(mut self, description: impl Into<String>) -> Self {
		self.description = Some(description.into());
		self
	}

	pub fn level(mut self, level: MessageLevel) -> Self {
		self.level = level;
		self
	}

	pub fn buttons(mut self, buttons: MessageButtons) -> Self {
		self.buttons = buttons;
		self
	}

	#[allow(unused_mut)]
	pub fn parent<W: HasWindowHandle + HasDisplayHandle>(mut self, window: &W) -> Self {
		#[cfg(not(target_os = "android"))]
		{
			if let (Ok(wh), Ok(dh)) = (window.window_handle(), window.display_handle()) {
				self.parent = Some(RawParent {
					window: wh.as_raw(),
					display: dh.as_raw(),
				});
			}
		}
		#[cfg(target_os = "android")]
		let _ = window;
		self
	}

	pub fn show_async(self, cb: impl FnOnce(MessageResult) + Send + 'static) {
		#[cfg(not(target_os = "android"))]
		desktop::show_message_async(self, cb);
		#[cfg(target_os = "android")]
		android::show_message_async(self, cb);
	}

	pub fn show(self) -> MessageResult {
		let (tx, rx) = std::sync::mpsc::channel();
		self.show_async(move |res| {
			let _ = tx.send(res);
		});
		rx.recv().unwrap_or(MessageResult::Cancel)
	}
}
