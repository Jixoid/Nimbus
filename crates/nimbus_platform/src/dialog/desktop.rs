// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle};

use super::{FileDialog, MessageButtons, MessageDialog, MessageLevel, MessageResult, PickedFile, read_all, write_all};


#[derive(Clone, Debug)]
pub(crate) struct Place(PathBuf);

impl Place {
	pub fn from_uri(uri: String) -> Self {
		Self(uri.into())
	}

	pub fn path(&self) -> Option<&Path> {
		Some(&self.0)
	}

	pub fn uri(&self) -> &str {
		self.0.to_str().unwrap_or("")
	}

	pub fn open_read(&self) -> io::Result<File> {
		File::open(&self.0)
	}

	pub fn open_write(&self) -> io::Result<File> {
		File::create(&self.0)
	}

	pub fn read(&self) -> io::Result<Vec<u8>> {
		read_all(self.open_read()?)
	}

	pub fn write(&self, _name: &str, data: &[u8]) -> io::Result<()> {
		write_all(self.open_write()?, data)
	}

	pub fn persist_permission(&self, _write: bool) -> io::Result<()> {
		Ok(())
	}

	pub fn list_children(&self) -> io::Result<Vec<PickedFile>> {
		std::fs::read_dir(&self.0)?
			.map(|entry| Ok(PickedFile::from_path(entry?.path())))
			.collect()
	}
}

impl PickedFile {
	fn from_path(path: PathBuf) -> Self {
		let name = path
			.file_name()
			.map(|n| n.to_string_lossy().into_owned())
			.unwrap_or_else(|| path.to_string_lossy().into_owned());
		let is_dir = path.is_dir();
		Self {
			place: Place(path),
			name,
			is_dir,
		}
	}
}


/// The window that a dialog belongs to.
#[derive(Clone, Debug)]
pub(crate) struct Parent {
	window: RawWindowHandle,
	display: RawDisplayHandle,
}

unsafe impl Send for Parent {}
unsafe impl Sync for Parent {}

impl Parent {
	pub fn of(window: &(impl HasWindowHandle + HasDisplayHandle)) -> Option<Self> {
		Some(Self {
			window: window.window_handle().ok()?.as_raw(),
			display: window.display_handle().ok()?.as_raw(),
		})
	}
}

impl HasWindowHandle for Parent {
	fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
		Ok(unsafe { WindowHandle::borrow_raw(self.window) })
	}
}

impl HasDisplayHandle for Parent {
	fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
		Ok(unsafe { DisplayHandle::borrow_raw(self.display) })
	}
}

fn build_rfd_file_dialog(dlg: &FileDialog) -> rfd::FileDialog {
	let mut r = rfd::FileDialog::new();
	if let Some(title) = &dlg.title {
		r = r.set_title(title);
	}
	if let Some(dir) = &dlg.directory {
		r = r.set_directory(dir);
	}
	if let Some(name) = &dlg.file_name {
		r = r.set_file_name(name);
	}
	for f in &dlg.filters {
		let exts: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
		r = r.add_filter(&f.name, &exts);
	}
	if let Some(parent) = &dlg.parent {
		r = r.set_parent(parent);
	}
	r
}

pub fn pick_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg).pick_file().map(PickedFile::from_path);
		cb(res);
	});
}

pub fn pick_files_async(dlg: FileDialog, cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg)
			.pick_files()
			.map(|list| list.into_iter().map(PickedFile::from_path).collect());
		cb(res);
	});
}

pub fn pick_folder_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg).pick_folder().map(PickedFile::from_path);
		cb(res);
	});
}

pub fn save_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg).save_file().map(PickedFile::from_path);
		cb(res);
	});
}

pub fn show_message_async(dlg: MessageDialog, cb: impl FnOnce(MessageResult) + Send + 'static) {
	std::thread::spawn(move || {
		let mut r = rfd::MessageDialog::new();
		if let Some(title) = &dlg.title {
			r = r.set_title(title);
		}
		if let Some(desc) = &dlg.description {
			r = r.set_description(desc);
		}
		r = r.set_level(match dlg.level {
			MessageLevel::Info => rfd::MessageLevel::Info,
			MessageLevel::Warning => rfd::MessageLevel::Warning,
			MessageLevel::Error => rfd::MessageLevel::Error,
		});
		r = r.set_buttons(match dlg.buttons {
			MessageButtons::Ok => rfd::MessageButtons::Ok,
			MessageButtons::OkCancel => rfd::MessageButtons::OkCancel,
			MessageButtons::YesNo => rfd::MessageButtons::YesNo,
			MessageButtons::YesNoCancel => rfd::MessageButtons::YesNoCancel,
		});
		if let Some(parent) = &dlg.parent {
			r = r.set_parent(parent);
		}
		let res = match r.show() {
			rfd::MessageDialogResult::Ok => MessageResult::Ok,
			rfd::MessageDialogResult::Cancel => MessageResult::Cancel,
			rfd::MessageDialogResult::Yes => MessageResult::Yes,
			rfd::MessageDialogResult::No => MessageResult::No,
			rfd::MessageDialogResult::Custom(_) => MessageResult::Ok,
		};
		cb(res);
	});
}
