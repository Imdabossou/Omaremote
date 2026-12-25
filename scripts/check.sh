#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Everything that must pass before a commit.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
desktop-file-validate data/*.desktop
