// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


/// Checks whether the given runtime permission is currently granted.
/// Always returns `true` on platforms without runtime permission prompts.
pub fn has_permission(permission: &str) -> bool {
	#[cfg(target_os = "android")]
	return crate::dialog::android::has_permission(permission);
	#[cfg(not(target_os = "android"))]
	{
		let _ = permission;
		true
	}
}

/// Requests one or more runtime permissions asynchronously.
/// On non-Android platforms, invokes `cb` immediately with every permission granted.
pub fn request_permissions_async(permissions: &[&str], cb: impl FnOnce(Vec<(String, bool)>) + Send + 'static) {
	#[cfg(target_os = "android")]
	crate::dialog::android::request_permissions_async(permissions, cb);
	#[cfg(not(target_os = "android"))]
	{
		let results = permissions.iter().map(|p| ((*p).to_string(), true)).collect();
		cb(results);
	}
}

/// Convenience wrapper for requesting a single runtime permission.
pub fn request_permission_async(permission: &str, cb: impl FnOnce(bool) + Send + 'static) {
	request_permissions_async(&[permission], move |results| {
		cb(results.first().is_some_and(|(_, granted)| *granted));
	});
}


#[cfg(all(test, not(target_os = "android")))]
mod tests {
	use super::*;
	use std::sync::{Arc, Mutex};

	#[test]
	fn desktop_permissions_are_granted() {
		assert!(has_permission("android.permission.READ_MEDIA_AUDIO"));
		let got = Arc::new(Mutex::new(Vec::new()));
		let g = got.clone();
		request_permissions_async(&["perm.a", "perm.b"], move |res| {
			*g.lock().unwrap() = res;
		});
		assert_eq!(
			*got.lock().unwrap(),
			vec![("perm.a".to_string(), true), ("perm.b".to_string(), true)]
		);
	}
}
