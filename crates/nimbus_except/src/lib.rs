// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#[cfg(all(feature = "log", not(target_arch = "wasm32")))]
use std::io::Write;
#[cfg(feature = "log")]
use std::panic::Location;
#[cfg(feature = "log")]
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(feature = "log")]
use std::sync::OnceLock;

/// The clock of the system, also in browsers, where that of `std` panics.
pub use web_time::Instant;

#[cfg(all(feature = "log", not(target_arch = "wasm32")))]
use owo_colors::OwoColorize;


#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LogType {
	Verbose = 0,
	Log = 1,
	Display = 2,
	Warning = 3,
	Error = 4,
	Panic = 5,
}

#[cfg(feature = "log")]
static BOOT: OnceLock<Instant> = OnceLock::new();

static GLOBAL_LEVEL: AtomicU8 = AtomicU8::new(if cfg!(debug_assertions) {
	LogType::Verbose as u8
} else {
	LogType::Display as u8
});

pub fn start() {
	#[cfg(feature = "log")]
	BOOT.get_or_init(Instant::now);
}

pub fn set_log_level(level: LogType) {
	GLOBAL_LEVEL.store(level as u8, Ordering::Relaxed);
}

pub fn get_log_level() -> LogType {
	match GLOBAL_LEVEL.load(Ordering::Relaxed) {
		0 => LogType::Verbose,
		1 => LogType::Log,
		2 => LogType::Display,
		3 => LogType::Warning,
		4 => LogType::Error,
		_ => LogType::Panic,
	}
}

pub fn resolve_module_tag(module_path: &str) -> &'static str {
	match () {
		_ if module_path.starts_with("nimbus_rhi_vk") => "RHI.VK",
		_ if module_path.starts_with("nimbus_rhi_wgpu") => "RHI.WGPU",
		_ if module_path.starts_with("nimbus_rhi") => "RHI",
		_ if module_path.starts_with("nimbus_platform") => "PLATFORM",
		_ if module_path.starts_with("nimbus_render") => "RENDER",
		_ if module_path.starts_with("nimbus_math") => "MATH",
		_ if module_path.starts_with("nimbus_core") => "CORE",
		_ if module_path.starts_with("nimbus_ui") => "UI",
		_ if module_path.starts_with("nimbus_qdl") => "QDL",
		_ if module_path.starts_with("nimbus_theme") => "THEME",
		_ if module_path.starts_with("nimbus_except") => "EXCEPT",
		_ => "NIMBUS",
	}
}

#[track_caller]
#[cfg_attr(not(feature = "log"), inline(always))]
pub fn log(typ: LogType, module_path: &'static str, args: std::fmt::Arguments) {
	#[cfg(not(feature = "log"))]
	{
		let _ = (typ, module_path, args);
	}

	#[cfg(feature = "log")]
	{
		if (typ as u8) < GLOBAL_LEVEL.load(Ordering::Relaxed) {
			return;
		}

		let loc = Location::caller();
		let boot = BOOT.get_or_init(Instant::now);
		let elapsed = boot.elapsed();
		let total_ms = elapsed.as_millis();
		let sec = total_ms / 1000;
		let ms = total_ms % 1000;

		let tag = resolve_module_tag(module_path);
		let file_name = Path::new(loc.file()).file_name().and_then(|s| s.to_str()).unwrap_or(loc.file());

		let sym = match typ {
			LogType::Verbose => 'V',
			LogType::Log => 'L',
			LogType::Display => 'D',
			LogType::Warning => 'W',
			LogType::Error => 'E',
			LogType::Panic => 'P',
		};

		let msg = if (typ as u8) >= (LogType::Warning as u8) {
			format!(
				"{sym} [{sec}.{ms:03}] @{tag} {args}\n\
				├─> mod: {module_path}\n\
				╰─> file: {file_name}:{line}:{column}",
				line = loc.line(),
				column = loc.column(),
			)
		} else {
			format!("{sym} [{sec}.{ms:03}] @{tag} {args}")
		};

		#[cfg(target_arch = "wasm32")]
		return web::print(typ, &msg);

		#[cfg(not(target_arch = "wasm32"))]
		print(typ, &msg);
	}
}

#[cfg(all(feature = "log", not(target_arch = "wasm32")))]
fn print(typ: LogType, msg: &str) {
	let stderr = std::io::stderr();
	let mut lock = stderr.lock();

	let msg = match typ {
		LogType::Log | LogType::Verbose => msg.bold().bright_black().to_string(),
		LogType::Display => msg.to_string(),
		LogType::Warning => msg.bold().yellow().to_string(),
		LogType::Error | LogType::Panic => msg.bold().red().to_string(),
	};

	writeln!(lock, "{msg}").unwrap()
}

/// The console of the browser.
#[cfg(target_arch = "wasm32")]
mod web {
	use wasm_bindgen::prelude::*;

	#[wasm_bindgen]
	extern "C" {
		#[wasm_bindgen(js_namespace = console)]
		fn debug(text: &str);
		#[wasm_bindgen(js_namespace = console)]
		fn log(text: &str);
		#[wasm_bindgen(js_namespace = console)]
		fn warn(text: &str);
		#[wasm_bindgen(js_namespace = console)]
		pub fn error(text: &str);
	}

	#[cfg(feature = "log")]
	pub fn print(typ: super::LogType, msg: &str) {
		use super::LogType;
		match typ {
			LogType::Verbose | LogType::Log => debug(msg),
			LogType::Display => log(msg),
			LogType::Warning => warn(msg),
			LogType::Error | LogType::Panic => error(msg),
		}
	}
}

/// Writes panics to the console of the browser, which otherwise only tells that the program stopped.
#[cfg(target_arch = "wasm32")]
pub fn show_panics() {
	std::panic::set_hook(Box::new(|info| web::error(&info.to_string())));
}

#[track_caller]
pub fn log_panic(module_path: &'static str, args: std::fmt::Arguments) -> ! {
	log(LogType::Panic, module_path, args);
	panic!("{args}");
}

#[macro_export]
macro_rules! nimbus_panic {
	($($arg:tt)+) => {
		$crate::log_panic(module_path!(), format_args!($($arg)+))
	};
}

#[macro_export]
macro_rules! nimbus_error {
	($($arg:tt)+) => {
		$crate::log($crate::LogType::Error, module_path!(), format_args!($($arg)+))
	};
}

#[macro_export]
macro_rules! nimbus_warn {
	($($arg:tt)+) => {
		$crate::log($crate::LogType::Warning, module_path!(), format_args!($($arg)+))
	};
}

#[macro_export]
macro_rules! nimbus_disp {
	($($arg:tt)+) => {
		$crate::log($crate::LogType::Display, module_path!(), format_args!($($arg)+))
	};
}

#[macro_export]
macro_rules! nimbus_log {
	($($arg:tt)+) => {
		$crate::log($crate::LogType::Log, module_path!(), format_args!($($arg)+))
	};
}

#[macro_export]
macro_rules! nimbus_verb {
	($($arg:tt)+) => {
		if cfg!(debug_assertions) {
			$crate::log($crate::LogType::Verbose, module_path!(), format_args!($($arg)+))
		}
	};
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn logging_api_and_macros_work() {
		start();
		let prev = get_log_level();
		set_log_level(LogType::Verbose);
		assert_eq!(get_log_level(), LogType::Verbose);

		nimbus_verb!("verbose {}", 1);
		nimbus_log!("log {}", 2);
		nimbus_disp!("display {}", 3);
		nimbus_warn!("warning {}", 4);
		nimbus_error!("error {}", 5);

		set_log_level(prev);
		assert_eq!(get_log_level(), prev);
	}

	#[test]
	#[should_panic(expected = "test panic")]
	fn nimbus_panic_always_panics() {
		nimbus_panic!("test panic");
	}
}
