---
shell: tests/scrut/fixture
---

# The suite's shell

Scrut runs each block of this document in the shell its frontmatter names,
`tests/scrut/fixture`. The shell clears the variables git exports to its hooks, so
a block run from a hook builds its repositories in its own directory, and gives the
document a home of its own, `$TMPDIR/env`, so no block reads or writes the user's.

```scrut
$ GIT_DIR=/nonexistent/.git GIT_WORK_TREE=/nonexistent "$TESTDIR/fixture" -c 'git init -q && git rev-parse --git-dir'
.git
```

```scrut
$ echo "$HOME"
*/env (glob)
```

## A project from disk

A document's projects are files in `fixtures/<document>`. `load crate` copies one into a directory of
its name. A name past the dot is a later state: `load crate.renamed` lays the files that changed over
`crate`.

```scrut
$ load crate && load crate.renamed && cat crate/gens.ncl crate/Cargo.toml
{ gens = "0.1" }
[package]
name = "renamed"
version = "0.1.0"
```
