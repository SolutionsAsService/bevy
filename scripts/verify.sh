#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
bin="$root/target/release/bevy-jayzee"
for bodies in 500 2000 5000; do
  "$bin" bench "$bodies" 300
done
"$bin" det 2000 300
# No network check here: the binary has no server or client subcommand to run one with.
