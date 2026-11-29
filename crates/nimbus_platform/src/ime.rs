/*
	This file is part of QAOS

	This file is licensed under the GNU General Public License version 3 (GPL3).

	You should have received a copy of the GNU General Public License
	along with QAOS. If not, see <https://www.gnu.org/licenses/>.

	Copyright (c) 2025-2026 by Kadir Aydın.
*/


use std::sync::{Mutex, OnceLock};


#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ImeInputType {
	Text = 0,
	Integer = 1,
	Decimal = 2,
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

#[derive(Clone, Debug)]
pub enum ImeEvent {
	Commit(String),
	Key(String),
	SetSelection { start: usize, end: usize },
}

static IME_QUEUE: OnceLock<Mutex<Vec<ImeEvent>>> = OnceLock::new();

fn queue() -> &'static Mutex<Vec<ImeEvent>> {
	IME_QUEUE.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn push_ime_event(ev: ImeEvent) {
	queue().lock().unwrap().push(ev);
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
