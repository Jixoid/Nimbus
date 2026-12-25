// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

#version 450

layout(location = 0) in vec4 i_rect;
layout(location = 1) in vec4 i_uv_rect;
layout(location = 2) in vec4 i_color;

layout(push_constant) uniform PushConstants {
    vec2 screen_size;
    uint texture_id;
} pc;

layout(location = 0) out vec2 v_uv;
layout(location = 1) out vec4 v_color;
layout(location = 2) flat out uint v_texture_id;

const vec2 QUAD_VERTICES[6] = vec2[6](
    vec2(0.0, 0.0),
    vec2(1.0, 0.0),
    vec2(0.0, 1.0),
    vec2(1.0, 0.0),
    vec2(1.0, 1.0),
    vec2(0.0, 1.0)
);

void main() {
    vec2 corner = QUAD_VERTICES[gl_VertexIndex];
    vec2 screen_pos = i_rect.xy + i_rect.zw * corner;

    vec2 ndc = (screen_pos / pc.screen_size) * 2.0 - 1.0;
    gl_Position = vec4(ndc, 0.0, 1.0);

    v_uv = mix(i_uv_rect.xy, i_uv_rect.zw, corner);
    v_color = i_color;
    v_texture_id = pc.texture_id;
}
