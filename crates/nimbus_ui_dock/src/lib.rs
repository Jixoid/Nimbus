// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod area;
pub mod layout;
pub mod pane;
pub mod tree;

pub use area::{DockArea, DockAreaBuilder};
pub use layout::{DockLayout, DockLayoutNode};
pub use pane::{DockPane, DockPaneBuilder};
pub use tree::{DockNode, DockPath, DockSplitAxis, DockZone};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("dock::area", || Box::new(DockArea::default()));
	registry.register("dock::pane", || Box::new(DockPane::default()));
}
