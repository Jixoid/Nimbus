/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};

use super::{
	FileDialog, MessageButtons, MessageDialog, MessageLevel, MessageResult, PickedFile, RawParent,
};


impl HasWindowHandle for RawParent {
	fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
		Ok(unsafe { WindowHandle::borrow_raw(self.window) })
	}
}

impl HasDisplayHandle for RawParent {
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
		let res = build_rfd_file_dialog(&dlg)
			.pick_file()
			.map(PickedFile::from_path);
		cb(res);
	});
}

pub fn pick_files_async(
	dlg: FileDialog,
	cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static,
) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg)
			.pick_files()
			.map(|list| list.into_iter().map(PickedFile::from_path).collect());
		cb(res);
	});
}

pub fn pick_folder_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg)
			.pick_folder()
			.map(PickedFile::from_path);
		cb(res);
	});
}

pub fn save_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	std::thread::spawn(move || {
		let res = build_rfd_file_dialog(&dlg)
			.save_file()
			.map(PickedFile::from_path);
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
