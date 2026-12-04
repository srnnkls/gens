# shellcheck shell=bash

registry=$(cd "$TESTDIR/../../registry" && pwd -P)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$TESTDIR/../../Cargo.toml" | head -n 1)
project="$PWD/project"
mkdir -p "$project"

# phora's git mirrors and gens' store of registries stay inside the test directory.
export XDG_CACHE_HOME="$PWD/.cache"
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

# macOS reports the tempdir under /private; collapse both forms to <ROOT>.
# The core repository's commit, in full or abbreviated, is written as <core>.
normalize() {
	core=$(git -C "$GENS_CORE_GIT" rev-parse HEAD)
	sed -e "s#${registry}#<REGISTRY>#g" -e "s#/private${PWD}#<ROOT>#g" -e "s#${PWD}#<ROOT>#g" -e "s/${core}/<core>/g" -e "s/${core:0:7}/<core>/g"
}

# Counts a sync's outcomes per file, for syncs too long to list unit by unit.
outcomes() {
	awk -F'[#:] ' '{ split($1, unit, "#"); split($2, outcome, " "); print unit[1], outcome[1] }' | sort | uniq -c
}

run() {
	"$@" 2>&1 | normalize
	return "${PIPESTATUS[0]}"
}

gens_sync() {
	run gens sync "$project" --registry loqui="$registry/loqui" "$@"
}

gens_explain() {
	run gens explain "$project" "$1"
}

declare_setup() {
	printf 'let loqui = import loqui in\n{ registries.loqui.git = "https://github.com/srnnkls/loqui" }\n& loqui.rust\n& {\n%s\n}\n' "$1" >"$project/gens.ncl"
}

add_crate() {
	mkdir -p "$project/$1/src"
	printf '[package]\nname = "%s"\nversion = "0.1.0"\n' "${1##*/}" >"$project/$1/Cargo.toml"
}

# A git repository holding the loqui registry, for syncs that fetch it.
loqui_repo() {
	loqui_git="$PWD/loqui-git"
	cp -R "$registry/loqui" "$loqui_git"
	git -C "$loqui_git" init -q -b main
	git -C "$loqui_git" add main.ncl manifest.ncl packages
	git -C "$loqui_git" commit -qm "loqui"
}

# Abbreviated commits, which change whenever the registry does.
commits() {
	sed -E 's/[0-9a-f]{7}/<commit>/g'
}

# The registry's current commit, in full or abbreviated, written as <head>.
head_commit() {
	sed -e "s/$(git -C "$loqui_git" rev-parse HEAD)/<head>/g" -e "s/$(git -C "$loqui_git" rev-parse --short=7 HEAD)/<head>/g"
}
