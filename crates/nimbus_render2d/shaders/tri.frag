// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

#version 450
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec2 v_pos;
layout(location = 1) flat in vec2 v_p0;
layout(location = 2) flat in vec2 v_p1;
layout(location = 3) flat in vec2 v_p2;
layout(location = 4) flat in float v_radius;
layout(location = 5) flat in vec4 v_color;

layout(location = 0) out vec4 out_color;

#include "round_clip.glsl"

float sd_triangle(vec2 p, vec2 p0, vec2 p1, vec2 p2) {
    vec2 e0 = p1 - p0;
    vec2 e1 = p2 - p1;
    vec2 e2 = p0 - p2;
    vec2 v0 = p - p0;
    vec2 v1 = p - p1;
    vec2 v2 = p - p2;
    vec2 pq0 = v0 - e0 * clamp(dot(v0, e0) / max(dot(e0, e0), 1e-6), 0.0, 1.0);
    vec2 pq1 = v1 - e1 * clamp(dot(v1, e1) / max(dot(e1, e1), 1e-6), 0.0, 1.0);
    vec2 pq2 = v2 - e2 * clamp(dot(v2, e2) / max(dot(e2, e2), 1e-6), 0.0, 1.0);
    float area2 = e0.x * e2.y - e0.y * e2.x;
    float s = sign(area2);
    vec2 d = min(min(
        vec2(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x)),
        vec2(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x))),
        vec2(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x))
    );
    return -sqrt(d.x) * sign(d.y);
}

void main() {
    vec2 e0 = v_p1 - v_p0;
    vec2 e2 = v_p0 - v_p2;
    if (abs(e0.x * e2.y - e0.y * e2.x) < 1e-5) {
        discard;
    }

    float dist = sd_triangle(v_pos, v_p0, v_p1, v_p2) - v_radius;
    float aa = max(fwidth(dist), 0.75);
    float coverage = clamp(0.5 - dist / aa, 0.0, 1.0);
    float alpha = v_color.a * coverage * round_clip_coverage();

    if (alpha <= 0.001) {
        discard;
    }

    out_color = vec4(v_color.rgb, alpha);
}
