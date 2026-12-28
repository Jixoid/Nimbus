// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


/// Where the device is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Location {
	/// In degrees north of the equator
	pub latitude: f64,
	/// In degrees east of Greenwich
	pub longitude: f64,
	/// The device is within this distance with a probability of about two thirds.
	pub accuracy_m: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocationError {
	/// The user does not want the application to know.
	Denied,
	/// Switched off, or there was no signal for half a minute
	Unavailable,
	/// This system has no support for it here.
	Unsupported,
}


/// Whether [`request_location_async`] can work. Only on Android for now.
pub fn supports_location() -> bool {
	cfg!(target_os = "android")
}

/// Finds out where the device is, once. Asks for the permission first if need be; the manifest of the application has to
/// list `ACCESS_FINE_LOCATION` and `ACCESS_COARSE_LOCATION`. `cb` may run on any thread.
pub fn request_location_async(cb: impl FnOnce(Result<Location, LocationError>) + Send + 'static) {
	#[cfg(target_os = "android")]
	{
		const FINE: &str = "android.permission.ACCESS_FINE_LOCATION";
		const COARSE: &str = "android.permission.ACCESS_COARSE_LOCATION";
		let locate = |cb: Box<dyn FnOnce(Result<Location, LocationError>) + Send>| {
			crate::dialog::android::request_location(move |found| cb(found.ok_or(LocationError::Unavailable)));
		};
		if crate::has_permission(FINE) || crate::has_permission(COARSE) {
			locate(Box::new(cb));
			return;
		}
		crate::request_permissions_async(&[FINE, COARSE], move |answers| {
			// One may also allow an approximate location only.
			if answers.iter().any(|(_, is_granted)| *is_granted) {
				locate(Box::new(cb));
			} else {
				cb(Err(LocationError::Denied));
			}
		});
	}
	#[cfg(not(target_os = "android"))]
	cb(Err(LocationError::Unsupported));
}
