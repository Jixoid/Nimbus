// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::{Arc, Mutex};
use std::time::SystemTime;


/// A cross-platform native OS notification.
#[derive(Clone, Debug)]
pub struct Notification {
	pub id: u32,
	pub title: String,
	pub body: String,
	pub channel_id: String,
	pub channel_name: String,
	pub silent: bool,
	/// Stays until it is cancelled.
	pub pinned: bool,
	/// From 0 to 1.
	pub progress: Option<f32>,
	/// When what it is about ends. On Android it counts down to it by itself, also while the application sleeps.
	pub countdown_to: Option<SystemTime>,
	/// A few letters for the status bar, if it is a live one.
	pub live: Option<String>,
	/// The ids and labels of its buttons.
	pub actions: Vec<(String, String)>,
}

impl Notification {
	pub fn new(title: impl Into<String>) -> Self {
		Self {
			id: 1,
			title: title.into(),
			body: String::new(),
			channel_id: "nimbus_default".to_string(),
			channel_name: "General".to_string(),
			silent: false,
			pinned: false,
			progress: None,
			countdown_to: None,
			live: None,
			actions: Vec::new(),
		}
	}

	pub fn id(mut self, id: u32) -> Self {
		self.id = id;
		self
	}

	pub fn body(mut self, body: impl Into<String>) -> Self {
		self.body = body.into();
		self
	}

	pub fn channel(mut self, id: impl Into<String>, name: impl Into<String>) -> Self {
		self.channel_id = id.into();
		self.channel_name = name.into();
		self
	}

	pub fn silent(mut self, silent: bool) -> Self {
		self.silent = silent;
		self
	}

	pub fn pinned(mut self, pinned: bool) -> Self {
		self.pinned = pinned;
		self
	}

	/// From 0 to 1.
	pub fn progress(mut self, progress: f32) -> Self {
		self.progress = Some(progress.clamp(0.0, 1.0));
		self
	}

	pub fn countdown_to(mut self, end: SystemTime) -> Self {
		self.countdown_to = Some(end);
		self
	}

	/// Asks for a place in the status bar and on the lock screen, which Android 16 calls a live update, and pins it. It is for
	/// what goes on right now and that the user started. `short_text` is at most seven letters, or empty to show the
	/// countdown.
	pub fn live(mut self, short_text: impl Into<String>) -> Self {
		self.live = Some(short_text.into());
		self.pinned = true;
		self
	}

	/// A button. What it does is up to [`set_notification_handler`].
	pub fn action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
		self.actions.push((id.into(), label.into()));
		self
	}

	/// Takes the place of the one with the same [`id`](Self::id). An error on Windows, where there are none yet.
	pub fn show(&self) -> Result<(), String> {
		#[cfg(target_os = "android")]
		return crate::dialog::android::show_notification(self);

		#[cfg(target_os = "linux")]
		return linux::show(self);

		#[cfg(target_arch = "wasm32")]
		return web::show(self);

		#[cfg(not(any(target_os = "android", target_os = "linux", target_arch = "wasm32")))]
		Err("Notifications are not supported on this system".into())
	}
}

type Handler = Arc<dyn Fn(u32, &str) + Send + Sync>;

static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

/// What the buttons of notifications do, while the application runs. It gets the ids of the notification and of the action, on
/// any thread. Browsers show no buttons.
pub fn set_notification_handler(handler: impl Fn(u32, &str) + Send + Sync + 'static) {
	*HANDLER.lock().unwrap() = Some(Arc::new(handler));
	#[cfg(target_os = "linux")]
	linux::listen();
}

#[cfg(any(target_os = "android", target_os = "linux"))]
pub(crate) fn dispatch_notification_action(id: u32, action: &str) {
	// Not held while it runs, as it may set another one.
	let handler = HANDLER.lock().unwrap().clone();
	if let Some(handler) = handler {
		handler(id, action);
	}
}

pub fn cancel_notification(id: u32) {
	#[cfg(target_os = "android")]
	crate::dialog::android::cancel_notification(id);

	#[cfg(target_os = "linux")]
	linux::cancel(id);

	#[cfg(target_arch = "wasm32")]
	web::cancel(id);

	#[cfg(not(any(target_os = "android", target_os = "linux", target_arch = "wasm32")))]
	let _ = id;
}


#[cfg(target_arch = "wasm32")]
mod web {
	use std::cell::RefCell;
	use std::collections::HashMap;

	use nimbus_except::*;
	use wasm_bindgen::JsValue;
	use wasm_bindgen_futures::{JsFuture, spawn_local};
	use web_sys::{NotificationOptions, NotificationPermission};

	use super::Notification;

	thread_local!(static SHOWN: RefCell<HashMap<u32, web_sys::Notification>> = RefCell::default());

	pub fn show(notification: &Notification) -> Result<(), String> {
		match web_sys::Notification::permission() {
			NotificationPermission::Granted => open(notification).map_err(|e| format!("The browser showed no notification: {e:?}")),
			NotificationPermission::Denied => Err("The browser does not allow notifications for this page".into()),
			_ => {
				let asked = web_sys::Notification::request_permission().map_err(|e| format!("The browser has no notifications: {e:?}"))?;
				let notification = notification.clone();
				spawn_local(async move {
					let _ = JsFuture::from(asked).await;
					if web_sys::Notification::permission() == NotificationPermission::Granted
						&& let Err(e) = open(&notification)
					{
						nimbus_warn!("The browser showed no notification: {e:?}");
					}
				});
				Ok(())
			}
		}
	}

	fn open(notification: &Notification) -> Result<(), JsValue> {
		let options = NotificationOptions::new();
		options.set_body(&notification.body);
		options.set_tag(&notification.id.to_string());
		options.set_silent(Some(notification.silent));
		let shown = web_sys::Notification::new_with_options(&notification.title, &options)?;
		SHOWN.with_borrow_mut(|all| all.insert(notification.id, shown));
		Ok(())
	}

	pub fn cancel(id: u32) {
		if let Some(shown) = SHOWN.with_borrow_mut(|all| all.remove(&id)) {
			shown.close();
		}
	}
}


#[cfg(target_os = "linux")]
mod linux {
	use std::collections::HashMap;
	use std::sync::{LazyLock, Mutex};

	use zbus::blocking::Connection;
	use zbus::zvariant::Value;

	use super::Notification;

	/// The ids that the server gave, by those of the application. The ids of the server are shared by all applications.
	static SHOWN: LazyLock<Mutex<HashMap<u32, u32>>> = LazyLock::new(Mutex::default);

	fn app_name() -> String {
		let path = std::env::current_exe().ok();
		path.and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())).unwrap_or_default()
	}

	pub fn show(notif: &Notification) -> Result<(), String> {
		let conn = Connection::session().map_err(|e| format!("D-Bus session unavailable: {e}"))?;
		let actions: Vec<&str> = notif.actions.iter().flat_map(|(id, label)| [id.as_str(), label.as_str()]).collect();
		let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
		if notif.silent {
			hints.insert("suppress-sound", Value::from(true));
		}
		if let Some(progress) = notif.progress {
			hints.insert("value", Value::from((progress * 100.0).round() as i32));
		}
		// Never, or when the server thinks it is time.
		let expires = if notif.pinned { 0i32 } else { -1 };
		// Held until the answer, or two at once with the same id would both be new.
		let mut shown = SHOWN.lock().unwrap();
		let replaced = shown.get(&notif.id).copied().unwrap_or(0);
		let id: u32 = conn
			.call_method(
				Some("org.freedesktop.Notifications"),
				"/org/freedesktop/Notifications",
				Some("org.freedesktop.Notifications"),
				"Notify",
				&(app_name(), replaced, "", notif.title.as_str(), notif.body.as_str(), actions, hints, expires),
			)
			.map_err(|e| format!("Notify call failed: {e}"))?
			.body()
			.deserialize()
			.map_err(|e| format!("Notify reply decode failed: {e}"))?;
		shown.insert(notif.id, id);
		Ok(())
	}

	/// Waits for presses of buttons, on a thread of its own.
	pub fn listen() {
		static LISTENING: std::sync::Once = std::sync::Once::new();
		LISTENING.call_once(|| {
			std::thread::spawn(|| {
				if let Err(e) = wait_for_actions() {
					nimbus_except::nimbus_warn!("The buttons of notifications do nothing: {e}");
				}
			});
		});
	}

	fn wait_for_actions() -> zbus::Result<()> {
		let rule = zbus::MatchRule::builder()
			.msg_type(zbus::message::Type::Signal)
			.interface("org.freedesktop.Notifications")?
			.member("ActionInvoked")?
			.build();
		for message in zbus::blocking::MessageIterator::for_match_rule(rule, &Connection::session()?, None)? {
			let (server_id, action): (u32, String) = message?.body().deserialize()?;
			// All applications hear of it.
			let id = SHOWN.lock().unwrap().iter().find(|(_, shown)| **shown == server_id).map(|(id, _)| *id);
			if let Some(id) = id {
				super::dispatch_notification_action(id, &action);
			}
		}
		Ok(())
	}

	pub fn cancel(id: u32) {
		let Some(id) = SHOWN.lock().unwrap().remove(&id) else { return };
		let Ok(conn) = Connection::session() else { return };
		let _ = conn.call_method(
			Some("org.freedesktop.Notifications"),
			"/org/freedesktop/Notifications",
			Some("org.freedesktop.Notifications"),
			"CloseNotification",
			&(id,),
		);
	}
}
