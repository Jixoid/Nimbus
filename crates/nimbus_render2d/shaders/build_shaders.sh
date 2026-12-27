#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
#
# Copyright Kadir Aydın

# Compiles the canvas shaders with QW (https://github.com/Jixoid/QW). The results are committed, so
# only a change of a `.qw` file needs this. `QW` is the path of the `qw` program.

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"
QW="${QW:-qw}"
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT

compile() { # source, target, result, options
	"$QW" compile -O2 --path "$1" --outdir "$OUT" --target "$2" -o "$3" "${@:4}"
	echo "$3"
}

compile render2d.qw spirv64-unknown-vulkan1.1 render2d.spv
compile render2d_array.qw spirv64-unknown-vulkan1.1 render2d_array.spv
# WebGPU's y axis points up.
compile render2d.qw wgsl-unknown-webgpu render2d.wgsl --flip-y
