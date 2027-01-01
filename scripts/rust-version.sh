#!/bin/sh
# The Rust version that the workflows install, and the only place that has it.
# Prints it as a step output: scripts/rust-version.sh >>"$GITHUB_OUTPUT"
# renovate: datasource=github-releases depName=rust-lang/rust
RUST_VERSION=1.101.0
echo "version=$RUST_VERSION"
