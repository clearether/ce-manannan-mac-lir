#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
host=$(rustc -vV | awk '/^host:/ { print $2 }')
cargo metadata --format-version 1 --locked --filter-platform "$host" |
  /usr/bin/python3 -c '
import json, sys
packages = json.load(sys.stdin)["packages"]
missing = []
for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
    if package["source"] is None:
        continue
    license = package["license"] or "REVIEW"
    if license == "REVIEW":
        missing.append(package["name"])
    print(package["name"], package["version"], license, package["repository"] or "", sep="\t")
if missing:
    print("ライセンス個別確認が必要な依存:", ", ".join(missing), file=sys.stderr)
' | tee build/dependencies.tsv
