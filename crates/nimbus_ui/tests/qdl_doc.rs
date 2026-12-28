// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! What `docs/qdl.md` tells has to be true.

use nimbus_core::{MethodCallback, PropertyCtx, PropertyError, PropertyValue, Widget, WidgetRegistry};
use nimbus_theme::{ElevationTokens, Monet, RadiusTokens, StrokeTokens, Theme};


fn theme() -> Theme {
	Theme {
		elevation: ElevationTokens::default(),
		radius: RadiusTokens::default(),
		stroke: StrokeTokens::default(),
		monet: Monet::from_seed(nimbus_math::Color::new(0.2, 0.4, 0.8, 1.0), true),
	}
}

#[test]
fn every_documented_property_and_method_exists() {
	let theme = theme();
	let mut registry = WidgetRegistry::new();
	nimbus_ui::register_widgets(&mut registry);

	let doc = include_str!("../../../docs/qdl.md");
	let widgets = doc.split_once("\n## Widgets\n").unwrap().1;
	let (mut kinds, mut names) = (0, 0);
	for section in widgets.split("\n### `").skip(1) {
		let (kind, body) = section.split_once('`').unwrap();
		let mut widget = registry.create(kind).unwrap_or_else(|| panic!("{kind} is not registered"));
		kinds += 1;
		for line in body.lines().filter(|line| line.starts_with("| `")) {
			let column = line.split('|').nth(1).unwrap();
			for name in column.split(',').map(|name| name.trim().trim_matches('`')) {
				let is_method = widget.is_method(name) && widget.bind_method(name, MethodCallback::new(|| {}));
				let result = widget.set_property(name, &PropertyValue::Bool(true), &PropertyCtx { theme: &theme });
				assert!(is_method || result != Err(PropertyError::NotFound), "{kind} has no {name}");
				names += 1;
			}
		}
	}
	assert!(kinds > 45 && names > 200, "{kinds} widgets with {names} names");
}

/// Sets the properties in this order and in the other.
fn in_both_orders<W: Widget + Default>(props: &[(&str, PropertyValue)], check: impl Fn(&W)) {
	let theme = theme();
	for is_reversed in [false, true] {
		let mut widget = W::default();
		let mut order: Vec<_> = props.iter().collect();
		if is_reversed {
			order.reverse();
		}
		for (name, value) in order {
			widget.set_property(name, value, &PropertyCtx { theme: &theme }).unwrap();
		}
		widget.finish_properties();
		check(&widget);
	}
}

#[test]
fn the_order_of_properties_does_not_matter() {
	let number = PropertyValue::Number;
	in_both_orders(&[("min", number(200.0)), ("max", number(500.0)), ("value", number(300.0))], |slider: &nimbus_ui::Slider| {
		assert_eq!(slider.value, 300.0);
	});
	in_both_orders(&[("min", number(5.0)), ("max", number(1.0))], |slider: &nimbus_ui::Slider| assert_eq!(slider.value, 5.0));
	let limits = [("min", number(200.0)), ("max", number(500.0)), ("pos1", number(300.0)), ("pos2", number(900.0))];
	in_both_orders(&limits, |interval: &nimbus_ui::Interval| assert_eq!((interval.pos1, interval.pos2), (300.0, 500.0)));
	let items = PropertyValue::Array(["a", "b", "c"].map(|s| PropertyValue::String(s.into())).to_vec());
	in_both_orders(&[("selected", number(2.0)), ("items", items.clone())], |combo: &nimbus_ui::ComboBox| assert_eq!(combo.selected, Some(2)));
	in_both_orders(&[("items", items)], |combo: &nimbus_ui::ComboBox| assert_eq!(combo.selected, Some(0)));
	in_both_orders(&[("selected", number(1.0))], |combo: &nimbus_ui::ComboBox| assert_eq!(combo.selected, None));
}
