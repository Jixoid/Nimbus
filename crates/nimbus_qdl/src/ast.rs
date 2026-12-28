// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;


pub use nimbus_core::PropertyValue as QdlValue;

/// Properties in the order of the source, each once: the last value counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QdlProps(Vec<(String, QdlValue)>);

impl QdlProps {
	pub fn insert(&mut self, key: String, value: QdlValue) {
		match self.0.iter_mut().find(|(k, _)| *k == key) {
			Some((_, old)) => *old = value,
			None => self.0.push((key, value)),
		}
	}

	pub fn get(&self, key: &str) -> Option<&QdlValue> {
		self.0.iter().find(|(k, _)| k == key).map(|(_, value)| value)
	}

	pub fn iter(&self) -> impl Iterator<Item = (&str, &QdlValue)> {
		self.0.iter().map(|(key, value)| (key.as_str(), value))
	}

	pub fn len(&self) -> usize {
		self.0.len()
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
}

impl IntoIterator for QdlProps {
	type Item = (String, QdlValue);
	type IntoIter = std::vec::IntoIter<Self::Item>;

	fn into_iter(self) -> Self::IntoIter {
		self.0.into_iter()
	}
}

#[derive(Clone, Debug)]
pub struct QdlNode {
	pub kind: String,
	pub name: Option<String>,
	pub styles: Vec<String>,
	pub props: QdlProps,
	pub children: Vec<QdlNode>,
}

#[derive(Clone, Debug, Default)]
pub struct QdlDocument {
	pub imports: Vec<String>,
	pub styles: HashMap<String, QdlProps>,
	pub root: Option<QdlNode>,
}
