#!/bin/sh
# The Rust checks that run both in CI's rust job and in the pre-push hook, so the two cannot drift: the guards (only scripts/rust.sh runs cargo, the workspace crates take the shared settings, every published crate has its npm package's version, every workflow step fails on a failed command inside it), the tests of those guards, formatting, clippy with warnings denied, the tests, and the constructs the derive must refuse to compile. Every cargo invocation is in scripts/rust.sh, against the committed Cargo.lock and the pinned toolchain.
set -eu

cd "$(dirname "$0")/.."

sh scripts/check-cargo-entry.sh
sh scripts/check-scripts-tested.sh
sh scripts/test-check-cargo-entry.sh
sh scripts/test-check-scripts-tested.sh
sh scripts/test-pre-push-rust.sh
sh scripts/test-turbo-scope.sh
sh scripts/test-rust-sh.sh
python3 -I scripts/test_check_workspace_members.py
python3 -I scripts/test_check_tool_pins.py
python3 -I scripts/test_crate_versions.py
python3 -I scripts/test_check_workflow_shells.py
python3 -I scripts/check-workspace-members.py
python3 -I scripts/check-workflow-shells.py
python3 -I scripts/crate-versions.py check
sh scripts/rust.sh fmt
sh scripts/rust.sh clippy
sh scripts/rust.sh test
sh scripts/rust.sh compile-fail
sh scripts/rust.sh xtask schema --check
sh scripts/rust.sh xtask python-stubs --check
