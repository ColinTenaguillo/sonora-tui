#!/usr/bin/env bash
# Links each commit author the changelog names without a link to their
# GitHub account: `scripts/credit-authors.sh [CHANGELOG.md]`.
#
# cog knows a commit's author by name alone, and links only the names
# cog.toml lists; GitHub knows whose account each commit is. cog bump runs
# this after writing the changelog and before the version commit (cog.toml),
# so the file and the release notes dist takes from it credit whoever
# contributed. A line cog wrote ends in "(…/commit/<sha>)) - <name>"; a
# linked one in "- [@login](…)" and is left as it is, as are bots and any
# commit GitHub cannot place, which keep their name. Needs `gh` signed in;
# without it, every name stays as cog wrote it.
set -uo pipefail

file=${1:-CHANGELOG.md}
repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner 2>/dev/null) || exit 0
pattern='/commit/([0-9a-f]{40})\)\) - ([^[].*)$'
credited=$(mktemp)
while IFS= read -r line || [[ -n $line ]]; do
    if [[ $line =~ $pattern ]]; then
        sha=${BASH_REMATCH[1]}
        name=${BASH_REMATCH[2]}
        login=$(gh api "repos/$repo/commits/$sha" --jq '.author.login // empty' 2>/dev/null)
        if [[ -n $login && $login != *"[bot]" ]]; then
            line="${line%" - $name"} - [@$login](https://github.com/$login)"
        fi
    fi
    printf '%s\n' "$line"
done <"$file" >"$credited"
cat "$credited" >"$file"
rm -f "$credited"
