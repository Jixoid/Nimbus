// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! What a page needs around the canvas of a window.

use std::cell::Cell;
use std::sync::Mutex;

use wasm_bindgen::prelude::*;
use web_sys::{ClipboardEvent, HtmlCanvasElement, KeyboardEvent};

use nimbus_except::*;

use crate::ime::{ImeEvent, push_ime_event};


/// The element that the first window draws to.
pub const CANVAS_ID: &str = "nimbus";

/// Pages may read the clipboard only while the user pastes, so what they paste is kept here.
static CLIPBOARD: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn clipboard_text() -> Option<String> {
	CLIPBOARD.lock().unwrap().clone()
}

pub(crate) fn set_clipboard_text(text: String) {
	// Pages without HTTPS have no clipboard; reading the property gives `undefined` there.
	if let Some(navigator) = web_sys::window().map(|w| w.navigator())
		&& js_sys::Reflect::get(&navigator, &"clipboard".into()).is_ok_and(|c| !c.is_undefined())
	{
		let written = wasm_bindgen_futures::JsFuture::from(navigator.clipboard().write_text(&text));
		wasm_bindgen_futures::spawn_local(async move {
			if let Err(e) = written.await {
				nimbus_warn!("The browser did not take the copied text: {e:?}");
			}
		});
	}
	*CLIPBOARD.lock().unwrap() = Some(text);
}

pub(crate) fn open_url(url: &str) -> bool {
	let opened = web_sys::window().map(|w| w.open_with_url_and_target(url, "_blank"));
	matches!(opened, Some(Ok(Some(_))))
}

/// Shows in the page why there is no application.
pub fn show_error(text: &str) {
	web_sys::console::error_1(&text.into());
	let shown = (|| {
		let document = web_sys::window()?.document()?;
		let element = document.create_element("p").ok()?;
		element.set_text_content(Some(text));
		element
			.set_attribute(
				"style",
				"position: fixed; inset: 0 0 auto; margin: 0; padding: 16px; font: 16px system-ui, sans-serif; color: #fff; background: #a22",
			)
			.ok()?;
		document.body()?.append_child(&element).ok()
	})();
	if shown.is_none() {
		nimbus_warn!("There is no page for the message");
	}
}

pub(crate) fn run_later(delay: std::time::Duration, f: impl FnOnce() + 'static) {
	let millis = i32::try_from(delay.as_millis()).unwrap_or(i32::MAX);
	let f = Closure::once_into_js(f);
	let started = web_sys::window().map(|w| w.set_timeout_with_callback_and_timeout_and_arguments_0(f.unchecked_ref(), millis));
	if !matches!(started, Some(Ok(_))) {
		nimbus_warn!("The browser has no timer");
	}
}

pub(crate) fn is_apple() -> bool {
	thread_local!(static APPLE: bool = web_sys::window()
		.and_then(|w| w.navigator().platform().ok())
		.is_some_and(|p| ["Mac", "iPhone", "iPad"].iter().any(|name| p.starts_with(name))));
	APPLE.with(|apple| *apple)
}

/// The canvas of a new window: first the one of the page with the id [`CANVAS_ID`], then new ones.
/// The second value tells whether the page decides about its size.
pub(crate) fn new_canvas() -> Result<(HtmlCanvasElement, bool), String> {
	thread_local!(static TAKEN: Cell<bool> = const { Cell::new(false) });

	let fail = |e: JsValue| format!("Failed to make a canvas: {e:?}");
	let document = web_sys::window().and_then(|w| w.document()).ok_or("There is no page")?;
	let first = !TAKEN.replace(true);
	let canvas: HtmlCanvasElement = match document.get_element_by_id(CANVAS_ID).filter(|_| first) {
		Some(element) => element
			.dyn_into()
			.map_err(|_| format!("The element \"{CANVAS_ID}\" is not a canvas"))?,
		None => {
			let canvas = document.create_element("canvas").map_err(fail)?;
			let place = if first {
				"position: fixed; inset: 0; width: 100%; height: 100%"
			} else {
				"position: fixed; top: 10%; left: 50%; transform: translateX(-50%); box-shadow: 0 8px 32px #0008"
			};
			canvas.set_attribute("style", place).map_err(fail)?;
			document.body().ok_or("The page has no body")?.append_child(&canvas).map_err(fail)?;
			canvas.unchecked_into()
		}
	};
	let style = canvas.style();
	style.set_property("outline", "none").map_err(fail)?;
	style.set_property("touch-action", "none").map_err(fail)?;
	listen(&canvas).map_err(fail)?;
	Ok((canvas, first))
}

/// Keys that developers need in the browser, which would else be the window's.
fn is_for_browser(event: &KeyboardEvent) -> bool {
	let command = event.ctrl_key() || event.meta_key();
	match event.key().to_ascii_lowercase().as_str() {
		"f5" | "f11" | "f12" => true,
		"r" => command && !event.alt_key(),
		"i" | "j" => command && event.shift_key(),
		_ => false,
	}
}

fn is_paste(event: &KeyboardEvent) -> bool {
	let command = if is_apple() { event.meta_key() } else { event.ctrl_key() };
	command && !event.alt_key() && event.key().eq_ignore_ascii_case("v")
}

/// Winit takes every key from the browser. The keys above never get to it, so that the browser still reloads and pastes.
fn listen(canvas: &HtmlCanvasElement) -> Result<(), JsValue> {
	let window = web_sys::window().ok_or("there is no page")?;

	let target = canvas.clone();
	let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
		if event.target().as_ref() == Some(target.as_ref()) && (is_for_browser(&event) || is_paste(&event)) {
			event.stop_propagation();
		}
	});
	for name in ["keydown", "keyup"] {
		window.add_event_listener_with_callback_and_bool(name, keys.as_ref().unchecked_ref(), true)?;
	}
	keys.forget();

	let target = canvas.clone();
	let paste = Closure::<dyn FnMut(ClipboardEvent)>::new(move |event: ClipboardEvent| {
		let focused = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element());
		if focused.as_ref() != Some(target.as_ref()) {
			return;
		}
		if let Some(text) = event
			.clipboard_data()
			.and_then(|data| data.get_data("text/plain").ok())
			.filter(|text| !text.is_empty())
		{
			*CLIPBOARD.lock().unwrap() = Some(text);
		}
		event.prevent_default();
		push_ime_event(ImeEvent::Paste);
	});
	window.add_event_listener_with_callback("paste", paste.as_ref().unchecked_ref())?;
	paste.forget();
	Ok(())
}
