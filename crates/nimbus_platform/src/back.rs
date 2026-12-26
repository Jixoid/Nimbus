// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};


/// Which edge of the screen a predictive back gesture started from.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum BackEdge {
	#[default]
	Left,
	Right,
}

impl BackEdge {
	pub fn from_android(edge: i32) -> Self {
		if edge == 1 { Self::Right } else { Self::Left }
	}
}

/// System back navigation event.
///
/// On Android 14+ (API 34+) a gesture sends `Started`, zero or more `Progressed`,
/// and finally `Committed` or `Cancelled`. On Android 10-13 and desktops only
/// `Committed` is delivered.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum BackEvent {
	Started { progress: f32, y: f32, edge: BackEdge },
	Progressed { progress: f32, y: f32, edge: BackEdge },
	Committed,
	Cancelled,
}

static BACK_QUEUE: OnceLock<Mutex<Vec<BackEvent>>> = OnceLock::new();
static INTERCEPT_ENABLED: AtomicBool = AtomicBool::new(false);

fn queue() -> &'static Mutex<Vec<BackEvent>> {
	BACK_QUEUE.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn push_back_event(event: BackEvent) {
	queue().lock().unwrap().push(event);
	crate::ime::wake_event_loop();
}

pub fn drain_back_events() -> Vec<BackEvent> {
	let mut q = queue().lock().unwrap();
	std::mem::take(&mut *q)
}

pub fn has_pending_back_events() -> bool {
	!queue().lock().unwrap().is_empty()
}

/// Tells the host OS whether the app currently wants to handle back navigation.
/// On Android 13+, disabling this unregisters the callback so predictive back-to-home plays.
pub fn set_back_intercept(enabled: bool) {
	let prev = INTERCEPT_ENABLED.swap(enabled, Ordering::Relaxed);
	if prev != enabled {
		#[cfg(target_os = "android")]
		crate::dialog::android::set_back_intercept(enabled);
	}
}
