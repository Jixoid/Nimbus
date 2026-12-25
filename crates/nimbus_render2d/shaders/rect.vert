// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

#version 450

layout(location = 0) in vec4 i_rect;          // x, y, width, height
layout(location = 1) in vec4 i_radii;         // tl, tr, br, bl
layout(location = 2) in vec4 i_fill_color;
layout(location = 3) in vec4 i_border_color;
layout(location = 4) in vec4 i_shadow_color;
layout(location = 5) in vec4 i_shadow;        // offset x, offset y, border width, shadow blur
layout(location = 6) in float i_noise;
layout(location = 7) in uint i_texture_id;

layout(push_constant) uniform PushConstants {
    vec2 screen_size;
} pc;

layout(location = 0) out vec2 v_local_pos;
layout(location = 1) out vec2 v_rect_half_size;
layout(location = 2) out vec4 v_radii;
layout(location = 3) out vec4 v_fill_color;
layout(location = 4) out vec4 v_border_color;
layout(location = 5) out vec4 v_shadow_color;
layout(location = 6) out vec2 v_shadow_offset;
layout(location = 7) out float v_border_width;
layout(location = 8) out float v_shadow_blur;
layout(location = 9) out float v_noise;
layout(location = 10) flat out uint v_texture_id;

const vec2 QUAD_VERTICES[6] = vec2[6](
    vec2(0.0, 0.0),
    vec2(1.0, 0.0),
    vec2(0.0, 1.0),
    vec2(1.0, 0.0),
    vec2(1.0, 1.0),
    vec2(0.0, 1.0)
);

void main() {
    vec2 uv = QUAD_VERTICES[gl_VertexIndex];

    float pad = i_shadow.w * 2.0;
    vec2 pad_min = vec2(pad) + max(-i_shadow.xy, vec2(0.0));
    vec2 pad_max = vec2(pad) + max(i_shadow.xy, vec2(0.0));

    vec2 rect_min = i_rect.xy - pad_min;
    vec2 rect_max = i_rect.xy + i_rect.zw + pad_max;
    vec2 screen_pos = mix(rect_min, rect_max, uv);

    vec2 ndc = (screen_pos / pc.screen_size) * 2.0 - 1.0;
    gl_Position = vec4(ndc, 0.0, 1.0);

    vec2 rect_center = i_rect.xy + i_rect.zw * 0.5;
    v_local_pos = screen_pos - rect_center;
    v_rect_half_size = i_rect.zw * 0.5;
    v_radii = i_radii;
    v_fill_color = i_fill_color;
    v_border_color = i_border_color;
    v_shadow_color = i_shadow_color;
    v_shadow_offset = i_shadow.xy;
    v_border_width = i_shadow.z;
    v_shadow_blur = i_shadow.w;
    v_noise = i_noise;
    v_texture_id = i_texture_id;
}
