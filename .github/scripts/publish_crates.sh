#!/usr/bin/env bash
# Publishes the workspace's crates to crates.io, each after the crates it depends on.
#
# A crate whose version crates.io already has is skipped, so a re-run after a failed upload
# publishes only what is left. Run it from the workspace root of the release tag.
#
#   CARGO_REGISTRY_TOKEN=... .github/scripts/publish_crates.sh [--dry-run]
#
# --dry-run lists the crates in publishing order and whether crates.io has each, and uploads nothing.
set -euo pipefail

dry_run=false
if [[ "${1:-}" == "--dry-run" ]]; then
  dry_run=true
fi

# Publishable workspace members, each after its in-workspace normal and build dependencies.
crates="$(cargo metadata --format-version 1 --no-deps --locked | python3 -c '
import json, sys
packages = {p["name"]: p for p in json.load(sys.stdin)["packages"] if p["publish"] != []}
order, seen = [], set()
def visit(name):
    if name in seen:
        return
    seen.add(name)
    for dependency in packages[name]["dependencies"]:
        if dependency["name"] in packages and dependency["kind"] != "dev" and dependency["name"] != name:
            visit(dependency["name"])
    order.append(name + " " + packages[name]["version"])
# sqlbabel, which depends on the others, goes last: publish_release.sh reads it as the whole set.
for name in sorted(packages, key=lambda name: (name == "sqlbabel", name)):
    visit(name)
print("\n".join(order))
')"

while read -r crate version; do
  [[ -n "${crate}" ]] || continue
  status="$(curl --silent --output /dev/null --write-out '%{http_code}' --retry 3 \
    --user-agent "sqlbabel-release (https://github.com/sqlstack-io/sqlbabel)" \
    "https://crates.io/api/v1/crates/${crate}/${version}")"
  case "${status}" in
    200)
      echo "${crate} ${version} is on crates.io; skipping."
      continue
      ;;
    404) ;;
    *)
      echo "crates.io answered ${status} for ${crate} ${version}." >&2
      exit 1
      ;;
  esac
  if [[ "${dry_run}" == true ]]; then
    echo "Would publish ${crate} ${version}."
    continue
  fi
  # The workflow verified every package before taking its short-lived token. cargo waits until the
  # index lists the crate, so the next one resolves it.
  cargo publish --locked --no-verify --package "${crate}"
done <<< "${crates}"
