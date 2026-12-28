// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::collections::HashMap;
use nimbus_except::nimbus_log;
pub use nimbus_math::parse_color;
use nimbus_math::{Color, Vec2};
use nimbus_theme::{DColor, Monet, MonetRole, Theme};


#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyError {
	NotFound,
	InvalidValue { expected: &'static str },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
	String(String),
	Number(f64),
	Bool(bool),
	Color(Color<f32>),
	Vec2(Vec2<f32>),
	Array(Vec<PropertyValue>),
	Object(HashMap<String, PropertyValue>),
	Ident(String),
	/// The key of a text that is translated. Widgets never get this, but the text; see [`Self::translated`].
	Translated(String),
}

impl PropertyValue {
	/// The value with its texts in the language of the user, if there are any to translate.
	pub fn translated(&self) -> Option<Self> {
		fn has_key(value: &PropertyValue) -> bool {
			match value {
				PropertyValue::Translated(_) => true,
				PropertyValue::Array(items) => items.iter().any(has_key),
				PropertyValue::Object(items) => items.values().any(has_key),
				_ => false,
			}
		}
		fn translate(value: &PropertyValue) -> PropertyValue {
			match value {
				PropertyValue::Translated(key) => PropertyValue::String(nimbus_i18n::tr(key)),
				PropertyValue::Array(items) => PropertyValue::Array(items.iter().map(translate).collect()),
				PropertyValue::Object(items) => PropertyValue::Object(items.iter().map(|(key, value)| (key.clone(), translate(value))).collect()),
				other => other.clone(),
			}
		}
		has_key(self).then(|| translate(self))
	}

	pub fn as_str(&self) -> Option<&str> {
		match self {
			PropertyValue::String(s) | PropertyValue::Ident(s) => Some(s.as_str()),
			_ => None,
		}
	}

	pub fn as_f32(&self) -> Option<f32> {
		match self {
			PropertyValue::Number(n) => Some(*n as f32),
			_ => None,
		}
	}

	pub fn as_f64(&self) -> Option<f64> {
		match self {
			PropertyValue::Number(n) => Some(*n),
			_ => None,
		}
	}

	pub fn as_bool(&self) -> Option<bool> {
		match self {
			PropertyValue::Bool(b) => Some(*b),
			_ => None,
		}
	}

	pub fn as_color(&self) -> Option<Color<f32>> {
		match self {
			PropertyValue::Color(c) => Some(*c),
			_ => None,
		}
	}

	pub fn as_vec2(&self) -> Option<Vec2<f32>> {
		match self {
			PropertyValue::Vec2(v) => Some(*v),
			PropertyValue::Object(obj) => {
				let x = obj.get("x").and_then(|v| v.as_f32()).unwrap_or(0.0);
				let y = obj.get("y").and_then(|v| v.as_f32()).unwrap_or(0.0);
				Some(Vec2::new(x, y))
			}
			_ => None,
		}
	}

	pub fn as_array(&self) -> Option<&[PropertyValue]> {
		match self {
			PropertyValue::Array(arr) => Some(arr.as_slice()),
			_ => None,
		}
	}

	pub fn as_object(&self) -> Option<&HashMap<String, PropertyValue>> {
		match self {
			PropertyValue::Object(obj) => Some(obj),
			_ => None,
		}
	}


	pub fn resolve_dcolor(&self) -> Option<DColor> {
		if let Some(c) = self.as_color() {
			return Some(DColor::new_color(c));
		}
		if let Some(s) = self.as_str() {
			let s_trim = s.trim();
			if s_trim.starts_with("monet(") && s_trim.ends_with(')') {
				let inner = &s_trim[6..s_trim.len() - 1];
				let (target, alpha) = if let Some((role_str, alpha_str)) = inner.split_once(',') {
					(role_str.trim(), alpha_str.trim().parse::<f32>().unwrap_or(1.0))
				} else {
					(inner.trim(), 1.0)
				};

				use MonetRole::*;
				let role = match target {
					// Primary
					"Primary" => Some(Primary),
					"OnPrimary" => Some(OnPrimary),
					"PrimaryContainer" => Some(PrimaryContainer),
					"OnPrimaryContainer" => Some(OnPrimaryContainer),
					"PrimaryFixed" => Some(PrimaryFixed),
					"PrimaryFixedDim" => Some(PrimaryFixedDim),
					"OnPrimaryFixed" => Some(OnPrimaryFixed),
					"OnPrimaryFixedVariant" => Some(OnPrimaryFixedVariant),
					"PrimaryOutline" => Some(PrimaryOutline),

					// Secondary
					"Secondary" => Some(Secondary),
					"OnSecondary" => Some(OnSecondary),
					"SecondaryContainer" => Some(SecondaryContainer),
					"OnSecondaryContainer" => Some(OnSecondaryContainer),
					"SecondaryFixed" => Some(SecondaryFixed),
					"SecondaryFixedDim" => Some(SecondaryFixedDim),
					"OnSecondaryFixed" => Some(OnSecondaryFixed),
					"OnSecondaryFixedVariant" => Some(OnSecondaryFixedVariant),
					"SecondaryOutline" => Some(SecondaryOutline),

					// Tertiary
					"Tertiary" => Some(Tertiary),
					"OnTertiary" => Some(OnTertiary),
					"TertiaryContainer" => Some(TertiaryContainer),
					"OnTertiaryContainer" => Some(OnTertiaryContainer),
					"TertiaryFixed" => Some(TertiaryFixed),
					"TertiaryFixedDim" => Some(TertiaryFixedDim),
					"OnTertiaryFixed" => Some(OnTertiaryFixed),
					"OnTertiaryFixedVariant" => Some(OnTertiaryFixedVariant),
					"TertiaryOutline" => Some(TertiaryOutline),

					// Error
					"Error" => Some(Error),
					"OnError" => Some(OnError),
					"ErrorContainer" => Some(ErrorContainer),
					"OnErrorContainer" => Some(OnErrorContainer),
					"ErrorFixed" => Some(ErrorFixed),
					"ErrorFixedDim" => Some(ErrorFixedDim),
					"OnErrorFixed" => Some(OnErrorFixed),
					"OnErrorFixedVariant" => Some(OnErrorFixedVariant),
					"ErrorOutline" => Some(ErrorOutline),

					// Surface
					"Surface" => Some(Surface),
					"OnSurface" => Some(OnSurface),
					"SurfaceVariant" => Some(SurfaceVariant),
					"OnSurfaceVariant" => Some(OnSurfaceVariant),
					"SurfaceDim" => Some(SurfaceDim),
					"SurfaceBright" => Some(SurfaceBright),

					// Surface Containers
					"SurfaceContainerLowest" => Some(SurfaceContainerLowest),
					"SurfaceContainerLow" => Some(SurfaceContainerLow),
					"SurfaceContainer" => Some(SurfaceContainer),
					"SurfaceContainerHigh" => Some(SurfaceContainerHigh),
					"SurfaceContainerHighest" => Some(SurfaceContainerHighest),
					"SurfaceOutline" => Some(SurfaceOutline),
					"SurfaceOutlineVariant" => Some(SurfaceOutlineVariant),

					// Shadows
					"Shadow" => Some(MonetRole::Shadow),

					// Aliases
					"Background" => Some(MonetRole::SurfaceContainerLowest),

					_ => {
						nimbus_log!("Monet '{}' is not found", target);
						None
					}
				};

				return Some(DColor::new_monet(role.unwrap_or(MonetRole::Primary), alpha));
			} else if let Some(color) = nimbus_math::parse_color(s_trim) {
				return Some(DColor::new_color(color));
			}
		}
		None
	}

	pub fn resolve_color(&self, monet: &Monet) -> Option<Color<f32>> {
		self.resolve_dcolor().map(|d| d.get(monet))
	}

	pub fn expect_str(&self) -> Result<&str, PropertyError> {
		self.as_str().ok_or(PropertyError::InvalidValue { expected: "string" })
	}

	pub fn expect_f32(&self) -> Result<f32, PropertyError> {
		self.as_f32().ok_or(PropertyError::InvalidValue { expected: "number" })
	}

	pub fn expect_f64(&self) -> Result<f64, PropertyError> {
		self.as_f64().ok_or(PropertyError::InvalidValue { expected: "number" })
	}

	pub fn expect_bool(&self) -> Result<bool, PropertyError> {
		self.as_bool().ok_or(PropertyError::InvalidValue { expected: "bool" })
	}

	pub fn expect_vec2(&self) -> Result<Vec2<f32>, PropertyError> {
		self.as_vec2().ok_or(PropertyError::InvalidValue { expected: "vec2" })
	}

	pub fn expect_array(&self) -> Result<&[PropertyValue], PropertyError> {
		self.as_array().ok_or(PropertyError::InvalidValue { expected: "array" })
	}

	pub fn expect_object(&self) -> Result<&HashMap<String, PropertyValue>, PropertyError> {
		self.as_object().ok_or(PropertyError::InvalidValue { expected: "object" })
	}

	pub fn expect_dcolor(&self) -> Result<DColor, PropertyError> {
		self.resolve_dcolor().ok_or(PropertyError::InvalidValue { expected: "color" })
	}

	pub fn expect_color(&self, monet: &Monet) -> Result<Color<f32>, PropertyError> {
		self.resolve_color(monet).ok_or(PropertyError::InvalidValue { expected: "color" })
	}
}

impl From<bool> for PropertyValue {
	fn from(v: bool) -> Self {
		Self::Bool(v)
	}
}

impl From<f32> for PropertyValue {
	fn from(v: f32) -> Self {
		Self::Number(v as f64)
	}
}

impl From<f64> for PropertyValue {
	fn from(v: f64) -> Self {
		Self::Number(v)
	}
}

impl From<i32> for PropertyValue {
	fn from(v: i32) -> Self {
		Self::Number(v as f64)
	}
}

impl From<i64> for PropertyValue {
	fn from(v: i64) -> Self {
		Self::Number(v as f64)
	}
}

impl From<u32> for PropertyValue {
	fn from(v: u32) -> Self {
		Self::Number(v as f64)
	}
}

impl From<usize> for PropertyValue {
	fn from(v: usize) -> Self {
		Self::Number(v as f64)
	}
}

impl From<String> for PropertyValue {
	fn from(v: String) -> Self {
		Self::String(v)
	}
}

impl From<&str> for PropertyValue {
	fn from(v: &str) -> Self {
		Self::String(v.to_string())
	}
}

impl From<Vec2<f32>> for PropertyValue {
	fn from(v: Vec2<f32>) -> Self {
		Self::Vec2(v)
	}
}

impl From<Color<f32>> for PropertyValue {
	fn from(v: Color<f32>) -> Self {
		Self::Color(v)
	}
}

pub struct PropertyCtx<'a> {
	pub theme: &'a Theme,
}
