#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
#
# Copyright Kadir Aydın

# Builds the demo of ../demo for browsers.
#   ./build_web.sh           a small and fast build
#   ./build_web.sh --dev     builds faster, with debug checks
#   ./build_web.sh --serve   also serves it at http://localhost:8080, or the next free port
#   PORT=9000 ./build_web.sh --serve

set -euo pipefail

WEB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$WEB_DIR/../.."
OUT_DIR="$ROOT/target/demo_web"
TARGET_DIR="$ROOT/target/web"

PROFILE=release
SERVE=false
for arg in "$@"; do
    case "$arg" in
        --dev) PROFILE=debug ;;
        --serve) SERVE=true ;;
        *) echo "Unknown option: $arg" >&2; exit 1 ;;
    esac
done

cd "$ROOT"

if ! rustc --print target-libdir --target wasm32-unknown-unknown | xargs test -d; then
    echo "ERROR: Rust cannot build for browsers yet: rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi

# The tool and the library must have the same version.
VERSION="$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')"
LOCAL_BINDGEN="$ROOT/target/tools/bin/wasm-bindgen"
BINDGEN="${WASM_BINDGEN:-wasm-bindgen}"
if [[ -z "${WASM_BINDGEN:-}" && "$("$BINDGEN" --version 2>/dev/null)" != "wasm-bindgen $VERSION" && -x "$LOCAL_BINDGEN" ]]; then
    BINDGEN="$LOCAL_BINDGEN"
fi
if [[ "$("$BINDGEN" --version 2>/dev/null)" != "wasm-bindgen $VERSION" ]]; then
    echo "ERROR: wasm-bindgen $VERSION is needed: cargo install wasm-bindgen-cli --version $VERSION" >&2
    exit 1
fi

echo "==> [1/2] Building demo.wasm..."
FLAGS=()
[[ "$PROFILE" == release ]] && FLAGS+=(--release)
cargo build --example demo --target wasm32-unknown-unknown --target-dir "$TARGET_DIR" "${FLAGS[@]}"

echo "==> [2/2] Writing the page..."
mkdir -p "$OUT_DIR"
"$BINDGEN" --target web --no-typescript --out-dir "$OUT_DIR" \
    "$TARGET_DIR/wasm32-unknown-unknown/$PROFILE/examples/demo.wasm"
cp "$WEB_DIR/index.html" "$OUT_DIR/"
if [[ "$PROFILE" == release ]] && command -v wasm-opt >/dev/null; then
    wasm-opt -Oz --all-features -o "$OUT_DIR/demo_bg.wasm" "$OUT_DIR/demo_bg.wasm"
fi

echo "==> Done: $OUT_DIR"
if $SERVE; then
    exec python3 - "$OUT_DIR" "${PORT:-}" <<'PY'
import functools
import http.server
import sys

folder, port = sys.argv[1:]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=folder)
for port in [int(port)] if port else range(8080, 8100):
    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", port), handler)
        break
    except OSError as e:
        print(f"    port {port}: {e.strerror}", flush=True)
else:
    sys.exit("ERROR: no free port; choose another one with PORT=...")
print(f"==> http://127.0.0.1:{port}  (Ctrl+C stops it)", flush=True)
try:
    server.serve_forever()
except KeyboardInterrupt:
    pass
PY
fi
