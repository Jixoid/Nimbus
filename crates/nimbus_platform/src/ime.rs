// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Mutex, OnceLock};


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ImeInputType {
	Text = 0,
	Integer = 1,
	Decimal = 2,
	/// The keyboard neither learns nor suggests what is typed.
	Password = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeState {
	pub input_type: ImeInputType,
	pub text: String,
	pub sel_start: usize,
	pub sel_end: usize,
}

pub fn utf8_to_utf16_offset(text: &str, byte_idx: usize) -> usize {
	let clamped = byte_idx.min(text.len());
	let mut idx = clamped;
	while idx > 0 && !text.is_char_boundary(idx) {
		idx -= 1;
	}
	text[..idx].encode_utf16().count()
}

pub fn utf16_to_utf8_offset(text: &str, utf16_idx: usize) -> usize {
	let mut units = 0usize;
	for (byte_idx, ch) in text.char_indices() {
		if units >= utf16_idx {
			return byte_idx;
		}
		units += ch.len_utf16();
	}
	text.len()
}

/// What a pen that writes over text asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PenGestureKind {
	/// Scribbled over.
	Delete,
	/// Circled.
	Select,
	/// Without a text, the caret goes there.
	Insert,
	/// Takes the space at a place away, or puts one there.
	JoinOrSplit,
	RemoveSpace,
}

#[derive(Clone, Debug)]
pub enum ImeEvent {
	/// `area` is where the text starts and where it ends in pixels: left, top, right and bottom of each.
	Gesture { kind: PenGestureKind, area: [f32; 8], by_word: bool, text: String },
	Commit(String),
	Key(String),
	SetSelection { start: usize, end: usize },
	/// Chosen in the panel for text; `None` when the system closed it.
	TextPanel(Option<crate::text_panel::TextAction>),
	/// The browser pasted; the text is in the clipboard now.
	Paste,
}

static IME_QUEUE: OnceLock<Mutex<Vec<ImeEvent>>> = OnceLock::new();

fn queue() -> &'static Mutex<Vec<ImeEvent>> {
	IME_QUEUE.get_or_init(|| Mutex::new(Vec::new()))
}

type Waker = Box<dyn Fn() + Send + Sync>;

static WAKER: Mutex<Option<Waker>> = Mutex::new(None);

/// Called after every pushed event, so that a sleeping event loop sees it.
pub fn set_ime_waker(waker: impl Fn() + Send + Sync + 'static) {
	*WAKER.lock().unwrap() = Some(Box::new(waker));
}

pub fn push_ime_event(ev: ImeEvent) {
	queue().lock().unwrap().push(ev);
	wake_event_loop();
}

pub(crate) fn wake_event_loop() {
	if let Some(waker) = &*WAKER.lock().unwrap() {
		waker();
	}
}

pub fn drain_ime_events() -> Vec<ImeEvent> {
	let mut q = queue().lock().unwrap();
	std::mem::take(&mut *q)
}

pub fn has_pending_ime_events() -> bool {
	!queue().lock().unwrap().is_empty()
}

pub fn show_soft_keyboard(input_type: ImeInputType) {
	#[cfg(target_os = "android")]
	crate::dialog::android::show_soft_keyboard(input_type as i32);
	#[cfg(not(target_os = "android"))]
	let _ = input_type;
}

/// Whether a pen can write into text fields.
pub fn can_handwrite() -> bool {
	#[cfg(target_os = "android")]
	return crate::dialog::android::can_handwrite();
	#[cfg(not(target_os = "android"))]
	false
}

/// The line that the pen draws right now becomes text in the focused field, whose `area` is in pixels: left, top, right,
/// bottom. The system cancels the pen then.
pub fn start_handwriting(input_type: ImeInputType, area: [i32; 4]) {
	#[cfg(target_os = "android")]
	crate::dialog::android::start_handwriting(input_type as i32, area);
	#[cfg(not(target_os = "android"))]
	let _ = (input_type, area);
}

pub fn hide_soft_keyboard() {
	#[cfg(target_os = "android")]
	crate::dialog::android::hide_soft_keyboard();
}

pub fn update_ime_state(text: &str, sel_start: usize, sel_end: usize) {
	#[cfg(target_os = "android")]
	crate::dialog::android::update_ime_state(text, sel_start as i32, sel_end as i32);
	#[cfg(not(target_os = "android"))]
	let _ = (text, sel_start, sel_end);
}

pub fn set_soft_keyboard_visible(visible: bool) {
	if visible {
		show_soft_keyboard(ImeInputType::Text);
	} else {
		hide_soft_keyboard();
	}
}
