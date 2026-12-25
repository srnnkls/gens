---
shell: tests/scrut/fixture
---

# Values a package cannot declare

A data file holds more than a package can declare: a date, an infinity, a whole number beyond
2^53, which a float does not hold exactly. gens shows such a value and leaves it alone.

```scrut
$ mkdir -p kit project && cat > kit/main.ncl <<'NCL'
> {
>   kit = {
>     format = {
>       width | default = 100,
>       days | default = ["monday"],
>       depth | default = 2,
>       outputs = {
>         "a.toml".width = format.width,
>         "b.toml".days = format.days,
>         "c.json".depth = format.depth,
>       },
>     },
>   },
> }
> NCL
```

```scrut
$ cat > project/gens.ncl <<'NCL'
> let kit = import kit in
> { registries.kit.path = "../kit" }
> & kit.kit
> NCL
```

```scrut
$ cp -r project dates && cp -r project beside
```

## A number too large

No flag settles it.

```scrut
$ echo 'width = 9007199254740993' > project/a.toml && gens -C project trace 'a.toml#width'
a.toml#width = 9007199254740993
  the current value has no canonical form
  default  100, kit main.ncl:4
  path     format.width, kept in sync
```

```scrut
$ gens -C project sync --keep
a.toml#width: conflict, the current value has no canonical form
b.toml#days[="monday"]: created "monday", kit default
c.json#depth: created 2, kit default
[1]
```

```scrut
$ gens -C project sync --replace 2>&1 | sed 's|/.*/||'
error: a.toml: width holds NaN, an infinity or an integer beyond 2^53
```

```scrut
$ echo 'width = inf' > project/a.toml && gens -C project sync
a.toml#width: conflict, the current value has no canonical form
b.toml#days[="monday"]: created "monday", kit default
c.json#depth: created 2, kit default
[1]
```

JSON holds longer ones still, and a sync leaves every digit.

```scrut
$ rm project/a.toml && echo '{"depth": 9223372036854775808}' > project/c.json && gens -C project trace 'c.json#depth'
c.json#depth = 9223372036854775808
  the current value has no canonical form
  default  2, kit main.ncl:6
  path     format.depth, kept in sync
```

```scrut
$ gens -C project sync --keep; cat project/c.json
a.toml#width: created 100, kit default
b.toml#days[="monday"]: created "monday", kit default
c.json#depth: conflict, the current value has no canonical form
{"depth": 9223372036854775808}
```

A package that declares one is refused by a sync, and by a trace of the file it goes to.
Another file is traced as ever.

```scrut
$ rm project/c.json && perl -pi -e 's/default = 100/default = 9007199254740993/' kit/main.ncl && gens -C project sync 2>&1
error: invalid declaration for */project/a.toml (glob)
[1]
```

```scrut
$ gens -C project trace a.toml 2>&1
error: invalid declaration for */project/a.toml (glob)
[1]
```

```scrut
$ gens -C project trace b.toml
b.toml: 1 value
  days  "monday", absent  default, kit main.ncl:5; not in the file; gens writes "monday"
```

A file before it that cannot be read is told first.

```scrut
$ perl -pi -e 's/"b.toml"/"0.toml"/' kit/main.ncl && echo '= =' > project/0.toml && gens -C project sync 2>&1 | sed 's|/.*/||'
error: cannot parse 0.toml
```

A project that sets another value has no use for the package's.

```scrut
$ rm project/0.toml && echo '& { format.width = 80 }' >> project/gens.ncl && gens -C project sync
0.toml#days[="monday"]: created "monday", kit default
a.toml#width: created 80, set in gens.ncl:4
c.json#depth: created 2, kit default
```

```scrut
$ gens -C project trace 'a.toml#width'
a.toml#width = 80
  as gens wrote it
  set in   gens.ncl:4
  default  9007199254740993, kit main.ncl:4
  path     format.width, kept in sync
```

```scrut
$ perl -pi -e 's/"0.toml"/"b.toml"/; s/default = 9007199254740993/default = 100/' kit/main.ncl
```

## A date

TOML has dates, Nickel has none.

```scrut
$ echo 'width = 1979-05-27 07:32:00' > dates/a.toml && gens -C dates trace 'a.toml#width'
a.toml#width = 1979-05-27T07:32:00
  1979-05-27T07:32:00 set outside gens; gens would write 100
  default  100, kit main.ncl:4
  path     format.width, kept in sync
  gens.ncl cannot keep 1979-05-27T07:32:00, since Nickel has no dates; to write 100, run gens sync --replace
```

`gens sync --keep` leaves the date a conflict, and keeps the rest.

```scrut
$ echo '{"depth": 3}' > dates/c.json && gens -C dates sync --keep
c.json#depth: kept in gens.ncl as format.depth
a.toml#width: conflict, 1979-05-27T07:32:00 set outside gens; gens would write 100, kit default; --replace replaces it
b.toml#days[="monday"]: created "monday", kit default
[1]
```

```scrut
$ cat dates/a.toml && tail -n 5 dates/gens.ncl
width = 1979-05-27 07:32:00
& {
  format = {
    depth = 3,
  },
}
```

A list that holds one stays too.

```scrut
$ echo 'width = [1979-05-27]' > dates/a.toml && gens -C dates sync --keep
a.toml#width: conflict, [1979-05-27] set outside gens; gens would write 100, kit default; --replace replaces it
b.toml#days[="monday"]: created "monday", kit default
[1]
```

```scrut
$ cat dates/a.toml
width = [1979-05-27]
```

```scrut
$ gens -C dates sync --replace
a.toml#width: [1979-05-27] → 100, kit default
b.toml#days[="monday"]: created "monday", kit default
```

## What stands beside a value

A sync changes the values it writes and no other. A TOML file loses its byte order mark and its
carriage returns.

```scrut
$ printf '\357\273\277due = 1979-05-27 # when\r\nmost = inf\r\nlast = 0x1F\r\nwidth = 90 # mine\r\n' > beside/a.toml && gens -C beside sync --replace
a.toml#width: 90 → 100, kit default
b.toml#days[="monday"]: created "monday", kit default
c.json#depth: created 2, kit default
```

```scrut
$ cat -v beside/a.toml
due = 1979-05-27 # when
most = inf
last = 0x1F
width = 100 # mine
```

```scrut
$ perl -pi -e 's/a\.toml/a.json/' kit/main.ncl && printf '{"most": 1e400, "last": 1.0, "same": 1, "same": 2, "width": 90}\r\n' > beside/a.json && gens -C beside sync --replace
a.json#width: 90 → 100, kit default
a.toml#width: removed 100, kit default
```

```scrut
$ cat -v beside/a.json
{"most": 1e400, "last": 1.0, "same": 1, "same": 2, "width": 100}^M
```
