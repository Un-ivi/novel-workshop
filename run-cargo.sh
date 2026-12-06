#!/bin/bash
export CARGO_HOME='D:\AI\gook\.tooling\cargo'
export RUSTUP_HOME='D:\AI\gook\.tooling\rustup'
export PATH="$CARGO_HOME/bin:$PATH"
cd /d/AI/gook/novel-workshop-tauri/src-tauri || exit 1
cargo test 2>&1 | tail -35
