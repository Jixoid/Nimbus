// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::Arc;

use js_sys::{Array, Promise, Uint8Array};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, Document, HtmlAnchorElement, HtmlDialogElement, HtmlElement, HtmlInputElement, Url};

use nimbus_except::*;

use super::{FileDialog, MessageButtons, MessageDialog, MessageLevel, MessageResult, PickedFile};


/// The content of a file, as pages get no place they could open again.
#[derive(Clone)]
pub(crate) struct Place(Arc<[u8]>);

impl std::fmt::Debug for Place {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "Place({} bytes)", self.0.len())
	}
}

impl Place {
	pub fn path(&self) -> Option<&Path> {
		None
	}

	pub fn uri(&self) -> &str {
		""
	}

	pub fn open_read(&self) -> io::Result<File> {
		Err(unsupported("a browser has no files to open; use `PickedFile::read`"))
	}

	pub fn open_write(&self) -> io::Result<File> {
		Err(unsupported("a browser has no files to open; use `PickedFile::write`"))
	}

	pub fn read(&self) -> io::Result<Vec<u8>> {
		Ok(self.0.to_vec())
	}

	pub fn write(&self, name: &str, data: &[u8]) -> io::Result<()> {
		download(name, data).map_err(|e| io::Error::other(format!("the download did not start: {e:?}")))
	}

	pub fn persist_permission(&self, _write: bool) -> io::Result<()> {
		Ok(())
	}

	pub fn list_children(&self) -> io::Result<Vec<PickedFile>> {
		Err(unsupported("a browser does not show its folders"))
	}
}

fn unsupported(why: &str) -> io::Error {
	io::Error::new(io::ErrorKind::Unsupported, why)
}

/// Dialogs belong to the page here.
pub(crate) struct Parent;

impl Parent {
	pub fn of(_window: &(impl HasWindowHandle + HasDisplayHandle)) -> Option<Self> {
		None
	}
}


fn document() -> Result<Document, JsValue> {
	web_sys::window()
		.and_then(|w| w.document())
		.ok_or_else(|| "there is no page".into())
}

fn download(name: &str, data: &[u8]) -> Result<(), JsValue> {
	let blob = Blob::new_with_u8_array_sequence(&Array::of1(&Uint8Array::from(data)))?;
	let url = Url::create_object_url_with_blob(&blob)?;
	let link: HtmlAnchorElement = document()?.create_element("a")?.unchecked_into();
	link.set_href(&url);
	link.set_download(name);
	link.click();
	Url::revoke_object_url(&url)
}

/// Waits for the first of these events.
async fn next_event(target: &web_sys::EventTarget, names: &[&str]) -> Result<JsValue, JsValue> {
	let mut added = Ok(());
	let promise = Promise::new(&mut |resolve, _| {
		added = names
			.iter()
			.try_for_each(|name| target.add_event_listener_with_callback(name, &resolve));
	});
	added?;
	JsFuture::from(promise).await
}

/// None if the dialog was closed without a choice.
async fn choose_files(dlg: FileDialog, multiple: bool) -> Result<Option<Vec<PickedFile>>, JsValue> {
	let input: HtmlInputElement = document()?.create_element("input")?.unchecked_into();
	input.set_type("file");
	input.set_multiple(multiple);
	let extensions: Vec<String> = dlg.filters.iter().flat_map(|f| &f.extensions).map(|e| format!(".{e}")).collect();
	if !extensions.iter().any(|e| e == ".*") {
		input.set_accept(&extensions.join(","));
	}

	let answer = next_event(&input, &["change", "cancel"]);
	input.click();
	answer.await?;

	let mut picked = Vec::new();
	if let Some(files) = input.files() {
		for file in (0..files.length()).filter_map(|i| files.get(i)) {
			let data = JsFuture::from(file.array_buffer()).await?;
			picked.push(PickedFile {
				place: Place(Uint8Array::new(&data).to_vec().into()),
				name: file.name(),
				is_dir: false,
			});
		}
	}
	Ok((!picked.is_empty()).then_some(picked))
}

fn choose_files_async(dlg: FileDialog, multiple: bool, cb: impl FnOnce(Option<Vec<PickedFile>>) + 'static) {
	spawn_local(async move {
		cb(choose_files(dlg, multiple).await.unwrap_or_else(|e| {
			nimbus_warn!("Could not open the chosen file: {e:?}");
			None
		}));
	});
}

pub fn pick_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	choose_files_async(dlg, false, |files| cb(files.and_then(|files| files.into_iter().next())));
}

pub fn pick_files_async(dlg: FileDialog, cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static) {
	choose_files_async(dlg, true, cb);
}

pub fn pick_folder_async(_dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	nimbus_warn!("A browser does not show its folders");
	cb(None);
}

/// The browser asks for the place when the file is written.
pub fn save_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	cb(Some(PickedFile {
		place: Place(Arc::from([])),
		name: dlg.file_name.unwrap_or_else(|| "untitled".into()),
		is_dir: false,
	}));
}

/// Escape closes the dialog like "Cancel" does.
async fn show_message(dlg: MessageDialog) -> Result<MessageResult, JsValue> {
	let document = document()?;
	let dialog: HtmlDialogElement = document.create_element("dialog")?.unchecked_into();
	let add = |tag: &str, text: &str| -> Result<HtmlElement, JsValue> {
		let element: HtmlElement = document.create_element(tag)?.unchecked_into();
		element.set_text_content(Some(text));
		dialog.append_child(&element)?;
		Ok(element)
	};
	dialog.set_attribute(
		"style",
		"color-scheme: light dark; font-family: system-ui, sans-serif; max-width: 28rem; border-radius: 12px",
	)?;
	dialog.set_attribute("role", if dlg.level == MessageLevel::Info { "dialog" } else { "alertdialog" })?;
	if let Some(title) = &dlg.title {
		add("h3", title)?.set_attribute("style", "margin: 0")?;
	}
	if let Some(description) = &dlg.description {
		add("p", description)?.set_attribute("style", "white-space: pre-wrap")?;
	}

	let own = nimbus_i18n::own;
	let ok = (own("nimbus-ok", "OK"), MessageResult::Ok);
	let cancel = (own("nimbus-cancel", "Cancel"), MessageResult::Cancel);
	let yes = (own("nimbus-yes", "Yes"), MessageResult::Yes);
	let no = (own("nimbus-no", "No"), MessageResult::No);
	let buttons = match dlg.buttons {
		MessageButtons::Ok => vec![ok],
		MessageButtons::OkCancel => vec![ok, cancel],
		MessageButtons::YesNo => vec![yes, no],
		MessageButtons::YesNoCancel => vec![yes, no, cancel],
	};
	let form = add("form", "")?;
	form.set_attribute("method", "dialog")?;
	form.set_attribute("style", "display: flex; gap: 8px; justify-content: end")?;
	for (index, (label, _)) in buttons.iter().enumerate() {
		let button = document.create_element("button")?;
		button.set_text_content(Some(label));
		button.set_attribute("value", &index.to_string())?;
		button.set_attribute("style", "padding: 6px 16px")?;
		form.append_child(&button)?;
	}

	document.body().ok_or("the page has no body")?.append_child(&dialog)?;
	let closed = next_event(&dialog, &["close"]);
	dialog.show_modal()?;
	closed.await?;
	dialog.remove();
	let chosen = dialog.return_value();
	let chosen = chosen.parse::<usize>().ok().and_then(|index| buttons.get(index));
	Ok(chosen.map_or(MessageResult::Cancel, |(_, result)| *result))
}

pub fn show_message_async(dlg: MessageDialog, cb: impl FnOnce(MessageResult) + Send + 'static) {
	spawn_local(async move {
		cb(show_message(dlg).await.unwrap_or_else(|e| {
			nimbus_warn!("Could not show the message: {e:?}");
			MessageResult::Cancel
		}));
	});
}
