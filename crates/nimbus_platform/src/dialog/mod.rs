// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
mod desktop;
#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
use desktop as system;

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "android")]
use android as system;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
use web as system;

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


/// A file or folder that was chosen. In a browser it is a copy of the file, and what is written to it is downloaded.
#[derive(Clone, Debug)]
pub struct PickedFile {
	pub(crate) place: system::Place,
	pub(crate) name: String,
	pub(crate) is_dir: bool,
}

impl PickedFile {
	/// A file from an earlier run, by its [`uri`](Self::uri) and [`name`](Self::name). On Android the application needs to
	/// have [persisted the permission](Self::persist_permission) for it.
	#[cfg(not(target_arch = "wasm32"))]
	pub fn from_uri(uri: impl Into<String>, name: impl Into<String>) -> Self {
		Self {
			place: system::Place::from_uri(uri.into()),
			name: name.into(),
			is_dir: false,
		}
	}

	pub fn name(&self) -> &str {
		&self.name
	}

	pub fn is_dir(&self) -> bool {
		self.is_dir
	}

	/// Only on desktops.
	pub fn path(&self) -> Option<&Path> {
		self.place.path()
	}

	/// The path on desktops and the content URI on Android.
	pub fn uri(&self) -> &str {
		self.place.uri()
	}

	/// Browsers have no such files; [`read`](Self::read) works everywhere.
	pub fn open_read(&self) -> io::Result<std::fs::File> {
		self.place.open_read()
	}

	/// Browsers have no such files; [`write`](Self::write) works everywhere.
	pub fn open_write(&self) -> io::Result<std::fs::File> {
		self.place.open_write()
	}

	pub fn read(&self) -> io::Result<Vec<u8>> {
		self.place.read()
	}

	pub fn write(&self, data: &[u8]) -> io::Result<()> {
		self.place.write(&self.name, data)
	}

	pub fn persist_permission(&self, write: bool) -> io::Result<()> {
		self.place.persist_permission(write)
	}

	pub fn list_children(&self) -> io::Result<Vec<PickedFile>> {
		self.place.list_children()
	}
}

#[cfg(not(target_arch = "wasm32"))]
fn read_all(mut file: std::fs::File) -> io::Result<Vec<u8>> {
	let mut data = Vec::new();
	io::Read::read_to_end(&mut file, &mut data)?;
	Ok(data)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_all(mut file: std::fs::File, data: &[u8]) -> io::Result<()> {
	io::Write::write_all(&mut file, data)?;
	io::Write::flush(&mut file)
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


/// Starts something with a callback and waits for what it gets. A browser cannot wait: there only an answer that is there
/// at once counts.
fn wait<T: Send + 'static>(start: impl FnOnce(Box<dyn FnOnce(T) + Send>)) -> Option<T> {
	let (tx, rx) = std::sync::mpsc::channel();
	start(Box::new(move |answer| {
		let _ = tx.send(answer);
	}));
	#[cfg(not(target_arch = "wasm32"))]
	return rx.recv().ok();
	#[cfg(target_arch = "wasm32")]
	return rx.try_recv().ok();
}


#[derive(Default)]
pub struct FileDialog {
	pub(crate) title: Option<String>,
	pub(crate) directory: Option<PathBuf>,
	pub(crate) file_name: Option<String>,
	pub(crate) filters: Vec<FileFilter>,
	pub(crate) parent: Option<system::Parent>,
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

	pub fn parent<W: HasWindowHandle + HasDisplayHandle>(mut self, window: &W) -> Self {
		self.parent = system::Parent::of(window);
		self
	}

	pub fn pick_file_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		system::pick_file_async(self, cb);
	}

	pub fn pick_files_async(self, cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static) {
		system::pick_files_async(self, cb);
	}

	pub fn pick_folder_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		system::pick_folder_async(self, cb);
	}

	pub fn save_file_async(self, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
		system::save_file_async(self, cb);
	}

	/// Always `None` in a browser, which cannot wait; use [`pick_file_async`](Self::pick_file_async) there.
	pub fn pick_file(self) -> Option<PickedFile> {
		wait(|cb| self.pick_file_async(cb)).flatten()
	}

	/// Always `None` in a browser, which cannot wait; use [`pick_files_async`](Self::pick_files_async) there.
	pub fn pick_files(self) -> Option<Vec<PickedFile>> {
		wait(|cb| self.pick_files_async(cb)).flatten()
	}

	/// Always `None` in a browser, which cannot wait; use [`pick_folder_async`](Self::pick_folder_async) there.
	pub fn pick_folder(self) -> Option<PickedFile> {
		wait(|cb| self.pick_folder_async(cb)).flatten()
	}

	/// Always `None` in a browser, which cannot wait; use [`save_file_async`](Self::save_file_async) there.
	pub fn save_file(self) -> Option<PickedFile> {
		wait(|cb| self.save_file_async(cb)).flatten()
	}
}


#[derive(Default)]
pub struct MessageDialog {
	pub(crate) title: Option<String>,
	pub(crate) description: Option<String>,
	pub(crate) level: MessageLevel,
	pub(crate) buttons: MessageButtons,
	pub(crate) parent: Option<system::Parent>,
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

	pub fn parent<W: HasWindowHandle + HasDisplayHandle>(mut self, window: &W) -> Self {
		self.parent = system::Parent::of(window);
		self
	}

	pub fn show_async(self, cb: impl FnOnce(MessageResult) + Send + 'static) {
		system::show_message_async(self, cb);
	}

	pub fn show(self) -> MessageResult {
		wait(|cb| self.show_async(cb)).unwrap_or(MessageResult::Cancel)
	}
}
