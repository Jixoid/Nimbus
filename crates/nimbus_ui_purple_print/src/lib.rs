// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod node;
pub mod pin;
pub mod view;

pub use node::{PurplePrintNode, PurplePrintNodeBuilder};
pub use pin::{NodeBindKind, NodePin, PinDirection, PinRef, WireConnection, WireState};
pub use view::{PurplePrintView, PurplePrintViewBuilder};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("purpleprint::view", || Box::new(PurplePrintView::default()));
	registry.register("purpleprint::node", || Box::new(PurplePrintNode::default()));
}
