#!/bin/sh
# Builds the GFN2-xTB WebAssembly module and puts it next to the engine (engine/xtb_wasm.wasm),
# where the app and node load it from, records what it was built from (engine/xtb_wasm.json),
# and builds the native reference program.
#
# The module is reproducible: the same sources, axtb commit and toolchain (pinned in
# rust-toolchain.toml) give the same file in any directory on any machine. For that:
#  - the absolute paths rustc writes into panic messages are mapped to fixed ones by
#    xtb-wasm/rustc-remap.sh: the toolchain's sources to /rustc/<its commit> (as in the standard
#    library it ships), the cargo registry to /cargo, this directory to /engine;
#  - axtb lies inside the cargo workspace (Cargo.toml here), so that cargo hashes its path
#    relative to the workspace rather than as an absolute one.
# The paths are mapped by a rustc wrapper rather than through RUSTFLAGS, which would also go
# into those hashes.
set -e
cd "$(dirname "$0")/xtb-wasm"
REMAP_ENGINE=$(cd .. && pwd)
REMAP_SYSROOT=$(rustc --print sysroot)/lib/rustlib/src/rust
REMAP_COMMIT=$(rustc -vV | sed -n 's/^commit-hash: //p')
REMAP_CARGO=${CARGO_HOME:-$HOME/.cargo}
export REMAP_ENGINE REMAP_SYSROOT REMAP_COMMIT REMAP_CARGO
RUSTC_WRAPPER="$PWD/rustc-remap.sh" cargo build --release --lib --target wasm32-wasip1
cp ../target/wasm32-wasip1/release/xtb_wasm.wasm ../xtb_wasm.wasm
node ../cli/module-info.mjs --write
cargo build --release --bin native
