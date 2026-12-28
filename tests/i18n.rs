// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


#![cfg(feature = "i18n")]

use nimbus::core::{PropertyValue, UiTree, WidgetRegistry};
use nimbus::theme::{ElevationTokens, Monet, RadiusTokens, StrokeTokens, Theme};
use nimbus::ui::{Button, ComboBox, Text};
use nimbus::{i18n, tr};


const SOURCE: &str = r#"
styles { saving { text: tr("save") } }

root qstd::vbox {
  node qstd::button "save" { style: "saving" accessible_name: tr("save.tip") }
  node qstd::button "fixed" { style: "saving" text: "OK" }
  node qstd::combobox "size" { items: [tr("small"), "42", tr("large")] selected: 2 }
}
"#;

/// The languages belong to the whole program, so this is one test.
#[test]
fn a_scene_changes_with_the_language() {
	i18n::add_language("en", "save = Save\n    .tip = Saves the file\nsmall = Small\nlarge = Large\nfiles = { $count } files").unwrap();
	i18n::add_language("tr", "save = Kaydet\n    .tip = Dosyayı kaydeder\nsmall = Küçük\nlarge = Büyük").unwrap();
	i18n::set_language("en").unwrap();
	assert_eq!(tr!("files", count = 3), "3 files");
	assert_eq!(i18n::languages(), ["en", "tr"]);

	let theme = Theme {
		elevation: ElevationTokens::default(),
		radius: RadiusTokens::default(),
		stroke: StrokeTokens::default(),
		monet: Monet::from_seed(nimbus::math::Color::new(0.2, 0.4, 0.8, 1.0), true),
	};
	let mut registry = WidgetRegistry::new();
	nimbus::ui::register_widgets(&mut registry);
	let mut tree = UiTree::new();
	let scene = nimbus::qdl::loader::load_into_tree_with_registry(SOURCE, &mut tree, &theme, &Default::default(), &registry).unwrap();
	let [save, fixed, size] = ["save", "fixed", "size"].map(|name| scene.find(name).unwrap());
	let title = tree.insert_child(scene.root_id, Text::default());
	tree.bind_text(title, "text", "large");

	let shown = |tree: &UiTree| {
		let combo = tree.get_widget::<ComboBox>(size).unwrap();
		assert_eq!(combo.selected, Some(2), "the choice stays");
		assert_eq!(tree.get_widget::<Button>(fixed).unwrap().label, "OK");
		let name = tree.node(save).unwrap().accessible_name.clone().unwrap();
		[tree.get_widget::<Button>(save).unwrap().label.clone(), name, combo.items.join(" ")]
	};
	assert_eq!(shown(&tree), ["Save", "Saves the file", "Small 42 Large"]);

	i18n::set_language("tr").unwrap();
	tree.translate(&theme);
	assert_eq!(shown(&tree), ["Kaydet", "Dosyayı kaydeder", "Küçük 42 Büyük"]);
	assert_eq!(tree.get_widget::<Text>(title).unwrap().text, "Büyük");
	assert!(tree.needs_layout);

	tree.unbind_text(title, "text");
	tree.get_widget_mut::<Text>(title).unwrap().text = "Other".into();
	i18n::set_language("en").unwrap();
	tree.translate(&theme);
	assert_eq!(tree.get_widget::<Text>(title).unwrap().text, "Other");
	assert_eq!(PropertyValue::from("text").translated(), None);
}
