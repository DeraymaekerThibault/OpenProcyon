#!/usr/bin/env bash
# Write the published mod-format schemas: what `--dump-schemas` prints plus the rule vocabulary (`--dump-rule-schema`), into
# schemas/format<N>/ (default: schemas/format1). Format 1 is the v0.3 freeze (OpenProcyon-editor#28): the folder is committed when
# the v0.3 tag is cut, not before; until then run this to see what it would hold. Only our own schema text, no game data.
# `lights.schema.json` is left out: `data/lights.json` stays outside format 1 for v0.3 (the decision's file list), though the
# engine still publishes its schema.
# usage: tools/schemas.sh [out dir]
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-schemas/format1}"
rm -rf "$out"
cargo run --quiet --profile fast --manifest-path game/Cargo.toml -- --dump-schemas "$out"
cargo run --quiet --profile fast --manifest-path game/Cargo.toml -- --dump-rule-schema "$out/rules.schema.json"
rm -f "$out/lights.schema.json"
echo "schemas: wrote $(ls "$out" | wc -l) files to $out"
