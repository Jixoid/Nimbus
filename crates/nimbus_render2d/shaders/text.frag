// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

#version 450
#ifdef TEXTURE_ARRAY
#extension GL_EXT_nonuniform_qualifier : require
#endif
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec4 v_color;
layout(location = 2) flat in uint v_texture_id;

layout(location = 0) out vec4 out_color;

#include "round_clip.glsl"

#ifdef TEXTURE_ARRAY
layout(set = 0, binding = 0) uniform sampler2D u_textures[];
#define TEXTURE(id) u_textures[nonuniformEXT(id)]
#else
layout(set = 0, binding = 0) uniform sampler2D u_texture;
#define TEXTURE(id) u_texture
#endif

void main() {
    float alpha = texture(TEXTURE(v_texture_id), v_uv).r * round_clip_coverage();
    if (alpha <= 0.001) {
        discard;
    }
    out_color = vec4(v_color.rgb, v_color.a * alpha);
}
