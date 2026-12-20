#!/bin/sh
# Builds the page's module (page/, with the engine, relaxation and axtb in it) to WebAssembly
# and puts it next to the engine (engine/chemsim_page.wasm), where the page loads it from,
# and records what it was built from (engine/chemsim_page.json).
#
# The target is the one with threads (wasm32-wasip1-threads): the module starts two threads
# of its own, for pictures and for relaxations, and they share its memory.
#
# The module is reproducible: the same sources, axtb commit and toolchain (pinned in
# rust-toolchain.toml) give the same file in any directory on any machine. For that:
#  - the absolute paths rustc writes into panic messages are mapped to fixed ones by
#    page/rustc-remap.sh: the toolchain's sources to /rustc/<its commit> (as in the standard
#    library it ships), the cargo registry to /cargo, this directory to /engine;
#  - axtb lies inside the cargo workspace (Cargo.toml here), so that cargo hashes its path
#    relative to the workspace rather than as an absolute one.
# The paths are mapped by a rustc wrapper rather than through RUSTFLAGS, which would also go
# into those hashes.
set -e
cd "$(dirname "$0")"
REMAP_ENGINE=$(pwd)
REMAP_SYSROOT=$(rustc --print sysroot)/lib/rustlib/src/rust
REMAP_COMMIT=$(rustc -vV | sed -n 's/^commit-hash: //p')
REMAP_CARGO=${CARGO_HOME:-$HOME/.cargo}
export REMAP_ENGINE REMAP_SYSROOT REMAP_COMMIT REMAP_CARGO
RUSTC_WRAPPER="$PWD/page/rustc-remap.sh" cargo build --release --lib --package chemsim-page --target wasm32-wasip1-threads
cp target/wasm32-wasip1-threads/release/chemsim_page.wasm chemsim_page.wasm
node cli/module-info.mjs --write
