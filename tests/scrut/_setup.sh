# shellcheck shell=bash

registry=$(cd "$TESTDIR/../../registry" && pwd -P)
project="$PWD/project"
mkdir -p "$project"

# macOS reports the tempdir under /private; collapse both forms to <ROOT>.
normalize() {
	sed -e "s#${registry}#<REGISTRY>#g" -e "s#/private${PWD}#<ROOT>#g" -e "s#${PWD}#<ROOT>#g"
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
	run gens sync "$project" --registry "$registry" "$@"
}

gens_explain() {
	run gens explain "$project" "$1"
}

declare_setup() {
	printf 'let loqui = import "loqui/gens.ncl" in\nloqui.rust & {\n%s\n}\n' "$1" >"$project/gens.ncl"
}

add_crate() {
	mkdir -p "$project/$1/src"
	printf '[package]\nname = "%s"\nversion = "0.1.0"\n' "${1##*/}" >"$project/$1/Cargo.toml"
}
