// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#![cfg(target_os = "android")]

#[path = "../../demo/app.rs"]
mod app;

use nimbus::except::*;


#[unsafe(no_mangle)]
pub fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
	if let Err(e) = app::demo().run_android(android_app) {
		nimbus_error!("Application exited with error: {}", e);
	}
}
