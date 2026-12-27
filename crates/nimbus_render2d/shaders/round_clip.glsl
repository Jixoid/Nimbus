// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın

// The rounded clip of the batch, in pixels of the target. Every fragment shader includes this.
layout(push_constant) uniform RoundClip {
    layout(offset = 16) vec4 rect;    // left, top, right, bottom
    layout(offset = 32) vec4 radii;   // tl, tr, br, bl; all zero where nothing is clipped
} round_clip;

float round_clip_coverage() {
    if (round_clip.radii == vec4(0.0)) return 1.0;
    vec2 half_size = (round_clip.rect.zw - round_clip.rect.xy) * 0.5;
    vec2 p = gl_FragCoord.xy - round_clip.rect.xy - half_size;
    vec4 r = round_clip.radii;
    float rad = (p.x > 0.0) ? ((p.y > 0.0) ? r.z : r.y) : ((p.y > 0.0) ? r.w : r.x);
    rad = min(rad, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + vec2(rad);
    float dist = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - rad;
    return clamp(0.5 - dist, 0.0, 1.0);
}
