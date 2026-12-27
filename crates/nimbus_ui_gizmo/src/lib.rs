// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


pub mod camera;
pub mod orientation;
pub mod transform;
pub mod zoom;

pub use camera::GizmoCamera;
pub use nimbus_math::{Mat4, Plane, Quat, Rad, Ray, Transform, Vec3};
pub use orientation::{CameraViewPreset, OrientationGizmo, OrientationGizmoBuilder};
pub use transform::{GizmoHandle, GizmoMode, GizmoSnap, GizmoSpace, TransformGizmo, TransformGizmoBuilder};
pub use zoom::{ZoomSlider, ZoomSliderBuilder};

use nimbus_core::WidgetRegistry;


pub fn register_widgets(registry: &mut WidgetRegistry) {
	registry.register("gizmo::transform", || Box::new(TransformGizmo::default()));
	registry.register("gizmo::orientation", || Box::new(OrientationGizmo::default()));
	registry.register("gizmo::zoom", || Box::new(ZoomSlider::default()));
}
