// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


//! The RHI on top of `wgpu`, for browsers: there it draws with WebGPU.
//!
//! What differs from `nimbus_rhi_vk`:
//! - Shaders are WGSL. A module sees the push constants as the uniform buffer `@group(3) @binding(0)`, the bound
//!   texture as `@group(0) @binding(0)` and its sampler as `@group(0) @binding(1)`.
//! - The y axis of `position` points up, so the same shader needs its y negated (`qw compile --flip-y`).
//! - There is no array of all textures: `Device::texture_array` is false.
//! - What is written through `Buffer::map` reaches the GPU at `flush` or `unmap`, and nothing can be read back.
//! - Browsers do not let a program wait for the GPU, so `wait_idle` and `submit_sync` return at once there.

mod command;
mod convert;
mod device;
mod object;
mod pipeline;
mod swapchain;
mod texture;

pub use command::*;
pub use device::*;
pub use object::*;
pub use pipeline::*;
pub use swapchain::*;
pub use texture::*;
