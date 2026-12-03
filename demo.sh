#!/usr/bin/env bash
# Walks one project from a single crate to a workspace and back, printing each sync. The project
# declares its setup in gens.ncl by merging the loqui registry's rust package.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
gens="$here/target/debug/gens"
registries=$(mktemp -d)
project=$(mktemp -d)
trap 'rm -rf "$project" "$registries"' EXIT

sync() { echo "\$ gens sync $*"; "$gens" sync "$project" --registry "$here/registry" "$@"; }
explain() { echo "\$ gens explain $1"; "$gens" explain "$project" "$1"; }
expect_failure() { if "$@"; then echo "expected failure" >&2; exit 1; fi; }
step() { printf '\n== %s\n' "$1"; }
declare_setup() { printf 'let loqui = import "loqui/gens.ncl" in\nloqui.rust & {\n%s\n}\n' "$1" >"$project/gens.ncl"; }
crate() {
  mkdir -p "$project/$1/src"
  printf '[package]\nname = "%s"\nversion = "0.1.0"\n' "${1##*/}" >"$project/$1/Cargo.toml"
}

step "single crate: the lint table lands in [lints], the user's comment stays"
cat >"$project/Cargo.toml" <<'EOF'
# The user's own manifest.
[package]
name = "demo"
version = "0.1.0"

[dependencies]
serde = "1" # pinned by the user
EOF
declare_setup ""
sync
grep -q '^\[lints.clippy\]' "$project/Cargo.toml"
grep -q 'pinned by the user' "$project/Cargo.toml"
grep -q '^max_width = 100' "$project/rustfmt.toml"
sync --check
explain 'Cargo.toml#lints.clippy.todo'
explain 'rustfmt.toml#max_width'

step "the user edits rustfmt.toml: explain says so, sync refuses"
sed -i.bak 's/^max_width = 100/max_width = 120/' "$project/rustfmt.toml"
explain 'rustfmt.toml#max_width'
expect_failure sync
mv "$project/rustfmt.toml.bak" "$project/rustfmt.toml"

step "the project overrides a lint in gens.ncl: | force replaces it, a plain field adds one"
declare_setup '  rust.lints.clippy.todo | force = "warn",
  rust.lints.clippy.print_stdout = "deny",'
sync
grep -q '^todo = "warn"' "$project/Cargo.toml"
grep -q '^print_stdout = "deny"' "$project/Cargo.toml"

step "overriding without | force is refused, naming both values"
declare_setup '  rust.lints.clippy.todo = "warn",'
expect_failure sync
declare_setup '  rust.lints.clippy.todo | force = "warn",
  rust.lints.clippy.print_stdout = "deny",'

step "two packages write the same unit: refused, naming both"
mkdir -p "$registries/extra"
echo '{ other = { values.width = { "rustfmt.toml" = { max_width = 80 } } } }' >"$registries/extra/gens.ncl"
cp "$project/gens.ncl" "$project/gens.ncl.keep"
printf 'let loqui = import "loqui/gens.ncl" in\nloqui.rust & (import "extra/gens.ncl")\n' >"$project/gens.ncl"
echo "\$ gens sync with a second package that also sets max_width"
expect_failure "$gens" sync "$project" --registry "$here/registry" --registry "$registries"
mv "$project/gens.ncl.keep" "$project/gens.ncl"

step "the user edits a managed value: a conflict, nothing written"
sed -i.bak 's/^unimplemented = "deny"/unimplemented = "allow"/' "$project/Cargo.toml"
expect_failure sync
mv "$project/Cargo.toml.bak" "$project/Cargo.toml"

step "the crate grows into a workspace: the table moves, every crate uses the workspace table"
cat >>"$project/Cargo.toml" <<'EOF'

[workspace]
members = ["crates/*"]
EOF
crate crates/alpha
crate crates/beta
sync
grep -q '^\[workspace.lints.clippy\]' "$project/Cargo.toml"
for manifest in Cargo.toml crates/alpha/Cargo.toml crates/beta/Cargo.toml; do
  grep -q '^workspace = true' "$project/$manifest"
done
sync --check

step "the project chooses per-package lints: each member holds the table itself"
declare_setup "  rust.options.lints = 'package,"
sync
grep -q '^\[lints.clippy\]' "$project/crates/alpha/Cargo.toml"
expect_failure grep -q '^lints.workspace' "$project/crates/alpha/Cargo.toml"
expect_failure bash -c "sed -n '/^\\[lints\\]/,/^\\[lints\\./p' '$project/crates/alpha/Cargo.toml' | grep -q 'workspace = true'"
expect_failure grep -q '^\[workspace.lints' "$project/Cargo.toml"
declare_setup ""
sync

step "beta leaves the workspace: what gens wrote there is removed"
sed -i '' 's|^members = \["crates/\*"\]|members = ["crates/*"]\nexclude = ["crates/beta"]|' "$project/Cargo.toml"
sync
expect_failure grep -q '^workspace = true' "$project/crates/beta/Cargo.toml"

step "a project using .rustfmt.toml keeps that name"
dotted=$(mktemp -d)
printf '[package]\nname = "dotted"\nversion = "0.1.0"\n' >"$dotted/Cargo.toml"
echo 'edition = "2024" # the project'"'"'s' >"$dotted/.rustfmt.toml"
cp "$project/gens.ncl" "$dotted/gens.ncl"
echo "\$ gens sync into a project with .rustfmt.toml"
"$gens" sync "$dotted" --registry "$here/registry"
grep -q '^max_width = 100' "$dotted/.rustfmt.toml"
expect_failure test -e "$dotted/rustfmt.toml"
rm -rf "$dotted"

step "final root manifest"
cat "$project/Cargo.toml"
