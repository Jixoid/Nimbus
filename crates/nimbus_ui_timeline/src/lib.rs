// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod curve;
pub mod model;
pub mod view;

pub use curve::{CurveEditor, CurveEditorBuilder};
pub use model::{Keyframe, KeyframeInterp, TimelineClip, TimelineTrack};
pub use view::{OnTimelineEdit, TimelineEdit, TimelineView, TimelineViewBuilder};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("timeline::view", || Box::new(TimelineView::default()));
	registry.register("timeline::curve", || Box::new(CurveEditor::default()));
}
