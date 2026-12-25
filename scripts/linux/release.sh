#!/usr/bin/env bash
# Prepares a release: runs the checks, then lets cargo-release bump the version, write the
# changelog, commit and tag. It asks before it changes anything, and it never pushes.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

for tool in cargo-release git-cliff; do
    if ! command -v "$tool" >/dev/null; then
        echo "$tool is missing. Run scripts/linux/setup.sh release" >&2
        exit 1
    fi
done
branch="$(git branch --show-current)"
if [[ $branch != main ]]; then
    echo "Releases are made from main, and this is \"$branch\"." >&2
    exit 1
fi
if [[ -n $(git status --porcelain) ]]; then
    echo "Commit or set aside your changes first." >&2
    exit 1
fi
next="$(git cliff --bumped-version)"
next="${next#v}"
if git rev-parse -q --verify "refs/tags/v$next" >/dev/null; then
    echo "v$next is already tagged, so there is nothing new to release." >&2
    exit 1
fi

echo "Next version: $next"
scripts/linux/check.sh
cargo release "$next" --execute
# Answering no to cargo-release also ends without an error.
if ! git rev-parse -q --verify "refs/tags/v$next" >/dev/null; then
    echo "Nothing was released." >&2
    exit 1
fi

cat <<END

v$next is ready on this computer. To start the release build on GitHub:
  git push origin main --follow-tags
When the build has finished, sign it on the computer that has the update key:
  scripts/windows/sign-release.bat $next
END
