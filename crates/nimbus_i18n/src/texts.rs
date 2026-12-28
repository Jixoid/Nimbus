// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::borrow::Cow;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use nimbus_except::nimbus_warn;
use unic_langid::LanguageIdentifier;

use crate::{Language, Value};


/// The languages that the widgets speak besides English.
const OWN: [(&str, &str); 1] = [("tr", include_str!("../texts/tr.ftl"))];

type Bundle = FluentBundle<FluentResource>;

#[derive(Default)]
pub(crate) struct Texts {
	/// The first is for what the others do not have.
	bundles: Vec<(LanguageIdentifier, Bundle)>,
	own: Vec<(LanguageIdentifier, Bundle)>,
	wanted: Language,
	current: LanguageIdentifier,
	revision: u64,
}

fn parse(tag: &str) -> Result<LanguageIdentifier, String> {
	tag.parse().map_err(|_| format!("'{tag}' is not a language, such as 'tr' or 'pt-BR'"))
}

fn new_bundle(id: &LanguageIdentifier) -> Bundle {
	let mut bundle = FluentBundle::new_concurrent(vec![id.clone()]);
	// Invisible marks around each value, which only matter beside text from right to left.
	bundle.set_use_isolating(false);
	bundle
}

fn read(source: &str) -> Result<FluentResource, String> {
	FluentResource::try_new(source.to_string()).map_err(|(_, errors)| {
		let messages = errors.iter().map(|e| format!("line {}: {e}", source[..e.pos.start.min(source.len())].lines().count().max(1)));
		messages.collect::<Vec<_>>().join("\n")
	})
}

fn system() -> Vec<LanguageIdentifier> {
	sys_locale::get_locales().filter_map(|tag| parse(&tag).ok()).collect()
}

/// The one of `known` that fits `wanted` best: the same, one that is only less exact, or at least the same language.
fn find<'a>(known: impl Iterator<Item = &'a LanguageIdentifier> + Clone, wanted: &LanguageIdentifier) -> Option<&'a LanguageIdentifier> {
	known
		.clone()
		.find(|id| *id == wanted)
		.or_else(|| known.clone().find(|id| id.matches(wanted, true, false)))
		.or_else(|| known.clone().find(|id| id.language == wanted.language))
}

impl Texts {
	pub fn add(&mut self, tag: &str, source: &str) -> Result<(), String> {
		let id = parse(tag)?;
		let resource = read(source)?;
		let index = self.bundles.iter().position(|(known, _)| *known == id).unwrap_or_else(|| {
			self.bundles.push((id.clone(), new_bundle(&id)));
			self.bundles.len() - 1
		});
		self.bundles[index].1.add_resource_overriding(resource);
		self.choose();
		Ok(())
	}

	pub fn set(&mut self, language: Language) -> Result<(), String> {
		if let Language::Tag(tag) = &language {
			parse(tag)?;
		}
		self.wanted = language;
		self.choose();
		Ok(())
	}

	fn wanted(&self) -> Vec<LanguageIdentifier> {
		match &self.wanted {
			Language::System => system(),
			Language::Tag(tag) => parse(tag).into_iter().collect(),
		}
	}

	fn choice(&self) -> LanguageIdentifier {
		let wanted = self.wanted();
		if self.bundles.is_empty() {
			// The texts of such an application are in its code. What it asks for is the language of those.
			let is_system = self.wanted == Language::System;
			return wanted.into_iter().next().filter(|_| !is_system).unwrap_or_default();
		}
		let known = self.bundles.iter().map(|(id, _)| id);
		wanted.iter().find_map(|id| find(known.clone(), id)).unwrap_or(&self.bundles[0].0).clone()
	}

	pub fn is_outdated(&self) -> bool {
		self.wanted == Language::System && self.choice() != self.current
	}

	pub fn choose(&mut self) {
		if self.own.is_empty() {
			for (tag, source) in OWN {
				let id = parse(tag).expect("a language of Nimbus");
				let mut bundle = new_bundle(&id);
				bundle.add_resource_overriding(read(source).expect("the texts of Nimbus"));
				self.own.push((id, bundle));
			}
		}
		self.current = self.choice();
		self.revision += 1;
	}

	pub fn language(&self) -> String {
		self.current.to_string()
	}

	pub fn languages(&self) -> Vec<String> {
		self.bundles.iter().map(|(id, _)| id.to_string()).collect()
	}

	pub fn revision(&self) -> u64 {
		self.revision
	}

	/// The current language, then others that are nearly the same, such as `pt` for `pt-BR`.
	fn current(&self) -> impl Iterator<Item = &Bundle> {
		let exact = self.bundles.iter().filter(|(id, _)| *id == self.current);
		let near = self.bundles.iter().filter(|(id, _)| *id != self.current && id.language == self.current.language);
		exact.chain(near).map(|(_, bundle)| bundle)
	}

	pub fn get(&self, key: &str, values: &[(&str, Value)]) -> Option<String> {
		self.current().chain(self.bundles.first().map(|(_, bundle)| bundle)).find_map(|bundle| format(bundle, key, values))
	}

	pub fn own(&self, key: &str) -> Option<String> {
		let own = self.own.iter().filter(|(id, _)| id.language == self.current.language).map(|(_, bundle)| bundle);
		self.current().chain(own).find_map(|bundle| format(bundle, key, &[]))
	}
}

fn format(bundle: &Bundle, key: &str, values: &[(&str, Value)]) -> Option<String> {
	let pattern = match key.split_once('.') {
		Some((key, attribute)) => bundle.get_message(key)?.get_attribute(attribute)?.value(),
		None => bundle.get_message(key)?.value()?,
	};
	let args: FluentArgs = values
		.iter()
		.map(|(name, value)| {
			let value = match value {
				Value::Text(text) => FluentValue::String(Cow::Borrowed(text.as_str())),
				Value::Number(number) => FluentValue::from(*number),
			};
			(*name, value)
		})
		.collect();
	let mut errors = Vec::new();
	let text = bundle.format_pattern(pattern, Some(&args), &mut errors).into_owned();
	for e in errors {
		nimbus_warn!("The text '{key}' is not complete: {e}");
	}
	Some(text)
}


#[cfg(test)]
mod tests {
	use super::*;

	const ENGLISH: &str = "save = Save\nonly-english = Only here\nfiles = { $count ->\n    [one] One file\n   *[other] { $count } files\n}\n";
	const TURKISH: &str = "save = Kaydet\n    .tip = Dosyayı kaydeder\nhello = Merhaba { $name }!\n";

	fn texts(language: &str) -> Texts {
		let mut texts = Texts::default();
		texts.add("en", ENGLISH).unwrap();
		texts.add("tr", TURKISH).unwrap();
		texts.set(language.into()).unwrap();
		texts
	}

	#[test]
	fn a_text_is_in_the_language_of_the_user() {
		let turkish = texts("tr");
		assert_eq!(turkish.get("save", &[]).as_deref(), Some("Kaydet"));
		assert_eq!(turkish.get("save.tip", &[]).as_deref(), Some("Dosyayı kaydeder"));
		assert_eq!(turkish.get("only-english", &[]).as_deref(), Some("Only here"), "the first language has the rest");
		assert_eq!(turkish.get("nowhere", &[]), None);
		assert_eq!(turkish.get("hello", &[("name", "Ada".into())]).as_deref(), Some("Merhaba Ada!"), "without invisible marks");
		assert_eq!(texts("en").get("files", &[("count", 1.into())]).as_deref(), Some("One file"));
		assert_eq!(texts("en").get("files", &[("count", 3.into())]).as_deref(), Some("3 files"));
	}

	#[test]
	fn plurals_follow_the_language() {
		let mut texts = Texts::default();
		texts.add("ru", "files = { $count } { $count ->\n    [one] файл\n    [few] файла\n   *[many] файлов\n}\n").unwrap();
		texts.set("ru".into()).unwrap();
		let files = |count: i32| texts.get("files", &[("count", count.into())]).unwrap();
		assert_eq!([files(1), files(3), files(5), files(21)], ["1 файл", "3 файла", "5 файлов", "21 файл"]);
	}

	#[test]
	fn the_closest_language_is_taken() {
		assert_eq!(texts("tr-CY").language(), "tr");
		assert_eq!(texts("fr").language(), "en", "the first one, where nothing fits");
		let mut portuguese = texts("pt-BR");
		portuguese.add("pt", "bus = Autocarro\nyes = Sim\n").unwrap();
		portuguese.add("pt-BR", "bus = Ônibus\n").unwrap();
		assert_eq!(portuguese.language(), "pt-BR");
		assert_eq!(portuguese.get("bus", &[]).as_deref(), Some("Ônibus"));
		assert_eq!(portuguese.get("yes", &[]).as_deref(), Some("Sim"));
	}

	#[test]
	fn the_widgets_speak_with_the_application() {
		let mut turkish = texts("tr");
		assert_eq!(turkish.own("nimbus-cancel").as_deref(), Some("İptal"));
		assert_eq!(texts("en").own("nimbus-cancel"), None, "English is in the code");
		turkish.add("tr", "nimbus-cancel = Vazgeç").unwrap();
		assert_eq!(turkish.own("nimbus-cancel").as_deref(), Some("Vazgeç"));

		// An application without translations.
		let mut plain = Texts::default();
		plain.choose();
		assert_eq!(plain.own("nimbus-cancel"), None, "whatever the system speaks");
		plain.set("tr".into()).unwrap();
		assert_eq!(plain.own("nimbus-cancel").as_deref(), Some("İptal"));
	}

	#[test]
	fn errors_tell_the_line() {
		let mut texts = Texts::default();
		let error = texts.add("en", "save = Save\nopen = { $\n").unwrap_err();
		assert!(error.starts_with("line 2: "), "{error}");
		assert!(texts.add("not a language", "").is_err());
		assert!(texts.languages().is_empty(), "nothing of it is kept");
	}
}
