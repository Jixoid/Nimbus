// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! What a widget is and says, for those who do not see it. The `accessibility` feature tells it to the screen reader.

use crate::id::ObjectID;
use crate::tree::UiTree;


#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Role {
	/// Something without a better name here.
	#[default]
	Group,
	Text,
	Image,
	Button,
	CheckBox,
	Switch,
	RadioButton,
	Slider,
	SpinBox,
	Progress,
	TextField,
	/// The value of it is never told.
	PasswordField,
	TextArea,
	ComboBox,
	List,
	Tree,
	Tabs,
	Menu,
	Dialog,
	/// Read out by itself when it changes.
	Status,
	Tooltip,
}

/// A number with its limits.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SemanticNumber {
	pub value: f64,
	pub min: f64,
	pub max: f64,
	pub step: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Semantics {
	pub role: Role,
	/// What it is called, such as the label of a button.
	pub name: String,
	/// What it holds: a text, or the selected item.
	pub value: Option<String>,
	pub number: Option<SemanticNumber>,
	/// Whether something that is turned on and off is on.
	pub is_on: Option<bool>,
	/// Whether something that opens and closes is open.
	pub is_open: Option<bool>,
}

impl Semantics {
	pub fn new(role: Role, name: impl Into<String>) -> Self {
		Self { role, name: name.into(), ..Self::default() }
	}

	pub fn value(mut self, value: impl Into<String>) -> Self {
		self.value = Some(value.into());
		self
	}

	/// The value is the item at `index`, if there is one.
	pub fn item<'a>(mut self, items: impl IntoIterator<Item = &'a str>, index: Option<usize>) -> Self {
		self.value = index.and_then(|index| items.into_iter().nth(index)).map(str::to_string);
		self
	}

	pub fn number(mut self, value: f64, min: f64, max: f64, step: Option<f64>) -> Self {
		self.number = Some(SemanticNumber { value, min, max, step });
		self
	}

	pub fn on(mut self, is_on: bool) -> Self {
		self.is_on = Some(is_on);
		self
	}

	pub fn open(mut self, is_open: bool) -> Self {
		self.is_open = Some(is_open);
		self
	}
}


impl UiTree {
	/// What the widget is and says, with the name that it was given by
	/// [`set_accessible_name`](Self::set_accessible_name). `None` if it is only there for its looks or for its children.
	pub fn semantics(&self, id: ObjectID) -> Option<Semantics> {
		let widget = self.widgets.get(id)?.as_ref()?;
		let own = widget.semantics();
		let given = self.node(id)?.accessible_name.as_deref();
		if own.is_none() && given.is_none() && !widget.focusable() {
			return None;
		}
		let mut own = own.unwrap_or_default();
		if let Some(given) = given {
			own.name = given.to_string();
		} else if own.name.is_empty()
			&& let Some(around) = self.parent(id).and_then(|parent| self.widgets.get(parent)?.as_ref()?.semantics())
			&& around.role == Role::Tooltip
		{
			own.name = around.name;
		} else if own.name.is_empty() && own.role == Role::Button {
			own.name = self.texts_in(id).join(", ");
		}
		Some(own)
	}

	/// The texts that are on a button whose label consists of other widgets.
	fn texts_in(&self, id: ObjectID) -> Vec<String> {
		let mut texts = Vec::new();
		for &child in self.children(id).iter().filter(|&&child| self.is_visible(child)) {
			match self.widgets.get(child).and_then(|widget| widget.as_ref()?.semantics()) {
				Some(semantics) if semantics.role == Role::Text => texts.push(semantics.name),
				// Another control speaks for itself.
				Some(_) => {}
				None => texts.extend(self.texts_in(child)),
			}
		}
		texts.retain(|text| !text.is_empty());
		texts
	}

	/// Names a widget for a screen reader, such as a button that only has an icon.
	pub fn set_accessible_name(&mut self, id: ObjectID, name: impl Into<String>) {
		if let Some(node) = self.node_mut(id) {
			node.accessible_name = Some(name.into());
		}
	}
}
