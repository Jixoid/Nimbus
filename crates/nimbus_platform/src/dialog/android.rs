// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JFloatArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{JNIEnv, JavaVM, NativeMethod};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use nimbus_except::*;

use crate::location::Location;

use super::{FileDialog, FileFilter, MessageButtons, MessageDialog, MessageResult, PickedFile, read_all, write_all};


/// A content URI.
#[derive(Clone, Debug)]
pub(crate) struct Place(String);

impl Place {
	pub fn from_uri(uri: String) -> Self {
		Self(uri)
	}

	pub fn path(&self) -> Option<&Path> {
		None
	}

	pub fn uri(&self) -> &str {
		&self.0
	}

	pub fn open_read(&self) -> io::Result<File> {
		open_content_fd(&self.0, "r")
	}

	pub fn open_write(&self) -> io::Result<File> {
		open_content_fd(&self.0, "wt")
	}

	pub fn read(&self) -> io::Result<Vec<u8>> {
		read_all(self.open_read()?)
	}

	pub fn write(&self, _name: &str, data: &[u8]) -> io::Result<()> {
		write_all(self.open_write()?, data)
	}

	pub fn persist_permission(&self, write: bool) -> io::Result<()> {
		take_persistable_permission(&self.0, write)
	}

	pub fn list_children(&self) -> io::Result<Vec<PickedFile>> {
		list_tree_children(&self.0)
	}
}

/// Dialogs belong to the activity here.
pub(crate) struct Parent;

impl Parent {
	pub fn of(_window: &(impl HasWindowHandle + HasDisplayHandle)) -> Option<Self> {
		None
	}
}


struct AndroidContext {
	vm: JavaVM,
	activity: GlobalRef,
}

enum PendingCallback {
	SingleFile(Box<dyn FnOnce(Option<PickedFile>) + Send>),
	MultiFile(Box<dyn FnOnce(Option<Vec<PickedFile>>) + Send>),
	Message(Box<dyn FnOnce(MessageResult) + Send>),
	Permission(Box<dyn FnOnce(Vec<(String, bool)>) + Send>),
	Location(Box<dyn FnOnce(Option<Location>) + Send>),
}

static ANDROID_CTX: OnceLock<AndroidContext> = OnceLock::new();
static NEXT_REQ_ID: AtomicI64 = AtomicI64::new(1);
static PENDING: OnceLock<Mutex<HashMap<i64, PendingCallback>>> = OnceLock::new();

fn pending_map() -> &'static Mutex<HashMap<i64, PendingCallback>> {
	PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Not in place: a callback that runs while the map is locked could not start another request.
fn take_pending(request_id: i64) -> Option<PendingCallback> {
	pending_map().lock().unwrap().remove(&request_id)
}

pub fn init(vm_ptr: *mut c_void, activity_ptr: *mut c_void) {
	if ANDROID_CTX.get().is_some() || vm_ptr.is_null() || activity_ptr.is_null() {
		return;
	}

	let vm = match unsafe { JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) } {
		Ok(vm) => vm,
		Err(e) => {
			nimbus_warn!("Failed to wrap Android JavaVM: {e}");
			return;
		}
	};

	let activity_global = {
		let mut env = match vm.attach_current_thread() {
			Ok(env) => env,
			Err(e) => {
				nimbus_warn!("Failed to attach Android JNI thread: {e}");
				return;
			}
		};

		let activity_local = unsafe { JObject::from_raw(activity_ptr as jni::sys::jobject) };
		let activity_global = match env.new_global_ref(&activity_local) {
			Ok(g) => g,
			Err(e) => {
				nimbus_warn!("Failed to create GlobalRef for Android Activity: {e}");
				std::mem::forget(activity_local);
				return;
			}
		};
		std::mem::forget(activity_local);

		if let Ok(cls) = env.get_object_class(&activity_global) {
			let natives = [
				NativeMethod {
					name: "nativeOnMessageResult".into(),
					sig: "(JI)V".into(),
					fn_ptr: native_on_message_result as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnFileResult".into(),
					sig: "(J[Ljava/lang/String;[Ljava/lang/String;)V".into(),
					fn_ptr: native_on_file_result as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnImeCommit".into(),
					sig: "(Ljava/lang/String;)V".into(),
					fn_ptr: native_on_ime_commit as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnImeKey".into(),
					sig: "(Ljava/lang/String;)V".into(),
					fn_ptr: native_on_ime_key as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnImeSetSelection".into(),
					sig: "(II)V".into(),
					fn_ptr: native_on_ime_set_selection as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnImeGesture".into(),
					sig: "(I[FZLjava/lang/String;)V".into(),
					fn_ptr: native_on_ime_gesture as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnTextPanel".into(),
					sig: "(I)V".into(),
					fn_ptr: native_on_text_panel as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnInsets".into(),
					sig: "(IIIIIIIII)V".into(),
					fn_ptr: native_on_insets as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnAnimationScale".into(),
					sig: "(F)V".into(),
					fn_ptr: native_on_animation_scale as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnPermissionResult".into(),
					sig: "(J[Ljava/lang/String;[Z)V".into(),
					fn_ptr: native_on_permission_result as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnLocation".into(),
					sig: "(JZDDF)V".into(),
					fn_ptr: native_on_location as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnBackStarted".into(),
					sig: "(FFI)V".into(),
					fn_ptr: native_on_back_started as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnBackProgressed".into(),
					sig: "(FFI)V".into(),
					fn_ptr: native_on_back_progressed as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnBackCommitted".into(),
					sig: "()V".into(),
					fn_ptr: native_on_back_committed as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnBackCancelled".into(),
					sig: "()V".into(),
					fn_ptr: native_on_back_cancelled as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnMediaAction".into(),
					sig: "(IJ)V".into(),
					fn_ptr: native_on_media_action as *mut c_void,
				},
				NativeMethod {
					name: "nativeOnNotificationAction".into(),
					sig: "(ILjava/lang/String;)V".into(),
					fn_ptr: native_on_notification_action as *mut c_void,
				},
			];
			if let Err(e) = env.register_native_methods(&cls, &natives) {
				nimbus_warn!("Failed to register NimbusActivity native methods (using plain NativeActivity?): {e}");
				let _ = env.exception_clear();
			} else {
				for start in ["startInsets", "startAnimationScale"] {
					if let Err(e) = env.call_method(&activity_global, start, "()V", &[]) {
						let _ = env.exception_clear();
						nimbus_warn!("Failed to call {start}: {e}");
					}
				}
			}
		}

		activity_global
	};

	let _ = ANDROID_CTX.set(AndroidContext {
		vm,
		activity: activity_global,
	});
}

extern "system" fn native_on_message_result(_env: JNIEnv<'_>, _class: JClass<'_>, request_id: jlong, result_code: jint) {
	let cb = take_pending(request_id);
	if let Some(PendingCallback::Message(f)) = cb {
		let res = match result_code {
			1 => MessageResult::Ok,
			2 => MessageResult::Yes,
			3 => MessageResult::No,
			_ => MessageResult::Cancel,
		};
		f(res);
	}
}

extern "system" fn native_on_file_result(
	mut env: JNIEnv<'_>,
	_class: JClass<'_>,
	request_id: jlong,
	uris_arr: JObjectArray<'_>,
	names_arr: JObjectArray<'_>,
) {
	let cb = take_pending(request_id);
	let Some(cb) = cb else {
		return;
	};

	let mut files = Vec::new();
	if !uris_arr.is_null() {
		let len = env.get_array_length(&uris_arr).unwrap_or(0);
		for i in 0..len {
			let uri_obj = match env.get_object_array_element(&uris_arr, i) {
				Ok(o) => o,
				Err(_) => continue,
			};
			let uri: String = match env.get_string(&JString::from(uri_obj)) {
				Ok(s) => s.into(),
				Err(_) => continue,
			};
			let name = if !names_arr.is_null() {
				env
					.get_object_array_element(&names_arr, i)
					.ok()
					.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from))
					.unwrap_or_else(|| uri.clone())
			} else {
				uri.clone()
			};
			let is_dir = uri.contains("/tree/") && !uri.contains("/document/");
			files.push(PickedFile { place: Place(uri), name, is_dir });
		}
	}

	match cb {
		PendingCallback::SingleFile(f) => f(files.into_iter().next()),
		PendingCallback::MultiFile(f) => f(if files.is_empty() { None } else { Some(files) }),
		PendingCallback::Message(_) | PendingCallback::Permission(_) | PendingCallback::Location(_) => {}
	}
}

fn ext_to_mime(ext: &str) -> &'static str {
	match ext.to_ascii_lowercase().as_str() {
		"png" => "image/png",
		"jpg" | "jpeg" => "image/jpeg",
		"webp" => "image/webp",
		"json" => "application/json",
		"txt" | "md" | "log" => "text/plain",
		"xml" => "application/xml",
		"zip" => "application/zip",
		"pdf" => "application/pdf",
		_ => "*/*",
	}
}

fn collect_mime_types(filters: &[FileFilter]) -> Vec<&'static str> {
	let mut mimes = Vec::new();
	for f in filters {
		for ext in &f.extensions {
			let m = ext_to_mime(ext);
			if !mimes.contains(&m) {
				mimes.push(m);
			}
		}
	}
	if mimes.is_empty() {
		mimes.push("*/*");
	}
	mimes
}

pub fn pick_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	open_document_picker(dlg, false, PendingCallback::SingleFile(Box::new(cb)));
}

pub fn pick_files_async(dlg: FileDialog, cb: impl FnOnce(Option<Vec<PickedFile>>) + Send + 'static) {
	open_document_picker(dlg, true, PendingCallback::MultiFile(Box::new(cb)));
}

fn open_document_picker(dlg: FileDialog, multiple: bool, cb: PendingCallback) {
	let Some(ctx) = ANDROID_CTX.get() else {
		match cb {
			PendingCallback::SingleFile(f) => f(None),
			PendingCallback::MultiFile(f) => f(None),
			PendingCallback::Message(_) | PendingCallback::Permission(_) | PendingCallback::Location(_) => {}
		}
		return;
	};

	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map().lock().unwrap().insert(req_id, cb);

	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		let title = env.new_string(dlg.title.as_deref().unwrap_or("Select File"))?;
		let mimes = collect_mime_types(&dlg.filters);
		let string_cls = env.find_class("java/lang/String")?;
		let empty_str = env.new_string("")?;
		let mime_arr = env.new_object_array(mimes.len() as i32, string_cls, &empty_str)?;
		for (i, m) in mimes.iter().enumerate() {
			let s = env.new_string(*m)?;
			env.set_object_array_element(&mime_arr, i as i32, s)?;
		}
		env.call_method(
			&ctx.activity,
			"openFilePicker",
			"(JLjava/lang/String;Z[Ljava/lang/String;)V",
			&[
				(req_id as jlong).into(),
				(&title).into(),
				jni::sys::JNI_TRUE.min(if multiple { 1 } else { 0 }).into(),
				(&mime_arr).into(),
			],
		)?;
		Ok(())
	})();

	if let Err(e) = call_res {
		nimbus_warn!("Failed to launch Android file picker: {e}");
		if let Some(cb) = take_pending(req_id) {
			match cb {
				PendingCallback::SingleFile(f) => f(None),
				PendingCallback::MultiFile(f) => f(None),
				PendingCallback::Message(_) | PendingCallback::Permission(_) | PendingCallback::Location(_) => {}
			}
		}
	}
}

pub fn pick_folder_async(_dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	let Some(ctx) = ANDROID_CTX.get() else {
		cb(None);
		return;
	};

	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map()
		.lock()
		.unwrap()
		.insert(req_id, PendingCallback::SingleFile(Box::new(cb)));

	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		env.call_method(&ctx.activity, "openFolderPicker", "(J)V", &[(req_id as jlong).into()])?;
		Ok(())
	})();

	if let Err(e) = call_res {
		nimbus_warn!("Failed to launch Android folder picker: {e}");
		if let Some(PendingCallback::SingleFile(f)) = take_pending(req_id) {
			f(None);
		}
	}
}

pub fn save_file_async(dlg: FileDialog, cb: impl FnOnce(Option<PickedFile>) + Send + 'static) {
	let Some(ctx) = ANDROID_CTX.get() else {
		cb(None);
		return;
	};

	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map()
		.lock()
		.unwrap()
		.insert(req_id, PendingCallback::SingleFile(Box::new(cb)));

	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		let name = env.new_string(dlg.file_name.as_deref().unwrap_or("untitled"))?;
		let mimes = collect_mime_types(&dlg.filters);
		let mime = env.new_string(mimes[0])?;
		env.call_method(
			&ctx.activity,
			"saveFilePicker",
			"(JLjava/lang/String;Ljava/lang/String;)V",
			&[(req_id as jlong).into(), (&name).into(), (&mime).into()],
		)?;
		Ok(())
	})();

	if let Err(e) = call_res {
		nimbus_warn!("Failed to launch Android save picker: {e}");
		if let Some(PendingCallback::SingleFile(f)) = take_pending(req_id) {
			f(None);
		}
	}
}

pub fn show_message_async(dlg: MessageDialog, cb: impl FnOnce(MessageResult) + Send + 'static) {
	let Some(ctx) = ANDROID_CTX.get() else {
		cb(MessageResult::Cancel);
		return;
	};

	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map().lock().unwrap().insert(req_id, PendingCallback::Message(Box::new(cb)));

	let buttons_mode: jint = match dlg.buttons {
		MessageButtons::Ok => 0,
		MessageButtons::OkCancel => 1,
		MessageButtons::YesNo => 2,
		MessageButtons::YesNoCancel => 3,
	};

	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		let title = env.new_string(dlg.title.as_deref().unwrap_or(""))?;
		let desc = env.new_string(dlg.description.as_deref().unwrap_or(""))?;
		env.call_method(
			&ctx.activity,
			"showAlertDialog",
			"(JLjava/lang/String;Ljava/lang/String;I)V",
			&[(req_id as jlong).into(), (&title).into(), (&desc).into(), buttons_mode.into()],
		)?;
		Ok(())
	})();

	if let Err(e) = call_res {
		nimbus_warn!("Failed to launch Android AlertDialog: {e}");
		if let Some(PendingCallback::Message(f)) = take_pending(req_id) {
			f(MessageResult::Cancel);
		}
	}
}

pub fn open_content_fd(uri: &str, mode: &str) -> io::Result<std::fs::File> {
	let ctx = ANDROID_CTX
		.get()
		.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Android context not initialized"))?;
	let mut env = ctx
		.vm
		.attach_current_thread()
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI attach failed: {e}")))?;

	let j_uri = env
		.new_string(uri)
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI string failed: {e}")))?;
	let j_mode = env
		.new_string(mode)
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI string failed: {e}")))?;

	let fd = env
		.call_method(
			&ctx.activity,
			"openContentFd",
			"(Ljava/lang/String;Ljava/lang/String;)I",
			&[(&j_uri).into(), (&j_mode).into()],
		)
		.and_then(|v| v.i())
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("openContentFd failed: {e}")))?;

	if fd < 0 {
		return Err(io::Error::new(
			io::ErrorKind::PermissionDenied,
			format!("Failed to open Android content URI: {uri}"),
		));
	}

	Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

extern "system" fn native_on_ime_commit(mut env: JNIEnv<'_>, _class: JClass<'_>, text: JString<'_>) {
	if !text.is_null()
		&& let Ok(s) = env.get_string(&text)
	{
		crate::ime::push_ime_event(crate::ime::ImeEvent::Commit(s.into()));
	}
}

extern "system" fn native_on_ime_key(mut env: JNIEnv<'_>, _class: JClass<'_>, key_name: JString<'_>) {
	if !key_name.is_null()
		&& let Ok(s) = env.get_string(&key_name)
	{
		crate::ime::push_ime_event(crate::ime::ImeEvent::Key(s.into()));
	}
}

extern "system" fn native_on_ime_set_selection(_env: JNIEnv<'_>, _class: JClass<'_>, start: jint, end: jint) {
	crate::ime::push_ime_event(crate::ime::ImeEvent::SetSelection {
		start: start.max(0) as usize,
		end: end.max(0) as usize,
	});
}

extern "system" fn native_on_ime_gesture(
	mut env: JNIEnv<'_>,
	_class: JClass<'_>,
	kind: jint,
	area: JFloatArray<'_>,
	by_word: jboolean,
	text: JString<'_>,
) {
	use crate::ime::{ImeEvent, PenGestureKind, push_ime_event};
	let kind = match kind {
		0 => PenGestureKind::Delete,
		1 => PenGestureKind::Select,
		2 => PenGestureKind::Insert,
		3 => PenGestureKind::JoinOrSplit,
		_ => PenGestureKind::RemoveSpace,
	};
	let mut values = [0.0; 8];
	if env.get_float_array_region(&area, 0, &mut values).is_err() {
		return;
	}
	let text = env.get_string(&text).map(Into::into).unwrap_or_default();
	push_ime_event(ImeEvent::Gesture { kind, area: values, by_word: by_word != 0, text });
}

extern "system" fn native_on_text_panel(_env: JNIEnv<'_>, _class: JClass<'_>, action: jint) {
	use crate::text_panel::TextAction;
	let action = match action {
		0 => Some(TextAction::Cut),
		1 => Some(TextAction::Copy),
		2 => Some(TextAction::Paste),
		3 => Some(TextAction::SelectAll),
		_ => None,
	};
	crate::ime::push_ime_event(crate::ime::ImeEvent::TextPanel(action));
}

pub fn set_text_panel(panel: Option<crate::text_panel::TextPanel>) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	let result = match panel {
		Some(panel) => {
			let items = [panel.can_cut, panel.can_copy, panel.can_paste, panel.can_select_all];
			let items = items.iter().enumerate().fold(0, |bits, (i, can)| bits | i32::from(*can) << i);
			let [left, top, right, bottom] = panel.area.map(Into::into);
			env.call_method(&ctx.activity, "showTextPanel", "(IIIII)V", &[items.into(), left, top, right, bottom])
		}
		None => env.call_method(&ctx.activity, "hideTextPanel", "()V", &[]),
	};
	if let Err(e) = result {
		nimbus_warn!("Failed to change the text panel: {e}");
	}
}

pub(crate) fn play_haptic(kind: i32) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "playHaptic", "(I)V", &[kind.into()])
	{
		nimbus_warn!("Failed to vibrate: {e}");
	}
}

pub(crate) fn set_keep_screen_on(on: bool) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "setKeepScreenOn", "(Z)V", &[on.into()])
	{
		nimbus_warn!("Failed to call setKeepScreenOn: {e}");
	}
}

pub fn clipboard_text() -> Option<String> {
	let ctx = ANDROID_CTX.get()?;
	let mut env = ctx.vm.attach_current_thread().ok()?;
	let text = env.call_method(&ctx.activity, "clipboardText", "()Ljava/lang/String;", &[]).and_then(|v| v.l());
	match text {
		Ok(text) if text.is_null() => None,
		Ok(text) => env.get_string(&JString::from(text)).ok().map(Into::into),
		Err(e) => {
			let _ = env.exception_clear();
			nimbus_warn!("Failed to read the clipboard: {e}");
			None
		}
	}
}

pub fn set_clipboard_text(text: &str) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	let Ok(text) = env.new_string(text) else { return };
	if let Err(e) = env.call_method(&ctx.activity, "setClipboardText", "(Ljava/lang/String;)V", &[(&text).into()]) {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to write the clipboard: {e}");
	}
}

extern "system" fn native_on_animation_scale(_env: JNIEnv<'_>, _class: JClass<'_>, scale: jni::sys::jfloat) {
	crate::animation::set_system_animation_scale(scale);
}

#[allow(clippy::too_many_arguments)]
extern "system" fn native_on_insets(
	_env: JNIEnv<'_>,
	_class: JClass<'_>,
	left: jint,
	top: jint,
	right: jint,
	bottom: jint,
	keyboard: jint,
	top_left: jint,
	top_right: jint,
	bottom_right: jint,
	bottom_left: jint,
) {
	crate::insets::set_system_insets(crate::insets::SystemInsets {
		bars: nimbus_math::Insets::new(left as f32, top as f32, right as f32, bottom as f32),
		keyboard: keyboard as f32,
		corners: [top_left, top_right, bottom_right, bottom_left].map(|r| r as f32),
	});
}

pub fn set_dark_bar_icons(dark: bool) {
	let Some(ctx) = ANDROID_CTX.get() else {
		return;
	};
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "setDarkBarIcons", "(Z)V", &[dark.into()])
	{
		nimbus_warn!("Failed to call setDarkBarIcons: {e}");
		let _ = env.exception_clear();
	}
}

pub fn set_secure(secure: bool) {
	let Some(ctx) = ANDROID_CTX.get() else {
		return;
	};
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "setSecure", "(Z)V", &[secure.into()])
	{
		nimbus_warn!("Failed to call setSecure: {e}");
		let _ = env.exception_clear();
	}
}

pub fn show_soft_keyboard(input_type: i32) {
	let Some(ctx) = ANDROID_CTX.get() else {
		return;
	};
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "showSoftKeyboard", "(I)V", &[input_type.into()])
	{
		nimbus_warn!("Failed to call showSoftKeyboard: {e}");
	}
}

/// Whether the keyboard app reads what a pen writes.
pub fn can_handwrite() -> bool {
	let Some(ctx) = ANDROID_CTX.get() else { return false };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return false };
	env.call_method(&ctx.activity, "canHandwrite", "()Z", &[]).and_then(|value| value.z()).unwrap_or_else(|e| {
		nimbus_warn!("Failed to call canHandwrite: {e}");
		false
	})
}

/// `area` is the text field in pixels: left, top, right, bottom.
pub fn start_handwriting(input_type: i32, area: [i32; 4]) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	let [left, top, right, bottom] = area.map(Into::into);
	if let Err(e) = env.call_method(&ctx.activity, "startHandwriting", "(IIIII)V", &[input_type.into(), left, top, right, bottom]) {
		nimbus_warn!("Failed to call startHandwriting: {e}");
	}
}

pub fn hide_soft_keyboard() {
	let Some(ctx) = ANDROID_CTX.get() else {
		return;
	};
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "hideSoftKeyboard", "()V", &[])
	{
		nimbus_warn!("Failed to call hideSoftKeyboard: {e}");
	}
}

pub fn update_ime_state(text: &str, sel_start: i32, sel_end: i32) {
	let Some(ctx) = ANDROID_CTX.get() else {
		return;
	};
	let Ok(mut env) = ctx.vm.attach_current_thread() else {
		return;
	};
	let Ok(j_text) = env.new_string(text) else {
		return;
	};
	if let Err(e) = env.call_method(
		&ctx.activity,
		"updateImeState",
		"(Ljava/lang/String;II)V",
		&[(&j_text).into(), sel_start.into(), sel_end.into()],
	) {
		nimbus_warn!("Failed to call updateImeState: {e}");
	}
}

pub fn take_persistable_permission(uri: &str, write: bool) -> io::Result<()> {
	let ctx = ANDROID_CTX
		.get()
		.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Android context not initialized"))?;
	let mut env = ctx
		.vm
		.attach_current_thread()
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI attach failed: {e}")))?;

	let j_uri = env
		.new_string(uri)
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI string failed: {e}")))?;

	let ok = env
		.call_method(
			&ctx.activity,
			"takePersistablePermission",
			"(Ljava/lang/String;Z)Z",
			&[(&j_uri).into(), jni::sys::JNI_TRUE.min(if write { 1 } else { 0 }).into()],
		)
		.and_then(|v| v.z())
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("takePersistablePermission failed: {e}")))?;

	if !ok {
		return Err(io::Error::new(
			io::ErrorKind::PermissionDenied,
			format!("Failed to persist URI permission for {uri}"),
		));
	}
	Ok(())
}

pub fn list_tree_children(tree_uri: &str) -> io::Result<Vec<PickedFile>> {
	let ctx = ANDROID_CTX
		.get()
		.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Android context not initialized"))?;
	let mut env = ctx
		.vm
		.attach_current_thread()
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI attach failed: {e}")))?;

	let j_uri = env
		.new_string(tree_uri)
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("JNI string failed: {e}")))?;

	let arr_obj = env
		.call_method(
			&ctx.activity,
			"listTreeChildren",
			"(Ljava/lang/String;)[Ljava/lang/String;",
			&[(&j_uri).into()],
		)
		.and_then(|v| v.l())
		.map_err(|e| io::Error::new(io::ErrorKind::Other, format!("listTreeChildren failed: {e}")))?;

	let arr = JObjectArray::from(arr_obj);
	let len = env.get_array_length(&arr).unwrap_or(0);
	let mut out = Vec::new();
	let mut i = 0;
	while i + 2 < len {
		let u = env
			.get_object_array_element(&arr, i)
			.ok()
			.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from));
		let n = env
			.get_object_array_element(&arr, i + 1)
			.ok()
			.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from));
		let d = env
			.get_object_array_element(&arr, i + 2)
			.ok()
			.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from));
		if let (Some(uri), Some(name)) = (u, n) {
			let is_dir = d.as_deref() == Some("1");
			out.push(PickedFile { place: Place(uri), name, is_dir });
		}
		i += 3;
	}
	Ok(out)
}

extern "system" fn native_on_permission_result(
	mut env: JNIEnv<'_>,
	_class: JClass<'_>,
	request_id: jlong,
	perms_arr: JObjectArray<'_>,
	granted_arr: jni::objects::JBooleanArray<'_>,
) {
	let cb = take_pending(request_id);
	let Some(PendingCallback::Permission(f)) = cb else {
		return;
	};
	let mut results = Vec::new();
	if !perms_arr.is_null() && !granted_arr.is_null() {
		let len = env.get_array_length(&perms_arr).unwrap_or(0).max(0) as usize;
		let mut flags = vec![0u8; len];
		let _ = env.get_boolean_array_region(&granted_arr, 0, &mut flags);
		for (i, flag) in flags.into_iter().enumerate() {
			if let Ok(obj) = env.get_object_array_element(&perms_arr, i as i32)
				&& let Ok(name) = env.get_string(&JString::from(obj))
			{
				results.push((String::from(name), flag != 0));
			}
		}
	}
	f(results);
}

pub fn has_permission(permission: &str) -> bool {
	let Some(ctx) = ANDROID_CTX.get() else {
		return false;
	};
	let Ok(mut env) = ctx.vm.attach_current_thread() else {
		return false;
	};
	let Ok(j_perm) = env.new_string(permission) else {
		return false;
	};
	env.call_method(&ctx.activity, "hasPermission", "(Ljava/lang/String;)Z", &[(&j_perm).into()])
		.and_then(|v| v.z())
		.unwrap_or_else(|e| {
			let _ = env.exception_clear();
			nimbus_warn!("Failed to call hasPermission: {e}");
			false
		})
}

pub fn request_permissions_async(permissions: &[&str], cb: impl FnOnce(Vec<(String, bool)>) + Send + 'static) {
	let Some(ctx) = ANDROID_CTX.get() else {
		cb(permissions.iter().map(|p| ((*p).to_string(), false)).collect());
		return;
	};
	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map()
		.lock()
		.unwrap()
		.insert(req_id, PendingCallback::Permission(Box::new(cb)));

	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		let string_cls = env.find_class("java/lang/String")?;
		let empty = env.new_string("")?;
		let arr = env.new_object_array(permissions.len() as i32, string_cls, &empty)?;
		for (i, p) in permissions.iter().enumerate() {
			let s = env.new_string(*p)?;
			env.set_object_array_element(&arr, i as i32, s)?;
		}
		env.call_method(
			&ctx.activity,
			"requestPermissionsNative",
			"(J[Ljava/lang/String;)V",
			&[(req_id as jlong).into(), (&arr).into()],
		)?;
		Ok(())
	})();

	if let Err(e) = call_res {
		nimbus_warn!("Failed to request permissions: {e}");
		if let Some(PendingCallback::Permission(f)) = take_pending(req_id) {
			f(permissions.iter().map(|p| ((*p).to_string(), false)).collect());
		}
	}
}

pub(crate) fn open_url(url: &str) -> bool {
	let Some(ctx) = ANDROID_CTX.get() else { return false };
	let call = || -> jni::errors::Result<bool> {
		let mut env = ctx.vm.attach_current_thread()?;
		let url = env.new_string(url)?;
		env.call_method(&ctx.activity, "openUrl", "(Ljava/lang/String;)Z", &[(&url).into()])?.z()
	};
	call().unwrap_or(false)
}

/// The permission has to be there already.
pub(crate) fn request_location(cb: impl FnOnce(Option<Location>) + Send + 'static) {
	let Some(ctx) = ANDROID_CTX.get() else {
		cb(None);
		return;
	};
	let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
	pending_map().lock().unwrap().insert(req_id, PendingCallback::Location(Box::new(cb)));
	let call_res = (|| -> jni::errors::Result<()> {
		let mut env = ctx.vm.attach_current_thread()?;
		env.call_method(&ctx.activity, "requestLocation", "(J)V", &[(req_id as jlong).into()])?;
		Ok(())
	})();
	if let Err(e) = call_res {
		nimbus_warn!("Failed to ask for the location: {e}");
		if let Some(PendingCallback::Location(f)) = take_pending(req_id) {
			f(None);
		}
	}
}

extern "system" fn native_on_location(
	_env: JNIEnv<'_>,
	_class: JClass<'_>,
	request_id: jlong,
	is_known: jboolean,
	latitude: jni::sys::jdouble,
	longitude: jni::sys::jdouble,
	accuracy_m: jni::sys::jfloat,
) {
	let cb = take_pending(request_id);
	if let Some(PendingCallback::Location(f)) = cb {
		f((is_known != 0).then_some(Location {
			latitude,
			longitude,
			accuracy_m,
		}));
	}
}

extern "system" fn native_on_back_started(_env: JNIEnv<'_>, _class: JClass<'_>, progress: jni::sys::jfloat, y: jni::sys::jfloat, edge: jint) {
	crate::back::push_back_event(crate::back::BackEvent::Started {
		progress,
		y,
		edge: crate::back::BackEdge::from_android(edge),
	});
}

extern "system" fn native_on_back_progressed(_env: JNIEnv<'_>, _class: JClass<'_>, progress: jni::sys::jfloat, y: jni::sys::jfloat, edge: jint) {
	crate::back::push_back_event(crate::back::BackEvent::Progressed {
		progress,
		y,
		edge: crate::back::BackEdge::from_android(edge),
	});
}

extern "system" fn native_on_back_committed(_env: JNIEnv<'_>, _class: JClass<'_>) {
	crate::back::push_back_event(crate::back::BackEvent::Committed);
}

extern "system" fn native_on_back_cancelled(_env: JNIEnv<'_>, _class: JClass<'_>) {
	crate::back::push_back_event(crate::back::BackEvent::Cancelled);
}

pub fn set_back_intercept(enabled: bool) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	if let Err(e) = env.call_method(&ctx.activity, "setBackIntercept", "(Z)V", &[enabled.into()]) {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to call setBackIntercept: {e}");
	}
}

extern "system" fn native_on_notification_action(mut env: JNIEnv<'_>, _class: JClass<'_>, id: jint, action: JString<'_>) {
	if let Ok(action) = env.get_string(&action).map(String::from) {
		crate::notification::dispatch_notification_action(id as u32, &action);
	}
}

fn string_array<'a>(env: &mut JNIEnv<'a>, texts: &[&str]) -> jni::errors::Result<JObjectArray<'a>> {
	let array = env.new_object_array(texts.len() as i32, "java/lang/String", JObject::null())?;
	for (i, text) in texts.iter().enumerate() {
		let text = env.new_string(text)?;
		env.set_object_array_element(&array, i as i32, text)?;
	}
	Ok(array)
}

pub fn show_notification(notif: &crate::notification::Notification) -> Result<(), String> {
	let ctx = ANDROID_CTX
		.get()
		.ok_or_else(|| "Android context not initialized".to_string())?;
	let mut env = ctx.vm.attach_current_thread().map_err(|e| format!("JNI attach failed: {e}"))?;
	let j_cid = env.new_string(&notif.channel_id).map_err(|e| e.to_string())?;
	let j_cname = env.new_string(&notif.channel_name).map_err(|e| e.to_string())?;
	let j_title = env.new_string(&notif.title).map_err(|e| e.to_string())?;
	let j_body = env.new_string(&notif.body).map_err(|e| e.to_string())?;
	let j_short = env.new_string(notif.live.as_deref().unwrap_or_default()).map_err(|e| e.to_string())?;
	let ids: Vec<&str> = notif.actions.iter().map(|(id, _)| id.as_str()).collect();
	let labels: Vec<&str> = notif.actions.iter().map(|(_, label)| label.as_str()).collect();
	let j_ids = string_array(&mut env, &ids).map_err(|e| e.to_string())?;
	let j_labels = string_array(&mut env, &labels).map_err(|e| e.to_string())?;
	let end = notif.countdown_to.and_then(|end| end.duration_since(std::time::UNIX_EPOCH).ok());
	env.call_method(
		&ctx.activity,
		"showNotification",
		"(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZIJZLjava/lang/String;[Ljava/lang/String;[Ljava/lang/String;)V",
		&[
			(notif.id as jint).into(),
			(&j_cid).into(),
			(&j_cname).into(),
			(&j_title).into(),
			(&j_body).into(),
			notif.silent.into(),
			notif.pinned.into(),
			notif.progress.map_or(-1, |progress| (progress * 100.0).round() as jint).into(),
			end.map_or(0, |end| end.as_millis() as jlong).into(),
			notif.live.is_some().into(),
			(&j_short).into(),
			(&j_ids).into(),
			(&j_labels).into(),
		],
	)
	.map_err(|e| {
		let _ = env.exception_clear();
		format!("showNotification failed: {e}")
	})?;
	Ok(())
}

pub fn cancel_notification(id: u32) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	if let Err(e) = env.call_method(&ctx.activity, "cancelNotification", "(I)V", &[(id as jint).into()]) {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to call cancelNotification: {e}");
	}
}

extern "system" fn native_on_media_action(_env: JNIEnv<'_>, _class: JClass<'_>, kind: jint, seek_ms: jlong) {
	use crate::media::{MediaAction, dispatch_media_action};
	let action = match kind {
		0 => MediaAction::Play,
		1 => MediaAction::Pause,
		2 => MediaAction::Toggle,
		3 => MediaAction::Next,
		4 => MediaAction::Previous,
		5 => MediaAction::Stop,
		6 => MediaAction::Seek(std::time::Duration::from_millis(seek_ms.max(0) as u64)),
		_ => return,
	};
	dispatch_media_action(action);
}

pub fn media_set_metadata(meta: &crate::media::MediaMetadata) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	let Ok(j_title) = env.new_string(&meta.title) else { return };
	let Ok(j_artist) = env.new_string(&meta.artist) else { return };
	let Ok(j_album) = env.new_string(&meta.album) else { return };
	let dur_ms = meta.duration.map(|d| d.as_millis() as jlong).unwrap_or(-1);

	let art_arr = if let Some(art) = &meta.artwork
		&& art.width > 0
		&& art.height > 0
		&& art.rgba.len() == (art.width as usize) * (art.height as usize) * 4
	{
		let mut argb = Vec::with_capacity((art.width as usize) * (art.height as usize));
		let mut p = 0;
		while p + 3 < art.rgba.len() {
			let r = art.rgba[p] as i32;
			let g = art.rgba[p + 1] as i32;
			let b = art.rgba[p + 2] as i32;
			let a = art.rgba[p + 3] as i32;
			argb.push((a << 24) | (r << 16) | (g << 8) | b);
			p += 4;
		}
		match env.new_int_array(argb.len() as i32) {
			Ok(arr) => {
				let _ = env.set_int_array_region(&arr, 0, &argb);
				Some((arr, art.width as jint, art.height as jint))
			}
			Err(_) => None,
		}
	} else {
		None
	};

	let res = if let Some((arr, w, h)) = art_arr {
		env.call_method(
			&ctx.activity,
			"mediaSetMetadata",
			"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J[III)V",
			&[(&j_title).into(), (&j_artist).into(), (&j_album).into(), dur_ms.into(), (&arr).into(), w.into(), h.into()],
		)
	} else {
		let null_obj = JObject::null();
		env.call_method(
			&ctx.activity,
			"mediaSetMetadata",
			"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J[III)V",
			&[(&j_title).into(), (&j_artist).into(), (&j_album).into(), dur_ms.into(), (&null_obj).into(), 0i32.into(), 0i32.into()],
		)
	};
	if let Err(e) = res {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to call mediaSetMetadata: {e}");
	}
}

pub fn media_set_playback(state: crate::media::MediaPlaybackState, position: std::time::Duration) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	let code: jint = match state {
		crate::media::MediaPlaybackState::Stopped => 0,
		crate::media::MediaPlaybackState::Playing => 1,
		crate::media::MediaPlaybackState::Paused => 2,
	};
	let pos_ms = position.as_millis() as jlong;
	if let Err(e) = env.call_method(&ctx.activity, "mediaSetPlayback", "(IJ)V", &[code.into(), pos_ms.into()]) {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to call mediaSetPlayback: {e}");
	}
}

pub fn media_set_active(active: bool) {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	let Ok(mut env) = ctx.vm.attach_current_thread() else { return };
	if let Err(e) = env.call_method(&ctx.activity, "mediaSetActive", "(Z)V", &[active.into()]) {
		let _ = env.exception_clear();
		nimbus_warn!("Failed to call mediaSetActive: {e}");
	}
}
