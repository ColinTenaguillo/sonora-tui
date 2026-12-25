#!/usr/bin/env bash
# Moves `webview` to a commit of sonorahq/sonora, by default the head of its
# main, and every crate taken from sonorahq/sonora-core to the commit sonora
# itself builds with there, so the two are a pair Sonora has built. Makes
# Cargo.toml's [patch.crates-io] table a copy of sonora's own at that commit:
# a dependency's patches are not applied to the crates that use it, and
# `music` only builds against them. Cargo.lock follows, moving no more than
# the new pins need. While sonora builds with the same commit of sonora-core,
# nothing moves: `webview` follows with the next one.
#
# Prints changed=, old=, new= and subject= lines, for $GITHUB_OUTPUT.
set -euo pipefail
cd "$(dirname "$0")/.."

# The commit `crate` is pinned to in the manifest `$2`.
pinned() { sed -nE "s#^$1 = \{ git = \"https://github.com/sonorahq/[a-z-]+\", rev = \"([0-9a-f]+)\".*#\1#p" "$2"; }

old_app=$(pinned webview Cargo.toml)
old=$(pinned music Cargo.toml)
new_app=${1:-$(git ls-remote https://github.com/sonorahq/sonora HEAD | cut -f1)}
# One line each: set -e does not stop at a test that fails before an &&.
test -n "$old_app"
test -n "$old"
test -n "$new_app"

theirs=$(mktemp)
trap 'rm -f "$theirs" Cargo.toml.new' EXIT
curl -fsSL "https://raw.githubusercontent.com/sonorahq/sonora/$new_app/Cargo.toml" > "$theirs"
new=$(pinned music "$theirs")
if [ -z "$new" ]; then
  echo "sonora@${new_app:0:7} pins no commit of sonora-core for music" >&2
  exit 1
fi
if [ "$old" = "$new" ]; then echo "changed=false"; exit 0; fi

# The table's lines, comments included, up to the next table; $( ) drops the
# blank lines at its end.
patches() { awk '/^\[/ { inside = ($0 == "[patch.crates-io]"); next } inside' "$1"; }
wanted=$(patches "$theirs")
test -n "$wanted"
# A patch of a git source is a table of its own, which this does not copy.
if grep '^\[patch\.' "$theirs" | grep -qvx '\[patch\.crates-io\]'; then
  echo "sonora@${new_app:0:7} patches more than crates.io; copy those tables by hand" >&2
  exit 1
fi

# `webview` first: before sonora-core was split off, both were one commit.
wanted="$wanted" awk -v old="$old" -v new="$new" -v old_app="$old_app" -v new_app="$new_app" '
  /^\[/ && skipping { skipping = 0; print "" }
  skipping { next }
  /^webview = / { gsub(old_app, new_app) }
  !/^webview = / { gsub(old, new) }
  $0 == "[patch.crates-io]" { print; print ENVIRON["wanted"]; skipping = 1; next }
  { print }
' Cargo.toml > Cargo.toml.new

# Checked before it replaces Cargo.toml, so a failure leaves it as it was.
if [ "$(pinned webview Cargo.toml.new)" != "$new_app" ] || grep -q "$old" Cargo.toml.new \
  || [ "$(patches Cargo.toml.new)" != "$wanted" ]; then
  echo "the new Cargo.toml still names sonora-core@${old:0:7}, leaves webview behind or its patches differ from sonora's; Cargo.toml is left as it was" >&2
  exit 1
fi
mv Cargo.toml.new Cargo.toml

# A pin can need a newer release of a crate from crates.io than the one
# locked, which cargo will not move unasked: it names the locked one as
# "previously selected package `flate2 v1.1.10`". That one is let move,
# by its version, as the lockfile can hold two of a crate; then each next
# one cargo names, and nothing else, where a plain `cargo update` would
# move every crate, apple-cf included (CONTRIBUTING). A failure here
# leaves Cargo.toml on the new pins, for the lockfile to be settled by
# hand. Cargo's words go to stderr, stdout being $GITHUB_OUTPUT's.
moving=()
until said=$(cargo update --color never --workspace ${moving[@]+"${moving[@]}"} 2>&1); do
  crate=$(sed -nE 's/.*previously selected package `([^ `]+) v([^ `]+)`.*/\1@\2/p' <<<"$said" | head -n1)
  if [ -z "$crate" ] || [[ " ${moving[*]-} " == *" $crate "* ]]; then
    echo "$said" >&2
    exit 1
  fi
  moving+=(-p "$crate")
done
echo "$said" >&2

echo "changed=true"
echo "old=${old:0:7}"
echo "new=${new:0:7}"
echo "subject=build(deps): move sonora's crates from sonorahq/sonora-core@${old:0:7} to ${new:0:7}"
