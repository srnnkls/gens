# shellcheck shell=bash

registry=$(cd "$TESTDIR/../../registry" && pwd -P)
export registry
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$TESTDIR/../../Cargo.toml" | head -n 1)
project="$PWD/project"
mkdir -p "$project"

# phora's git mirrors and gens' store of registries stay inside the test directory.
export XDG_CACHE_HOME="$PWD/.cache"
# The registration for the Nickel language server lands in the test's own data directory.
export HOME="$PWD/home" XDG_DATA_HOME="$PWD/.local/share"
mkdir -p "$HOME" "$XDG_DATA_HOME"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=gens GIT_AUTHOR_EMAIL=gens@example.com GIT_COMMITTER_NAME=gens GIT_COMMITTER_EMAIL=gens@example.com

# gens's core library, fetched from a local repository holding it at the running gens's tag.
export GENS_CORE_GIT="$PWD/gens-git"
mkdir -p "$GENS_CORE_GIT"
cp -R "$TESTDIR/../../core" "$GENS_CORE_GIT/core"
git -C "$GENS_CORE_GIT" init -q -b main
git -C "$GENS_CORE_GIT" add core
git -C "$GENS_CORE_GIT" commit -qm "core"
git -C "$GENS_CORE_GIT" tag "v$version"
