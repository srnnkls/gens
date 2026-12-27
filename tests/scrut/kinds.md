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
$ mkdir crate && cat > crate/gens.ncl <<'NCL'
> { own.outputs."Cargo.toml" = { package = { edition = "2024", publish = false } } }
> NCL
```

```scrut
$ gens -C crate sync
Cargo.toml#package.edition: created "2024", from no registry entry
Cargo.toml#package.publish: created false, from no registry entry
```

```scrut
$ perl -pi -e 's/publish = false/publish = ["okafor"]/' crate/gens.ncl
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
$ perl -pi -e 's/publish = \["okafor"\]/publish = false/' crate/gens.ncl && gens -C crate sync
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
$ perl -pi -e 's/publish = false/publish = true/' crate/Cargo.toml && perl -pi -e 's/publish = false/publish = ["okafor"]/' crate/gens.ncl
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
$ cat > values.sh <<'SH'
> kinds="value list table keyed inner nested frozen-list frozen-tables frozen-table"
> old() {
>   case $1 in
>     value) echo '= false' ;;
>     list) echo '= ["a", "b"]' ;;
>     table) echo '= { a.k = 1, b = 1 }' ;;
>     keyed) echo '| gens.Keyed "id" = { a.n = 1, b.n = 1 }' ;;
>     inner) echo '| gens.Keyed "id" = { a.of = [{ k = "p", v = 1 }, { k = "q" }], b.n = 1 }' ;;
>     nested) echo '| gens.Keyed "id" = { a.of | gens.Keyed "k" = { p.v = 1, q = {} }, b.n = 1 }' ;;
>     frozen-list) echo '= gens.freeze ["a", "b"]' ;;
>     frozen-tables) echo '= gens.freeze [{ id = "a", n = 1 }, { id = "b", n = 1 }]' ;;
>     frozen-table) echo '= gens.freeze { a = { k = 1 }, b = 1 }' ;;
>   esac
> }
> new() {
>   case $1 in
>     value) echo '= true' ;;
>     list) echo '= ["a", "c"]' ;;
>     table) echo '= { a.k = 1, c = 2 }' ;;
>     keyed) echo '| gens.Keyed "id" = { a.n = 1, c.n = 2 }' ;;
>     inner) echo '| gens.Keyed "id" = { a.of = [{ k = "p", v = 1 }, { k = "r", v = 2 }], c.n = 2 }' ;;
>     nested) echo '| gens.Keyed "id" = { a.of | gens.Keyed "k" = { p.v = 1, r.v = 2 }, c.n = 2 }' ;;
>     frozen-list) echo '= gens.freeze ["a", "c"]' ;;
>     frozen-tables) echo '= gens.freeze [{ id = "a", n = 1 }, { id = "c", n = 2 }]' ;;
>     frozen-table) echo '= gens.freeze { a = { k = 1 }, c = 2 }' ;;
>   esac
> }
> echo 'let gens = import gens in {'
> for was in $kinds; do for is in $kinds; do
>   case $1 in
>     old) echo "  $was.to-$is $(old "$was")," ;;
>     new) echo "  $was.to-$is $(new "$is")," ;;
>   esac
> done; done
> echo '}'
> SH
```

```scrut
$ mkdir moved fresh && cat > moved/gens.ncl <<'NCL'
> let values = import "values.ncl" in
> { own.outputs = { "kinds.toml" = values, "kinds.json" = values, "kinds.yaml" = values } }
> NCL
```

```scrut
$ cp moved/gens.ncl fresh/gens.ncl && bash values.sh new > fresh/values.ncl && gens -C fresh sync > /dev/null
```

The first project syncs the values as they were, then as they are now; the second only as they are
now.

```scrut
$ bash values.sh old > moved/values.ncl && gens -C moved sync > /dev/null && cp -R moved first
```

```scrut
$ bash values.sh new > moved/values.ncl && gens -C moved sync | grep -c -e conflict -e released
0
[1]
```

The first project's files hold what the second's do; a list that was on one line stays on it.

```scrut
$ mkdir compared && cat > compared/gens.ncl <<'NCL'
> {
>   own.outputs."same.json" = {
>     toml = (import "../moved/kinds.toml") == (import "../fresh/kinds.toml"),
>     json = (import "../moved/kinds.json") == (import "../fresh/kinds.json"),
>     yaml = (import "../moved/kinds.yaml") == (import "../fresh/kinds.yaml"),
>   },
> }
> NCL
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
$ perl -pi -e 's/fresh/first/' compared/gens.ncl && gens -C compared sync --check
```

## A list the project added to

```scrut
$ mkdir lint && cat > lint/gens.ncl <<'NCL'
> { own.outputs."lint.toml" = { select = ["E", "F"] } }
> NCL
```

```scrut
$ gens -C lint sync > /dev/null && perl -pi -e 's/"F"/"F", "SIM"/' lint/lint.toml && cat lint/lint.toml
select = ["E", "F", "SIM"]
```

The list becomes a list of tables, and the project's element stays in it.

```scrut
$ cat > lint/gens.ncl <<'NCL'
> let gens = import gens in
> { own.outputs."lint.toml" = { select | gens.Keyed "rule" = { E.level = "warn" } } }
> NCL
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
$ cat > lint/gens.ncl <<'NCL'
> { own.outputs."lint.toml" = { select.E = "warn" } }
> NCL
```

```scrut
$ gens -C lint sync
lint.toml#select.E: conflict, the file holds something of another kind there that gens did not write
lint.toml#select[rule="E"]: removed { rule = "E" }, from no registry entry
lint.toml#select[rule="E"].level: removed "warn", from no registry entry
[1]
```

```scrut
$ perl -pi -e 's/"SIM", //' lint/lint.toml && gens -C lint sync > /dev/null && cat lint/lint.toml
select = { E = "warn" }
```

## An element the project deleted

```scrut
$ mkdir deleted && cat > deleted/gens.ncl <<'NCL'
> { own.outputs."lint.toml" = { select = ["E", "F"] } }
> NCL
```

```scrut
$ gens -C deleted sync > /dev/null && perl -pi -e 's/, "F"//' deleted/lint.toml && cp -R deleted dropped
```

The list, now declared as one value, would write the element again. The conflict names it, and
`--replace` does write it.

```scrut
$ cat > deleted/gens.ncl <<'NCL'
> let gens = import gens in
> { own.outputs."lint.toml" = { select = gens.freeze ["E", "F", "SIM"] } }
> NCL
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
$ sed 's/"F", //' deleted/gens.ncl > dropped/gens.ncl && gens -C dropped sync
lint.toml#select: ["E"] → ["E", "SIM"], from no registry entry
lint.toml#select[="F"]: released to the project, from no registry entry
```

## A list the project edited

gens wrote the list as one value, so it cannot tell which elements the project dropped. The
conflict names the list as long as it lacks one that is declared.

```scrut
$ mkdir edited && cat > edited/gens.ncl <<'NCL'
> let gens = import gens in
> { own.outputs."lint.toml" = { select = gens.freeze ["E", "F"] } }
> NCL
```

```scrut
$ gens -C edited sync > /dev/null && perl -pi -e 's/"F"/"SIM"/' edited/lint.toml && cat > edited/gens.ncl <<'NCL'
> { own.outputs."lint.toml" = { select = ["E", "F"] } }
> NCL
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
$ perl -pi -e 's/"E", "F"/"F"/' edited/gens.ncl && gens -C edited sync && cat edited/lint.toml
lint.toml#select[="E"]: removed "E", from no registry entry
select = ["SIM", "F"]
```

`--keep` writes the project's list into `gens.ncl`, and gens keeps it element by element from then
on.

```scrut
$ mkdir -p registry/lint kept && echo '{ name = "registry", packages = { lint = "lint" } }' > registry/gens.ncl
```

```scrut
$ cat > registry/lint/main.ncl <<'NCL'
> let gens = import gens in
> {
>   lint = gens.defaults { select = ["E", "F"] } & {
>     select | optional,
>     outputs = { "lint.toml" = { select = gens.freeze lint.select } },
>   },
> }
> NCL
```

```scrut
$ cat > kept/gens.ncl <<'NCL'
> let registry = import registry in
> { registries.registry.path = "../registry" } & registry.lint
> NCL
```

```scrut
$ gens -C kept sync > /dev/null && perl -pi -e 's/"F"/"SIM"/' kept/lint.toml && perl -pi -e 's/gens\.freeze //' registry/lint/main.ncl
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
$ mkdir wrote adopted && cat > wrote/gens.ncl <<'NCL'
> let gens = import gens in
> { own.outputs."lint.toml" = { select = gens.freeze ["E", "F"] } }
> NCL
```

```scrut
$ cp wrote/gens.ncl adopted/gens.ncl && echo 'select = ["E", "F"]' > adopted/lint.toml && gens -C wrote sync > /dev/null && gens -C adopted sync --adopt
```

```scrut
$ perl -pi -e 's/gens\.freeze //' wrote/gens.ncl adopted/gens.ncl && gens -C wrote sync --adopt && gens -C adopted sync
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
$ echo '{}' > wrote/gens.ncl && gens -C wrote sync && ls wrote
lint.toml#select[="E"]: removed "E", from no registry entry
lint.toml#select[="F"]: removed "F", from no registry entry
gens.ncl
```

## From values to a file written whole

One sync cannot take gens's values out of a file and write the file whole, so it stops before
either. A sync without the output comes between.

```scrut
$ mkdir switched && echo '{ own.outputs."notes.toml" = { x = 1 } }' > switched/gens.ncl && gens -C switched sync
notes.toml#x: created 1, from no registry entry
```

```scrut
$ echo '{ own.outputs."notes.toml" = "x = 2\n" }' > switched/whole.ncl && cp switched/whole.ncl switched/gens.ncl && gens -C switched sync 2>&1
error: notes.toml: switches from values to a whole file; sync once without it first
[1]
```

```scrut
$ echo '{}' > switched/gens.ncl && gens -C switched sync && cp switched/whole.ncl switched/gens.ncl && gens -C switched sync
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
$ mkdir held && echo '{ own.outputs."run.txt" = "go\n" }' > held/gens.ncl && echo go > held/run.txt && gens -C held sync && gens -C held trace run.txt | sed -n 2p
  holds what gens writes, but gens did not write it
```

```scrut
$ gens -C held sync --adopt && gens -C held trace run.txt | sed -n 2p
  adopted by gens as the file held it
```

```scrut
$ echo '{ own.outputs = { "run.txt" = "go\n", "b.txt" = "b\n" } }' > held/gens.ncl && gens -C held sync && gens -C held trace run.txt | sed -n 2p
b.txt: created, from no registry entry
  adopted by gens as the file held it
```

```scrut
$ echo '{ own.outputs."run.txt" = "stop\n" }' > held/gens.ncl && gens -C held sync && gens -C held trace run.txt | sed -n 2p
b.txt: removed, from no registry entry
run.txt: replaced, from no registry entry
  as gens wrote it
```

## What no package writes any more

`trace` tells what the next sync does with it: gens removes its own, a seeded file without edits
too, and leaves a seeded value to the project.

```scrut
$ mkdir gone && cat > gone/gens.ncl <<'NCL'
> let gens = import gens in
> { own.outputs = {
>   "app.toml" = { port = 80, host = "a", name | gens.Seed = "app" },
>   "run.sh" = "go\n",
>   "NOTES.md" | gens.Seed = "notes\n",
> } }
> NCL
```

```scrut
$ gens -C gone sync > /dev/null && cp gone/gens.ncl declared.ncl && echo '{ own.outputs."app.toml".host = "a" }' > gone/gens.ncl && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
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
$ cp declared.ncl gone/gens.ncl && echo '& {' >> gone/gens.ncl && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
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
$ printf 'port = 81\nhost = "a"\nname = "mine"\n' > gone/app.toml && echo mine | tee gone/run.sh > gone/NOTES.md && for at in app.toml#port app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | sed -n 1,2p; done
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
$ echo 'port = 80' > gone/app.toml && rm gone/run.sh gone/NOTES.md && for at in app.toml#port app.toml#host app.toml#name run.sh NOTES.md; do gens -C gone trace "$at" | grep -v 'does not evaluate'; done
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
$ mkdir merged && echo '{ own.outputs."run.sh" = "go\n" }' > merged/gens.ncl && gens -C merged sync && echo mine >> merged/run.sh && gens -C merged sync --merge && echo '& {' >> merged/gens.ncl && gens -C merged trace run.sh | sed -n 1,2p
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
