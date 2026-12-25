// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JFloatArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{JNIEnv, JavaVM, NativeMethod};

use nimbus_except::*;

use super::{FileDialog, FileFilter, MessageButtons, MessageDialog, MessageResult, PickedFile};


struct AndroidContext {
	vm: JavaVM,
	activity: GlobalRef,
}

enum PendingCallback {
	SingleFile(Box<dyn FnOnce(Option<PickedFile>) + Send>),
	MultiFile(Box<dyn FnOnce(Option<Vec<PickedFile>>) + Send>),
	Message(Box<dyn FnOnce(MessageResult) + Send>),
}

static ANDROID_CTX: OnceLock<AndroidContext> = OnceLock::new();
static NEXT_REQ_ID: AtomicI64 = AtomicI64::new(1);
static PENDING: OnceLock<Mutex<HashMap<i64, PendingCallback>>> = OnceLock::new();

fn pending_map() -> &'static Mutex<HashMap<i64, PendingCallback>> {
	PENDING.get_or_init(|| Mutex::new(HashMap::new()))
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
					sig: "(IIIII)V".into(),
					fn_ptr: native_on_insets as *mut c_void,
				},
			];
			if let Err(e) = env.register_native_methods(&cls, &natives) {
				nimbus_warn!("Failed to register NimbusActivity native methods (using plain NativeActivity?): {e}");
				let _ = env.exception_clear();
			} else if let Err(e) = env.call_method(&activity_global, "startInsets", "()V", &[]) {
				nimbus_warn!("Failed to ask for the window insets: {e}");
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
	let cb = pending_map().lock().unwrap().remove(&(request_id as i64));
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
	let cb = pending_map().lock().unwrap().remove(&(request_id as i64));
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
			files.push(PickedFile::from_android(uri, name));
		}
	}

	match cb {
		PendingCallback::SingleFile(f) => f(files.into_iter().next()),
		PendingCallback::MultiFile(f) => f(if files.is_empty() { None } else { Some(files) }),
		PendingCallback::Message(_) => {}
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
			PendingCallback::Message(_) => {}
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
		if let Some(cb) = pending_map().lock().unwrap().remove(&req_id) {
			match cb {
				PendingCallback::SingleFile(f) => f(None),
				PendingCallback::MultiFile(f) => f(None),
				PendingCallback::Message(_) => {}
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
		if let Some(PendingCallback::SingleFile(f)) = pending_map().lock().unwrap().remove(&req_id) {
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
		if let Some(PendingCallback::SingleFile(f)) = pending_map().lock().unwrap().remove(&req_id) {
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
		if let Some(PendingCallback::Message(f)) = pending_map().lock().unwrap().remove(&req_id) {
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

pub fn vibrate_for_hold() {
	let Some(ctx) = ANDROID_CTX.get() else { return };
	if let Ok(mut env) = ctx.vm.attach_current_thread()
		&& let Err(e) = env.call_method(&ctx.activity, "vibrateForHold", "()V", &[])
	{
		nimbus_warn!("Failed to call vibrateForHold: {e}");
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

extern "system" fn native_on_insets(
	_env: JNIEnv<'_>,
	_class: JClass<'_>,
	left: jint,
	top: jint,
	right: jint,
	bottom: jint,
	keyboard: jint,
) {
	crate::insets::set_system_insets(crate::insets::SystemInsets {
		bars: nimbus_math::Insets::new(left as f32, top as f32, right as f32, bottom as f32),
		keyboard: keyboard as f32,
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
	while i + 1 < len {
		let u = env
			.get_object_array_element(&arr, i)
			.ok()
			.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from));
		let n = env
			.get_object_array_element(&arr, i + 1)
			.ok()
			.and_then(|o| env.get_string(&JString::from(o)).ok().map(String::from));
		if let (Some(uri), Some(name)) = (u, n) {
			out.push(PickedFile::from_android(uri, name));
		}
		i += 2;
	}
	Ok(out)
}
