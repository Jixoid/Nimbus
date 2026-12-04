// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;


pub use nimbus_core::PropertyValue as QdlValue;

#[derive(Clone, Debug)]
pub struct QdlNode {
	pub kind: String,
	pub name: Option<String>,
	pub styles: Vec<String>,
	pub props: HashMap<String, QdlValue>,
	pub children: Vec<QdlNode>,
}

#[derive(Clone, Debug, Default)]
pub struct QdlDocument {
	pub imports: Vec<String>,
	pub styles: HashMap<String, HashMap<String, QdlValue>>,
	pub root: Option<QdlNode>,
}
