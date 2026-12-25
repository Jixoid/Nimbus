// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

#version 450

layout(location = 0) in vec4 i_p0_p1;
layout(location = 1) in vec4 i_p2_thickness;
layout(location = 2) in vec4 i_color;

layout(push_constant) uniform PushConstants {
    vec2 screen_size;
} pc;

layout(location = 0) out vec2 v_pos;
layout(location = 1) flat out vec2 v_p0;
layout(location = 2) flat out vec2 v_p1;
layout(location = 3) flat out vec2 v_p2;
layout(location = 4) flat out float v_half_thickness;
layout(location = 5) flat out vec4 v_color;

const vec2 QUAD_VERTICES[6] = vec2[6](
    vec2(0.0, 0.0),
    vec2(1.0, 0.0),
    vec2(0.0, 1.0),
    vec2(1.0, 0.0),
    vec2(1.0, 1.0),
    vec2(0.0, 1.0)
);

void main() {
    vec2 p0 = i_p0_p1.xy;
    vec2 p1 = i_p0_p1.zw;
    vec2 p2 = i_p2_thickness.xy;
    float thickness = i_p2_thickness.z;

    vec2 uv = QUAD_VERTICES[gl_VertexIndex];
    float pad = thickness * 0.5 + 2.0;

    vec2 bmin = min(min(p0, p1), p2) - vec2(pad);
    vec2 bmax = max(max(p0, p1), p2) + vec2(pad);
    vec2 screen_pos = mix(bmin, bmax, uv);

    vec2 ndc = (screen_pos / pc.screen_size) * 2.0 - 1.0;
    gl_Position = vec4(ndc, 0.0, 1.0);

    v_pos = screen_pos;
    v_p0 = p0;
    v_p1 = p1;
    v_p2 = p2;
    v_half_thickness = thickness * 0.5;
    v_color = i_color;
}
