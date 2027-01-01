// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! Keeps the screen on while nobody touches it.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Mutex, PoisonError};


/// The screen stays on, and does not lock by itself, for as long as this exists:
///
/// ```no_run
/// let awake = nimbus_platform::KeepAwake::new("Bedside clock");
/// // ...
/// drop(awake);
/// ```
///
/// There may be several at once, also from different parts of an application; the last one that goes lets the screen turn off
/// again. Where the system refuses, or has no such thing, nothing happens.
#[must_use = "the screen may turn off again as soon as this is dropped"]
pub struct KeepAwake(());

impl KeepAwake {
	/// Some desktops show the `reason` to the user.
	pub fn new(reason: &str) -> Self {
		#[cfg(not(target_arch = "wasm32"))]
		HOLDS.lock().unwrap_or_else(PoisonError::into_inner).add(|| system::Hold::new(reason));
		#[cfg(target_arch = "wasm32")]
		{
			let _ = reason;
			HOLDS.with_borrow_mut(|holds| holds.add(system::Hold::new));
		}
		Self(())
	}
}

impl Drop for KeepAwake {
	fn drop(&mut self) {
		#[cfg(not(target_arch = "wasm32"))]
		HOLDS.lock().unwrap_or_else(PoisonError::into_inner).remove();
		#[cfg(target_arch = "wasm32")]
		HOLDS.with_borrow_mut(Holds::remove);
	}
}


#[cfg(not(target_arch = "wasm32"))]
static HOLDS: Mutex<Holds<system::Hold>> = Mutex::new(Holds::NONE);
#[cfg(target_arch = "wasm32")]
thread_local!(static HOLDS: std::cell::RefCell<Holds<system::Hold>> = const { std::cell::RefCell::new(Holds::NONE) });

/// The system is asked once for all of them, with an `H` that ends it when it is dropped.
struct Holds<H> {
	count: usize,
	hold: Option<H>,
}

impl<H> Holds<H> {
	const NONE: Self = Self { count: 0, hold: None };

	fn add(&mut self, begin: impl FnOnce() -> H) {
		self.count += 1;
		self.hold.get_or_insert_with(begin);
	}

	fn remove(&mut self) {
		self.count -= 1;
		if self.count == 0 {
			self.hold = None;
		}
	}
}


#[cfg(target_os = "android")]
mod system {
	use crate::dialog::android::set_keep_screen_on;

	pub struct Hold;

	impl Hold {
		pub fn new(_reason: &str) -> Self {
			set_keep_screen_on(true);
			Self
		}
	}

	impl Drop for Hold {
		fn drop(&mut self) {
			set_keep_screen_on(false);
		}
	}
}

/// On a thread of its own: Windows ties it to the thread that asked, and the desktop may take a moment to answer.
#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
mod system {
	use std::sync::mpsc::{Receiver, Sender, channel};

	/// The thread ends with the channel.
	pub struct Hold(#[allow(dead_code)] Sender<()>);

	impl Hold {
		pub fn new(reason: &str) -> Self {
			let (hold, held) = channel();
			let reason = reason.to_owned();
			let keep = move || {
				if let Err(e) = keep_on(&reason, || wait_for_end(&held)) {
					nimbus_except::nimbus_warn!("Failed to keep the screen on: {e}");
				}
			};
			if let Err(e) = std::thread::Builder::new().name("keep-awake".into()).spawn(keep) {
				nimbus_except::nimbus_warn!("Failed to keep the screen on: {e}");
			}
			Self(hold)
		}
	}

	fn wait_for_end(held: &Receiver<()>) {
		// Nothing is ever sent.
		_ = held.recv();
	}

	/// Keeps the screen on until `wait` returns.
	#[cfg(target_os = "linux")]
	fn keep_on(reason: &str, wait: impl FnOnce()) -> zbus::Result<()> {
		use std::collections::HashMap;
		use zbus::blocking::{Connection, Proxy};
		use zbus::zvariant::{OwnedObjectPath, Value};

		/// Of the flags of the portal: not idle, which would turn off the screen.
		const IDLE: u32 = 8;

		let connection = Connection::session()?;
		let portal = "org.freedesktop.portal.Desktop";
		let inhibit = Proxy::new(&connection, portal, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Inhibit")?;
		let options = HashMap::from([("reason", Value::from(reason))]);
		if let Ok(request) = inhibit.call::<_, _, OwnedObjectPath>("Inhibit", &("", IDLE, options)) {
			wait();
			return Proxy::new(&connection, portal, request, "org.freedesktop.portal.Request")?.call("Close", &());
		}
		// Desktops without that portal.
		let name = "org.freedesktop.ScreenSaver";
		let screen = Proxy::new(&connection, name, "/org/freedesktop/ScreenSaver", name)?;
		let program = std::env::current_exe().ok().and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
		let cookie: u32 = screen.call("Inhibit", &(program.unwrap_or_default(), reason))?;
		wait();
		screen.call("UnInhibit", &(cookie,))
	}

	#[cfg(target_os = "windows")]
	fn keep_on(_reason: &str, wait: impl FnOnce()) -> std::io::Result<()> {
		const CONTINUOUS: u32 = 0x8000_0000;
		const SYSTEM_REQUIRED: u32 = 1;
		const DISPLAY_REQUIRED: u32 = 2;

		#[link(name = "kernel32")]
		unsafe extern "system" {
			fn SetThreadExecutionState(flags: u32) -> u32;
		}

		if unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM_REQUIRED | DISPLAY_REQUIRED) } == 0 {
			return Err(std::io::Error::last_os_error());
		}
		wait();
		unsafe { SetThreadExecutionState(CONTINUOUS) };
		Ok(())
	}

	#[cfg(target_os = "macos")]
	fn keep_on(reason: &str, wait: impl FnOnce()) -> Result<(), String> {
		use std::ffi::c_void;
		use std::ptr::null;

		const UTF8: u32 = 0x0800_0100;
		const ON: u32 = 255;

		#[link(name = "CoreFoundation", kind = "framework")]
		unsafe extern "C" {
			fn CFStringCreateWithBytes(allocator: *const c_void, bytes: *const u8, length: isize, encoding: u32, is_external: u8) -> *const c_void;
			fn CFRelease(object: *const c_void);
		}
		#[link(name = "IOKit", kind = "framework")]
		unsafe extern "C" {
			fn IOPMAssertionCreateWithName(kind: *const c_void, level: u32, name: *const c_void, id: *mut u32) -> i32;
			fn IOPMAssertionRelease(id: u32) -> i32;
		}

		let text = |text: &str| unsafe { CFStringCreateWithBytes(null(), text.as_ptr(), text.len() as isize, UTF8, 0) };
		let (kind, name) = (text("PreventUserIdleDisplaySleep"), text(reason));
		let mut id = 0;
		let result = if kind.is_null() || name.is_null() {
			Err("no text".to_owned())
		} else {
			match unsafe { IOPMAssertionCreateWithName(kind, ON, name, &mut id) } {
				0 => Ok(()),
				error => Err(format!("error {error:#x}")),
			}
		};
		for text in [kind, name] {
			if !text.is_null() {
				unsafe { CFRelease(text) };
			}
		}
		result?;
		wait();
		unsafe { IOPMAssertionRelease(id) };
		Ok(())
	}

	#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
	fn keep_on(_reason: &str, _wait: impl FnOnce()) -> Result<(), &'static str> {
		Err("not supported on this system")
	}
}

/// The Screen Wake Lock API. `web-sys` has it only as an unstable feature.
#[cfg(target_arch = "wasm32")]
mod system {
	use std::cell::{Cell, RefCell};

	use js_sys::{Function, Promise, Reflect};
	use wasm_bindgen::{JsCast, JsValue, closure::Closure};
	use wasm_bindgen_futures::{JsFuture, spawn_local};

	thread_local! {
		static IS_WANTED: Cell<bool> = const { Cell::new(false) };
		/// The browser has not answered yet.
		static IS_ASKED: Cell<bool> = const { Cell::new(false) };
		static LOCK: RefCell<Option<JsValue>> = const { RefCell::new(None) };
	}

	pub struct Hold;

	impl Hold {
		pub fn new() -> Self {
			IS_WANTED.set(true);
			watch_page();
			ask();
			Self
		}
	}

	impl Drop for Hold {
		fn drop(&mut self) {
			IS_WANTED.set(false);
			if let Some(lock) = LOCK.take() {
				_ = call(&lock, "release", &[]);
			}
		}
	}

	/// The browser takes the lock away when the page is hidden, and does not give it back.
	fn watch_page() {
		thread_local!(static IS_WATCHED: Cell<bool> = const { Cell::new(false) });
		let Some(document) = web_sys::window().and_then(|window| window.document()) else { return };
		if IS_WATCHED.replace(true) {
			return;
		}
		let page = document.clone();
		let changed = Closure::<dyn FnMut()>::new(move || {
			if !page.hidden() && IS_WANTED.get() {
				ask();
			}
		});
		_ = document.add_event_listener_with_callback("visibilitychange", changed.as_ref().unchecked_ref());
		changed.forget();
	}

	fn ask() {
		if IS_ASKED.replace(true) {
			return;
		}
		spawn_local(async {
			let result = request().await;
			IS_ASKED.set(false);
			match result {
				Ok(lock) if IS_WANTED.get() => _ = LOCK.replace(Some(lock)),
				Ok(lock) => _ = call(&lock, "release", &[]),
				Err(e) => nimbus_except::nimbus_warn!("Failed to keep the screen on: {e:?}"),
			}
		});
	}

	async fn request() -> Result<JsValue, JsValue> {
		let navigator = web_sys::window().ok_or("there is no page")?.navigator();
		let locks = Reflect::get(&navigator, &"wakeLock".into())?;
		if locks.is_undefined() {
			return Err("the browser cannot do it, or the page is not secure".into());
		}
		JsFuture::from(call(&locks, "request", &["screen".into()])?.dyn_into::<Promise>()?).await
	}

	fn call(object: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
		let method: Function = Reflect::get(object, &method.into())?.dyn_into()?;
		method.apply(object, &args.iter().collect())
	}
}


#[cfg(test)]
mod tests {
	use super::Holds;
	use std::cell::Cell;

	#[test]
	fn the_screen_may_turn_off_when_the_last_one_is_gone() {
		struct Hold<'a>(&'a Cell<i32>);
		impl Drop for Hold<'_> {
			fn drop(&mut self) {
				self.0.set(self.0.get() - 1);
			}
		}

		let held = Cell::new(0);
		let begin = || {
			held.set(held.get() + 1);
			Hold(&held)
		};
		let mut holds = Holds::NONE;
		holds.add(begin);
		holds.add(begin);
		assert_eq!(held.get(), 1, "the system is asked once");
		holds.remove();
		assert_eq!(held.get(), 1, "the other one still wants it");
		holds.remove();
		assert_eq!(held.get(), 0);
		holds.add(begin);
		assert_eq!(held.get(), 1, "and once more later");
	}
}
