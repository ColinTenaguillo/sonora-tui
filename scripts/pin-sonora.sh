#!/usr/bin/env bash
# Moves every git dependency on sonorahq/sonora to one commit, by default the
# head of its main, and makes Cargo.toml's [patch.crates-io] table a copy of
# sonora's own at that commit: a dependency's patches are not applied to the
# crates that use it, and `music` only builds against them.
#
# Prints changed=, old=, new= and subject= lines, for $GITHUB_OUTPUT.
set -euo pipefail
cd "$(dirname "$0")/.."

old=$(sed -nE 's#^music = \{ git = "https://github.com/sonorahq/sonora", rev = "([0-9a-f]+)".*#\1#p' Cargo.toml)
new=${1:-$(git ls-remote https://github.com/sonorahq/sonora HEAD | cut -f1)}
# Two lines: set -e does not stop at a test that fails before an &&.
test -n "$old"
test -n "$new"
if [ "$old" = "$new" ]; then echo "changed=false"; exit 0; fi

theirs=$(mktemp)
trap 'rm -f "$theirs" Cargo.toml.new' EXIT
curl -fsSL "https://raw.githubusercontent.com/sonorahq/sonora/$new/Cargo.toml" > "$theirs"

# The table's lines, comments included, up to the next table; $( ) drops the
# blank lines at its end.
patches() { awk '/^\[/ { inside = ($0 == "[patch.crates-io]"); next } inside' "$1"; }
wanted=$(patches "$theirs")
test -n "$wanted"

wanted="$wanted" awk -v old="$old" -v new="$new" '
  /^\[/ && skipping { skipping = 0; print "" }
  skipping { next }
  { gsub(old, new) }
  $0 == "[patch.crates-io]" { print; print ENVIRON["wanted"]; skipping = 1; next }
  { print }
' Cargo.toml > Cargo.toml.new
mv Cargo.toml.new Cargo.toml

if grep -q "$old" Cargo.toml || [ "$(patches Cargo.toml)" != "$wanted" ]; then
  echo "Cargo.toml still names sonora@${old:0:7} or its patches differ from sonora's" >&2
  exit 1
fi

echo "changed=true"
echo "old=${old:0:7}"
echo "new=${new:0:7}"
echo "subject=build(deps): move sonora's crates from sonorahq/sonora@${old:0:7} to ${new:0:7}"
