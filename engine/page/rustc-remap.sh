#!/bin/sh
# rustc for the module's build (see ../build.sh): the absolute paths rustc writes into panic
# messages are mapped to fixed ones, so that the module is the same file wherever it is built.
exec "$@" "--remap-path-prefix=$REMAP_SYSROOT=/rustc/$REMAP_COMMIT" "--remap-path-prefix=$REMAP_CARGO=/cargo" "--remap-path-prefix=$REMAP_ENGINE=/engine"
