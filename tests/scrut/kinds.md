---
shell: tests/scrut/fixture
---

# Values that change their kind

A single value gens wrote can turn into a list, a table or a keyed list, and back. It is gens's
while the file holds it as written, so the next sync replaces it.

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
Cargo.toml#package.publish: released to the project, from no registry entry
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
Cargo.toml#package.publish[="okafor"]: released to the project, from no registry entry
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
Cargo.toml#package.publish[="okafor"]: conflict, its container is the wrong kind
[1]
```

```scrut
$ cat crate/Cargo.toml
[package]
edition = "2024"
publish = true
```

## Every kind, in every format

Two projects write one record of values into a TOML, a JSON and a YAML file. The first syncs the
values as they were and then as they are now, the second only as they are now.

```scrut
$ mkdir moved fresh && cat > moved/gens.ncl <<'NCL'
> let values = import "values.ncl" in
> { own.outputs = { "kinds.toml" = values, "kinds.json" = values, "kinds.yaml" = values } }
> NCL
```

```scrut
$ cp moved/gens.ncl fresh/gens.ncl
```

Each value is named for the kind it was and the kind it turns into.

```scrut
$ cat > moved/values.ncl <<'NCL'
> let gens = import gens in
> {
>   value = { to-list = false, to-table = false, to-keyed = false },
>   list.to-value = ["a"],
>   table.to-value = { a = 1 },
>   keyed.to-value | gens.Keyed "id" = { a.n = 1 },
>   frozen = {
>     to-list = gens.freeze ["a", "b"],
>     to-table = gens.freeze { a = 1, b = 1 },
>     to-keyed = gens.freeze [{ id = "a", n = 1 }, { id = "b", n = 1 }],
>     to-value = gens.freeze ["a"],
>   },
> }
> NCL
```

```scrut
$ cat > fresh/values.ncl <<'NCL'
> let gens = import gens in
> let tables = { a.n = 1, c.n = 2 } in
> {
>   value = { to-list = ["a"], to-table = { a = 1 }, to-keyed | gens.Keyed "id" = tables },
>   list.to-value = false,
>   table.to-value = false,
>   keyed.to-value = false,
>   frozen = {
>     to-list = ["a", "c"],
>     to-table = { a = 1, c = 2 },
>     to-keyed | gens.Keyed "id" = tables,
>     to-value = false,
>   },
> }
> NCL
```

```scrut
$ gens -C moved sync > /dev/null && cp fresh/values.ncl moved/values.ncl && gens -C fresh sync > /dev/null
```

```scrut
$ gens -C moved sync | grep conflict
[1]
```

The first project's files are the second's.

```scrut
$ diff moved/kinds.json fresh/kinds.json
```

```scrut
$ diff moved/kinds.yaml fresh/kinds.yaml
```

The TOML file holds the same values, inline where the values before them were.

```scrut
$ cat moved/kinds.toml
[frozen]
to-keyed = [{ id = "a", n = 1 }, { id = "c", n = 2 }]
to-list = ["a", "c"]
to-value = false

[frozen.to-table]
a = 1
c = 2

[keyed]
to-value = false

[list]
to-value = false

[table]
to-value = false

[value]
to-keyed = [{ id = "a", n = 1 }, { id = "c", n = 2 }]
to-list = ["a"]
to-table = { a = 1 }
```

```scrut
$ gens -C moved sync --check
```
