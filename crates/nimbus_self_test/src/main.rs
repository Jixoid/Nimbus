// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::env;
use std::process::{Command, ExitCode};
use std::time::Instant;


const STEPS: &[(&str, &[&str])] = &[
	(
		"Clippy (default features)",
		&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
	),
	(
		"Clippy (--all-features)",
		&["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"],
	),
	("Tests", &["test", "--workspace"]),
	(OLD_PHONE, &["test", "-p", "nimbus_render2d"]),
];

const OLD_PHONE: &str = "Drawing with the Vulkan features of an old phone";
const MISSING_ON_OLD_PHONES: &str = "dynamicRendering,synchronization2,runtimeDescriptorArray";

fn main() -> ExitCode {
	let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
	for (i, (label, args)) in STEPS.iter().enumerate() {
		println!("\n[{}/{}] {label}", i + 1, STEPS.len());
		let start = Instant::now();
		let mut command = Command::new(&cargo);
		command.args(*args);
		if *label == OLD_PHONE {
			command.env("NIMBUS_TEST_VK_MISSING", MISSING_ON_OLD_PHONES);
		}
		match command.status() {
			Ok(status) if status.success() => println!("OK {label} ({:.2}s)", start.elapsed().as_secs_f64()),
			Ok(status) => {
				eprintln!("FAILED {label} ({status}): cargo {}", args.join(" "));
				return ExitCode::FAILURE;
			}
			Err(e) => {
				eprintln!("cannot run {cargo}: {e}");
				return ExitCode::FAILURE;
			}
		}
	}
	ExitCode::SUCCESS
}
