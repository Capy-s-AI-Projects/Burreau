#!/usr/bin/env bash
# Downloads a Model2Vec model into models/<name>/ and checks it against models/checksums.txt.
# Usage: scripts/fetch-model.sh [model]   (default: potion-base-32M; see models/checksums.txt for the others)
#        scripts/fetch-model.sh --app     the model the app ships: potion-base-32M cut to 256
#                                         dimensions and int8 (models/potion-base-32M-256d-int8)
# Pass --update-checksums to record the hashes of what was downloaded (only when adding a model).
set -euo pipefail
cd "$(dirname "$0")/.."

if command -v shasum >/dev/null; then sha() { shasum -a 256 "$@"; }; else sha() { sha256sum "$@"; }; fi

if [[ "${1:-}" == "--app" ]]; then
  app="models/potion-base-32M-256d-int8"
  if [[ ! -s "$app/model.safetensors" ]] || ! grep " $app/" models/checksums.txt | sha -c --status - 2>/dev/null; then
    "$0" potion-base-32M
    echo "Building $app"
    cargo run --release -q -p burreau-core --example shrink_model
  fi
  if [[ "${2:-}" == "--update-checksums" ]]; then
    grep -v " $app/" models/checksums.txt > models/checksums.tmp || true
    sha "$app"/config.json "$app"/tokenizer.json "$app"/model.safetensors >> models/checksums.tmp
    sort -k2 models/checksums.tmp > models/checksums.txt && rm models/checksums.tmp
    echo "Recorded checksums for $app"
  else
    grep " $app/" models/checksums.txt | sha -c -
  fi
  exit 0
fi

name="${1:-potion-base-32M}"
update=0
[[ "${2:-}" == "--update-checksums" ]] && update=1
dir="models/$name"
mkdir -p "$dir"

for f in config.json tokenizer.json model.safetensors; do
  if [[ ! -s "$dir/$f" ]]; then
    echo "Downloading $name/$f"
    curl -fL --retry 3 -o "$dir/$f.part" "https://huggingface.co/minishlab/$name/resolve/main/$f"
    mv "$dir/$f.part" "$dir/$f"
  fi
done

if [[ $update == 1 ]]; then
  grep -v " $dir/" models/checksums.txt 2>/dev/null > models/checksums.tmp || true
  sha "$dir"/config.json "$dir"/tokenizer.json "$dir"/model.safetensors >> models/checksums.tmp
  sort -k2 models/checksums.tmp > models/checksums.txt && rm models/checksums.tmp
  echo "Recorded checksums for $name"
else
  grep " $dir/" models/checksums.txt | sha -c -
fi
