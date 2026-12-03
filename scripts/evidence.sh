#!/usr/bin/env bash
# Fetches the recorded evidence SQLBabel's checks read, from the evidence repository evidence.toml pins.
#
# Usage: scripts/evidence.sh path DIALECT | refresh [DIALECT] | clone | pin DIALECT [REV] | dialects |
#        commits | prune
#   path      Makes sure the snapshot of the commit evidence.toml pins for DIALECT is there and
#             verified, then prints its absolute path, and nothing else, on stdout. REFRESH=1 does
#             what refresh does. EVIDENCE=working prints the clone's unpinned working tree instead, to
#             check recordings before they are pinned.
#   refresh   Fetches DIALECT's pinned commit (every pin's, without DIALECT), extracts and verifies its
#             snapshot again, and prints its path.
#   clone     Clones the evidence repository, unless the clone is there.
#   pin       Fetches the clone, then writes REV's commit (default origin/main) and its content hash
#             into DIALECT's pin in evidence.toml, adding the pin when there is none.
#   dialects  Prints the dialect of every pin, one per line.
#   commits   Prints each pinned commit and its content hash once, sorted: what the snapshots hold.
#   prune     Deletes the snapshots of commits no pin names.
#
# evidence.toml pins each dialect's evidence on its own: a [pins.<dialect>] table with the commit and
# content_sha256, so moving one dialect's pin changes no other dialect's evidence. A dialect with no
# pin has no evidence; nothing falls back to another dialect's pin. The clone is $EVIDENCE_DIR (default
# .evidence/clone), cloned with --no-checkout from evidence.toml's repository, or from
# $EVIDENCE_REPOSITORY when set. Checks read only .evidence/pinned/<commit>/, the read-only files of a
# pinned commit, never the clone's branches or working tree; pins of the same commit share its one
# snapshot. A snapshot is verified once against content_sha256, and .evidence/pinned/<commit>.verified
# records that; after that it is read without hashing or the network. content_sha256 is the SHA-256 of
# one `<sha256>  <path>` line per regular file of the commit, sorted bytewise by path: what
# `find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum` prints. It covers
# every file of the commit, so every file a dialect reads, its own and the shared ones alike.
# SQLBABEL_ROOT (default this script's checkout) is the checkout whose evidence.toml and .evidence/
# are used. Messages go to stderr; exits 2 when the evidence cannot be had or verified.
set -euo pipefail

root=$(cd "${SQLBABEL_ROOT:-$(dirname "${BASH_SOURCE[0]}")/..}" && pwd)
pin_file=$root/evidence.toml
clone=${EVIDENCE_DIR:-$root/.evidence/clone}
case $clone in /*) ;; *) clone=$PWD/$clone ;; esac
pinned=$root/.evidence/pinned
# The extraction in progress, removed if the script stops before it is in place.
work=
trap '[ -z "$work" ] || discard "$work"' EXIT

say() { echo "evidence: $*" >&2; }
fail() {
  say "$@"
  exit 2
}
# A path as messages show it: relative to the checkout when inside it.
shown() { case $1 in "$root"/*) echo "${1#"$root"/}" ;; *) echo "$1" ;; esac }
# Removes a directory tree, read-only or not.
discard() {
  chmod -R u+w "$1" 2>/dev/null || true
  rm -rf "$1"
}

# The value of `key = "value"` in evidence.toml's table $1 ("" for the top level, before any table).
toml_value() {
  awk -v section="$1" -v key="$2" '
    /^[[:space:]]*\[/ { current = $0; sub(/[[:space:]]+$/, "", current); next }
    current == section && $0 ~ ("^" key "[[:space:]]*=[[:space:]]*\"[^\"]*\"[[:space:]]*$") {
      sub(/^[^"]*"/, ""); sub(/"[[:space:]]*$/, ""); print; exit
    }
  ' "$pin_file"
}

# The dialect of every [pins.<dialect>] table, in file order.
pinned_dialects() {
  [ -f "$pin_file" ] || fail "$(shown "$pin_file") is missing"
  sed -n -E 's/^\[pins\.([a-z][a-z0-9_]*)\][[:space:]]*$/\1/p' "$pin_file"
}

read_repository() {
  [ -f "$pin_file" ] || fail "$(shown "$pin_file") is missing"
  repository=${EVIDENCE_REPOSITORY:-$(toml_value "" repository)}
  [ -n "$repository" ] || fail "evidence.toml names no repository"
}

# Reads dialect $1's pin: its commit and content hash, and where its snapshot goes.
read_pin() {
  dialect=$1
  [[ $dialect =~ ^[a-z][a-z0-9_]*$ ]] || fail "'$dialect' is not a dialect name"
  read_repository
  commit=$(toml_value "[pins.$dialect]" commit)
  content_sha256=$(toml_value "[pins.$dialect]" content_sha256)
  [ -n "$commit$content_sha256" ] ||
    fail "evidence.toml pins no evidence for $dialect: add [pins.$dialect] with 'scripts/evidence.sh pin $dialect'"
  [[ $commit =~ ^[0-9a-f]{40}$ ]] ||
    fail "evidence.toml's $dialect commit is not a 40-digit lower-case hex SHA"
  [[ $content_sha256 =~ ^[0-9a-f]{64}$ ]] ||
    fail "evidence.toml's $dialect content_sha256 is not a 64-digit lower-case hex SHA-256"
  snapshot=$pinned/$commit
  stamp=$pinned/$commit.verified
}

ensure_clone() {
  [ ! -e "$clone/.git" ] || return 0
  mkdir -p "$(dirname "$clone")"
  git clone --quiet --no-checkout "$repository" "$clone" 2>/dev/null ||
    fail "cloning $repository into $(shown "$clone") failed. Connect to the network with access to the evidence repository and try again, or set EVIDENCE_DIR to an existing clone."
}

has_commit() { git -C "$clone" cat-file -e "$commit^{commit}" 2>/dev/null; }

# Fetches the pinned commit by its SHA, or every branch when the server refuses that.
fetch_commit() {
  git -C "$clone" fetch --quiet origin "$commit" 2>/dev/null ||
    git -C "$clone" fetch --quiet origin 2>/dev/null
}

verified() { [ -d "$snapshot" ] && [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$content_sha256" ]; }

content_hash() {
  (cd "$1" && find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 -r sha256sum -- |
    sha256sum | cut -d ' ' -f 1)
}

# Extracts the files of $commit into $work, a new directory beside the snapshots.
extract() {
  mkdir -p "$pinned"
  work=$(mktemp -d "$pinned/.tmp-$commit.XXXXXX")
  chmod u=rwx,go=rx "$work"
  git -C "$clone" archive --format=tar "$commit" | tar -x -C "$work" ||
    fail "extracting commit ${commit:0:7} from $(shown "$clone") failed"
}

# Puts the verified extraction in $work in place of any older snapshot, read-only, and stamps it.
install_snapshot() {
  local old=$pinned/.old-$commit.$$
  chmod -R a-w "$work"
  rm -f "$stamp"
  if [ -e "$snapshot" ]; then mv -T "$snapshot" "$old"; fi
  # Another run that put the same commit in place first leaves this extraction unused.
  if mv -T "$work" "$snapshot" 2>/dev/null; then work=; fi
  [ ! -e "$old" ] || discard "$old"
  [ -d "$snapshot" ] || fail "could not put the snapshot of commit ${commit:0:7} in $(shown "$snapshot")"
  printf '%s\n' "$content_sha256" >"$stamp.$$"
  mv -f "$stamp.$$" "$stamp"
}

# Makes sure the pinned snapshot of dialect $2 is in place and verified, fetching and extracting it
# when it is not, or always when $1 is 1, and prints its path.
ensure_pinned() {
  local actual
  read_pin "$2"
  if [ "$1" = 0 ] && verified; then
    echo "$snapshot"
    return
  fi
  ensure_clone
  if [ "$1" = 1 ] || ! has_commit; then
    if ! fetch_commit; then
      has_commit ||
        fail "commit ${commit:0:7} (pinned for $dialect in evidence.toml) is not in $(shown "$clone"), and fetching it failed. Connect to the network and run 'make evidence-refresh', or set EVIDENCE_DIR to a clone that contains it."
      say "fetching commit ${commit:0:7} failed; extracting it again from $(shown "$clone")"
    fi
    has_commit ||
      fail "commit ${commit:0:7} (pinned for $dialect in evidence.toml) is not in the evidence repository $(git -C "$clone" remote get-url origin). Push it there, or pin a commit that is."
  fi
  extract
  actual=$(content_hash "$work")
  if [ "$actual" != "$content_sha256" ]; then
    discard "$work"
    work=
    fail "content hash mismatch for commit ${commit:0:7}: evidence.toml's $dialect pin expects $content_sha256, but its files hash to $actual"
  fi
  install_snapshot
  echo "$snapshot"
}

# Refetches and verifies again the snapshot of dialect $1, or of every pin when $1 is empty, once per
# commit, and prints each path.
refresh() {
  local each seen=
  for each in ${1:-$(pinned_dialects)}; do
    read_pin "$each"
    case " $seen " in *" $commit "*) continue ;; esac
    seen="$seen $commit"
    ensure_pinned 1 "$each"
  done
}

# Writes commit $2 and content hash $3 into dialect $1's pin, adding the pin when there is none.
write_pin() {
  local updated=$pin_file.$$
  if grep -qE "^\[pins\.$1\][[:space:]]*$" "$pin_file"; then
    awk -v section="[pins.$1]" -v commit="$2" -v hash="$3" '
      /^[[:space:]]*\[/ { current = $0; sub(/[[:space:]]+$/, "", current) }
      current == section && /^commit[[:space:]]*=/ { print "commit = \"" commit "\""; next }
      current == section && /^content_sha256[[:space:]]*=/ { print "content_sha256 = \"" hash "\""; next }
      { print }
    ' "$pin_file" >"$updated"
  else
    { cat "$pin_file"; printf '\n[pins.%s]\ncommit = "%s"\ncontent_sha256 = "%s"\n' "$1" "$2" "$3"; } >"$updated"
  fi
  mv -f "$updated" "$pin_file"
}

# Pins the commit $2 names (default origin/main) and the content hash of its files for dialect $1.
pin() {
  local rev=${2:-origin/main}
  dialect=${1:-}
  [[ $dialect =~ ^[a-z][a-z0-9_]*$ ]] ||
    fail "name the dialect to pin, as in 'scripts/evidence.sh pin postgres [REV]'"
  read_repository
  ensure_clone
  git -C "$clone" fetch --quiet origin 2>/dev/null ||
    fail "fetching $(shown "$clone") from origin failed. Connect to the network and try again."
  commit=$(git -C "$clone" rev-parse --verify --quiet "$rev^{commit}") ||
    fail "'$rev' names no commit in $(shown "$clone")"
  snapshot=$pinned/$commit
  stamp=$pinned/$commit.verified
  if [ -f "$stamp" ] && [ -d "$snapshot" ]; then
    content_sha256=$(cat "$stamp")
  else
    extract
    content_sha256=$(content_hash "$work")
    install_snapshot
  fi
  write_pin "$dialect" "$commit" "$content_sha256"
  if [ "$(toml_value "[pins.$dialect]" commit)" != "$commit" ] ||
    [ "$(toml_value "[pins.$dialect]" content_sha256)" != "$content_sha256" ]; then
    fail "could not write the $dialect pin into evidence.toml"
  fi
  say "pinned commit $commit, content_sha256 $content_sha256, for $dialect in evidence.toml"
}

# Prints each pinned commit and its content hash once, sorted.
pinned_commits() {
  local each
  for each in $(pinned_dialects); do
    read_pin "$each"
    echo "$commit $content_sha256"
  done | LC_ALL=C sort -u
}

# Deletes the snapshots, and their stamps, of commits no pin names.
prune() {
  local each kept=" " entry name
  for each in $(pinned_dialects); do
    read_pin "$each"
    kept="$kept$commit "
  done
  [ -d "$pinned" ] || return 0
  for entry in "$pinned"/*; do
    name=${entry##*/}
    name=${name%.verified}
    [[ $name =~ ^[0-9a-f]{40}$ ]] || continue
    case $kept in *" $name "*) continue ;; esac
    [ -d "$entry" ] && say "removing the snapshot of commit ${name:0:7}, which no pin names"
    discard "$entry"
  done
}

case ${1:-} in
path)
  [ -n "${2:-}" ] || fail "name the dialect, as in 'scripts/evidence.sh path postgres'"
  case ${EVIDENCE:-} in
  working)
    read_pin "$2"
    ensure_clone
    say "EVIDENCE=working: reading the unpinned working tree of $(shown "$clone"), not the commit evidence.toml pins for $2"
    echo "$clone"
    ;;
  '') if [ "${REFRESH:-}" = 1 ]; then ensure_pinned 1 "$2"; else ensure_pinned 0 "$2"; fi ;;
  *) fail "EVIDENCE is '$EVIDENCE': set it to 'working' to read the clone's working tree, or unset it" ;;
  esac
  ;;
refresh) refresh "${2:-}" ;;
clone)
  read_repository
  ensure_clone
  ;;
pin) pin "${2:-}" "${3:-}" ;;
dialects) pinned_dialects ;;
commits) pinned_commits ;;
prune) prune ;;
*)
  echo "usage: scripts/evidence.sh path DIALECT | refresh [DIALECT] | clone | pin DIALECT [REV] | dialects | commits | prune" >&2
  exit 2
  ;;
esac
