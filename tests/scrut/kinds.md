---
shell: tests/scrut/fixture
---

# Values that change their kind

A package can turn a value into a list, a list into a list of tables, a table into one value.
gens takes out what it wrote and writes what is declared now. What the project added stays, and
what it edited or deleted is not undone.

## A value that turns into a list

A package keeps a crate off every registry, and the project then names one to publish to.

```scrut
$ load crate
```

```scrut
$ gens -C crate sync
Cargo.toml#package.edition: created "2024", from no registry entry
Cargo.toml#package.publish: created false, from no registry entry
```

```scrut
$ load crate.registries
```

`gens trace` tells what the sync will write.

```scrut
$ gens -C crate trace 'Cargo.toml#package.publish[="okafor"]' | head -2
Cargo.toml#package.publish[="okafor"], not in the file
  not in the file; gens writes "okafor"
```

```scrut
$ gens -C crate sync
Cargo.toml#package.publish: removed false, from no registry entry
Cargo.toml#package.publish[="okafor"]: created "okafor", from no registry entry
```

```scrut
$ cat crate/Cargo.toml
[package]
edition = "2024"
publish = ["okafor"]
```

The list is gens's: a second sync has nothing to do, and the value it was comes back.

```scrut
$ gens -C crate sync --check
```

```scrut
$ load crate && gens -C crate sync
Cargo.toml#package.publish: ["okafor"] → false, from no registry entry
```

```scrut
$ cat crate/Cargo.toml
[package]
edition = "2024"
publish = false
```

A value the project edited is not gens's to replace: it conflicts, and the file stays as it is.

```scrut
$ load crate.by-hand
```

```scrut
$ gens -C crate sync
Cargo.toml#package.publish: released to the project, from no registry entry
Cargo.toml#package.publish[="okafor"]: conflict, the file holds something of another kind there that gens did not write
[1]
```

```scrut
$ cat crate/Cargo.toml
[package]
edition = "2024"
publish = true
```

## Every kind into every other, in every format

Two projects write one record of values into a TOML, a JSON and a YAML file. Each value is named
for the kind it was and the kind it turns into.

```scrut
$ load fresh && gens -C fresh sync > /dev/null
```

The first project syncs the values as they were, then as they are now; the second only as they are
now.

```scrut
$ load moved && gens -C moved sync > /dev/null && cp -R moved first
```

```scrut
$ load moved.as-now && gens -C moved sync | grep -c -e conflict -e released
0
[1]
```

The first project's files hold what the second's do; a list that was on one line stays on it.

```scrut
$ load compared
```

```scrut
$ gens -C compared sync
same.json#json: created true, from no registry entry
same.json#toml: created true, from no registry entry
same.json#yaml: created true, from no registry entry
```

A second sync has nothing to do, and each value turns back into what it was.

```scrut
$ gens -C moved sync --check
```

```scrut
$ cp first/values.ncl moved/values.ncl && gens -C moved sync | grep -c -e conflict -e released
0
[1]
```

```scrut
$ load compared.with-first && gens -C compared sync --check
```

## A list the project added to

```scrut
$ load lint
```

```scrut
$ gens -C lint sync > /dev/null && load lint.by-hand && cat lint/lint.toml
select = ["E", "F", "SIM"]
```

The list becomes a list of tables, and the project's element stays in it.

```scrut
$ load lint.rule-tables
```

```scrut
$ gens -C lint sync
lint.toml#select[="E"]: removed "E", from no registry entry
lint.toml#select[="F"]: removed "F", from no registry entry
lint.toml#select[rule="E"]: created { rule = "E" }, from no registry entry
lint.toml#select[rule="E"].level: created "warn", from no registry entry
```

```scrut
$ cat lint/lint.toml
select = ["SIM", { level = "warn", rule = "E" }]
```

A table has no place for it, so the list stays as it is.

```scrut
$ load lint.one-level
```

```scrut
$ gens -C lint sync
lint.toml#select.E: conflict, the file holds something of another kind there that gens did not write
lint.toml#select[rule="E"]: removed { rule = "E" }, from no registry entry
lint.toml#select[rule="E"].level: removed "warn", from no registry entry
[1]
```

```scrut
$ load lint.no-sim && gens -C lint sync > /dev/null && cat lint/lint.toml
select = { E = "warn" }
```

## An element the project deleted

```scrut
$ load deleted
```

```scrut
$ gens -C deleted sync > /dev/null && load deleted.no-f && cp -R deleted dropped
```

The list, now declared as one value, would write the element again. The conflict names it, and
`--replace` does write it.

```scrut
$ load deleted.with-sim
```

```scrut
$ gens -C deleted sync
lint.toml#select[="F"]: conflict, deleted since gens wrote it; gens would write "F", from no registry entry; --replace writes it again
[1]
```

```scrut
$ gens -C deleted sync --replace
lint.toml#select: ["E"] → ["E", "F", "SIM"], from no registry entry
```

A list without the element brings nothing back.

```scrut
$ load dropped && gens -C dropped sync
lint.toml#select: ["E"] → ["E", "SIM"], from no registry entry
lint.toml#select[="F"]: released to the project, from no registry entry
```

## A list the project edited

gens wrote the list as one value, so it cannot tell which elements the project dropped. The
conflict names the list as long as it lacks one that is declared.

```scrut
$ load edited
```

```scrut
$ gens -C edited sync > /dev/null && load edited.by-hand
```

```scrut
$ gens -C edited sync
lint.toml#select: conflict, edited to ["E", "SIM"] since gens wrote it; gens would write ["E", "F"], from no registry entry; --replace replaces it
[1]
```

`--adopt` takes over the element both agree on and leaves the conflict.

```scrut
$ gens -C edited sync --adopt
lint.toml#select: conflict, edited to ["E", "SIM"] since gens wrote it; gens would write ["E", "F"], from no registry entry; --replace replaces it
[1]
```

`--replace` writes the missing element beside the project's own, which it leaves the project's.

```scrut
$ gens -C edited sync --replace
lint.toml#select[="F"]: created "F", from no registry entry
```

```scrut
$ cat edited/lint.toml
select = ["E", "SIM", "F"]
```

```scrut
$ load edited.only-f && gens -C edited sync && cat edited/lint.toml
lint.toml#select[="E"]: removed "E", from no registry entry
select = ["SIM", "F"]
```

`--keep` writes the project's list into `gens.ncl`, and gens keeps it element by element from then
on.

```scrut
$ load registry && load kept
```

```scrut
$ gens -C kept sync > /dev/null && load kept.by-hand && load registry.unfrozen
```

```scrut
$ gens -C kept sync --keep
lint.toml#select: kept in gens.ncl as lint.select
lint.toml#select: released to the project, set in gens.ncl:5
```

```scrut
$ gens -C kept sync --check && cat kept/lint.toml
select = ["E", "SIM"]
```

## Who wrote a value, after it changed its kind

What gens wrote as one value is still what gens wrote once it is declared in parts, and what it
adopted is still adopted.

```scrut
$ mkdir adopted && load wrote
```

```scrut
$ cp wrote/gens.ncl adopted/gens.ncl && load adopted && gens -C wrote sync > /dev/null && gens -C adopted sync --adopt
```

```scrut
$ load wrote.unfrozen && load adopted.unfrozen && gens -C wrote sync --adopt && gens -C adopted sync
```

```scrut
$ gens -C wrote trace 'lint.toml#select' | head -1
lint.toml#select: 2 values, as gens wrote them
```

```scrut
$ gens -C adopted trace 'lint.toml#select' | head -1
lint.toml#select: 2 values, as gens adopted them
```

Once no package writes the list, its elements go, and the file with them where gens created it.

```scrut
$ load wrote.empty && gens -C wrote sync && ls wrote
lint.toml#select[="E"]: removed "E", from no registry entry
lint.toml#select[="F"]: removed "F", from no registry entry
gens.ncl
```

## From values to a file written whole

One sync cannot take gens's values out of a file and write the file whole, so it stops before
either. A sync without the output comes between.

```scrut
$ load switched && gens -C switched sync
notes.toml#x: created 1, from no registry entry
```

```scrut
$ load switched.whole && gens -C switched sync 2>&1
error: notes.toml: switches from values to a whole file; sync once without it first
[1]
```

```scrut
$ load switched.empty && gens -C switched sync && load switched.whole && gens -C switched sync
notes.toml#x: removed 1, from no registry entry
notes.toml: created, from no registry entry
```

```scrut
$ cat switched/notes.toml
x = 2
```

## A file written whole that the project already has

Holding the package's text does not make a file gens's. `--adopt` takes it over, and it stays
adopted until gens writes it.

```scrut
$ load held && gens -C held sync && gens -C held trace run.txt | sed -n 2p
  holds what gens writes, but gens did not write it
```

```scrut
$ gens -C held sync --adopt && gens -C held trace run.txt | sed -n 2p
  adopted by gens as the file held it
```

```scrut
$ load held.two-files && gens -C held sync && gens -C held trace run.txt | sed -n 2p
b.txt: created, from no registry entry
  adopted by gens as the file held it
```

```scrut
$ load held.other-text && gens -C held sync && gens -C held trace run.txt | sed -n 2p
b.txt: removed, from no registry entry
run.txt: replaced, from no registry entry
  as gens wrote it
```

## What no package writes any more

`trace` tells what the next sync does with it: gens removes its own, a seeded file without edits
too, and leaves a seeded value to the project.

```scrut
$ load gone
```

```scrut
$ gens -C gone sync > /dev/null && load gone.only-host && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
app.toml#port = 80
  as gens wrote it; no package writes it any more, so gens removes it
app.toml#name = "app"
  no package writes it any more; gens leaves it to the project
run.sh, written whole
  as gens wrote it; no package writes it any more, so gens removes it
NOTES.md, written whole
  as gens wrote it; no package writes it any more, so gens removes it
```

## What trace tells while gens.ncl does not evaluate

It then answers from what the last sync recorded: what the file still holds as gens wrote it, and
what the project edited or deleted.

```scrut
$ load gone.unfinished && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
app.toml#port = 80
  as gens wrote it
app.toml#name = "app"
  seeded by gens, the project's since
run.sh, written whole
  as gens wrote it
NOTES.md, written whole
  as gens wrote it
```

```scrut
$ load gone.by-hand && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
app.toml#port = 81
  edited to 81 since gens wrote it; gens would write the package's version
app.toml#name = "mine"
  seeded by gens, the project's since
run.sh, written whole
  edited since gens wrote it; gens would write the package's version
NOTES.md, written whole
  seeded by gens, the project's since
```

```scrut
$ load gone.only-port && rm gone/run.sh gone/NOTES.md && for at in app.toml#port app.toml#host app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | grep -v 'does not evaluate'; done
app.toml#port = 80
  as gens wrote it
  default  none, no registry entry provides the package
  path     own.outputs."app.toml".port, kept in sync
app.toml#host, not in the file
  deleted since gens wrote it; gens would write the package's version
  default  none, no registry entry provides the package
  path     own.outputs."app.toml".host, kept in sync
  to write the package's version again, run gens sync --replace
app.toml#name, not in the file
  seeded by gens, the project's since
  default  none, no registry entry provides the package
  path     own.outputs."app.toml".name, seeded once
run.sh, written whole
  deleted since gens wrote it; gens would write the package's version
  default  none, no registry entry provides the package
  path     own.outputs."run.sh", kept in sync
  to write the package's version again, run gens sync --replace
NOTES.md, written whole
  seeded by gens, the project's since
  default  none, no registry entry provides the package
  path     own.outputs."NOTES.md", seeded, gens's until the project edits it
```

A file that keeps its edits merged stays so:

```scrut
$ load merged && gens -C merged sync && load merged.by-hand && gens -C merged sync --merge && load merged.unfinished && gens -C merged trace run.sh | sed -n 1,2p
run.sh: created, from no registry entry
run.sh, written whole
  the project's edits, merged with what gens writes
```

```scrut
$ rm merged/run.sh && gens -C merged trace run.sh | grep -v 'does not evaluate'
run.sh, written whole
  deleted since gens wrote it; gens would write the package's version
  default  none, no registry entry provides the package
  path     own.outputs."run.sh", merged with the project's edits
  to write the package's version again, run gens sync --replace
```
