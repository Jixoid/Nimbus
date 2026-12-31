// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! How fast the user wants animations to be, as set for the whole system.

use std::sync::atomic::{AtomicU32, Ordering};


static SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

/// How long animations take, compared to normal: 0.5 is twice as fast, and 0 means that there are none. 1 where the system has
/// no such setting.
pub fn system_animation_scale() -> f32 {
	f32::from_bits(SCALE.load(Ordering::Relaxed))
}

#[cfg_attr(not(any(target_os = "android", target_os = "linux")), allow(dead_code))]
pub(crate) fn set_system_animation_scale(scale: f32) {
	if scale.is_finite() {
		SCALE.store(scale.clamp(0.0, 10.0).to_bits(), Ordering::Relaxed);
	}
}

/// Keeps [`system_animation_scale`] up to date from now on. On Android the activity does so by itself.
pub fn watch_animation_scale() {
	#[cfg(target_os = "linux")]
	{
		static ONCE: std::sync::Once = std::sync::Once::new();
		ONCE.call_once(|| {
			let watch = || {
				if let Err(e) = linux::watch() {
					// Desktops other than KDE have no such setting.
					nimbus_except::nimbus_verb!("No animation speed from the desktop: {e}");
				}
			};
			_ = std::thread::Builder::new().name("animation-scale".into()).spawn(watch);
		});
	}
}


#[cfg(target_os = "linux")]
mod linux {
	use zbus::blocking::{Connection, Proxy};
	use zbus::zvariant::{OwnedValue, Value};

	const GROUP: &str = "org.kde.kdeglobals.KDE";
	const KEY: &str = "AnimationDurationFactor";

	pub fn watch() -> zbus::Result<()> {
		let connection = Connection::session()?;
		let portal = "org.freedesktop.portal.Desktop";
		let settings = Proxy::new(&connection, portal, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
		// Before the first look, so that no change is missed.
		let changes = settings.receive_signal("SettingChanged")?;
		let value: OwnedValue = settings.call("Read", &(GROUP, KEY))?;
		apply(&value);
		for change in changes {
			let (group, key, value): (String, String, OwnedValue) = change.body().deserialize()?;
			if group == GROUP && key == KEY {
				apply(&value);
			}
		}
		Ok(())
	}

	fn apply(value: &Value) {
		if let Some(scale) = number(value) {
			super::set_system_animation_scale(scale);
		}
	}

	/// KDE sends it as text, and the portal wraps it once more.
	pub(super) fn number(value: &Value) -> Option<f32> {
		match value {
			Value::Value(inner) => number(inner),
			Value::Str(text) => text.trim().parse().ok(),
			Value::F64(number) => Some(*number as f32),
			_ => None,
		}
	}

	#[test]
	fn the_setting_of_kde_is_text_in_a_box() {
		assert_eq!(number(&Value::Value(Box::new(Value::from("0.5")))), Some(0.5));
		assert_eq!(number(&Value::from("fast")), None);
	}
}
