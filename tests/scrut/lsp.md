---
shell: tests/scrut/fixture
---

# gens lsp

The language server answers an editor over stdin and stdout. It tells where a value in a written
file comes from, opens the places that set it, and reports the errors evaluating the project, by
the files as the editor holds them.

A registry whose `format` package writes `rustfmt.toml`, and a project that sets one of its values:

```scrut
$ mkdir -p house/format && echo '{ name = "house", packages.format = "format" }' > house/gens.ncl
```

```scrut
$ cat > house/format/main.ncl <<'NCL'
> {
>   format = {
>     width | default = 100,
>     edition | default = "2024",
>     outputs."rustfmt.toml" = { max_width = format.width, edition = format.edition },
>   },
> }
> NCL
```

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let house = import house in
> { registries.house.path = "../house" }
> & house.format
> & { format.width = 90 }
> NCL
```

```scrut
$ gens -C "$project" sync && cat "$project/rustfmt.toml"
rustfmt.toml#edition: created "2024", house default
rustfmt.toml#max_width: created 90, set in gens.ncl:4
edition = "2024"
max_width = 90
```

An editor's session is a series of messages, each after its length. `lsp` runs one session: it
frames the messages it reads, one per line, and prints what the server answers, one per line, with
this directory's path left out.

```scrut
$ frame() { while IFS= read -r message; do printf 'Content-Length: %d\r\n\r\n%s' "$(printf %s "$message" | wc -c)" "$message"; done; }
```

```scrut
$ lsp() {
>   { echo '{"id":"initialize","method":"initialize","params":{"capabilities":{"general":{"positionEncodings":['"$1"']}}}}'
>     echo '{"method":"initialized","params":{}}'
>     cat
>     echo '{"id":"shutdown","method":"shutdown"}'
>     echo '{"method":"exit"}'
>   } | frame | gens lsp | perl -0777 -pe 's/Content-Length: \d+\r\n\r\n/\n/g' | tee said.all |
>     jq -c 'select(.id != "initialize" and .id != "shutdown")' | sed "s|file://$(pwd -P)||g; s|$(pwd -P)||g"
> }
```

```scrut
$ opens() { jq -nc --arg uri "$1" --rawfile text "$2" '{method: "textDocument/didOpen", params: {textDocument: {uri: $uri, languageId: "nickel", version: 1, text: $text}}}'; }
```

```scrut
$ asks() { jq -nc --arg about "$1" --arg uri "$2" --argjson at "$3" '{id: $about, method: "textDocument/\($about)", params: {textDocument: {uri: $uri}, position: {line: $at[0], character: $at[1]}}}'; }
```

```scrut
$ closes() { jq -nc --arg uri "$1" '{method: "textDocument/didClose", params: {textDocument: {uri: $uri}}}'; }
```

```scrut
$ here="file://$(pwd -P)" && gens="$here/project/gens.ncl" rustfmt="$here/project/rustfmt.toml"
```

## Where a value comes from

A hover on a value gens wrote shows its trace, and names it by its key:

```scrut
$ asks hover "$rustfmt" '[1, 12]' | lsp | jq -r '.result.contents.value, (.result.range | tojson)'
`90`, set in [gens.ncl:4](/project/gens.ncl#L4), as gens wrote it

- default: `100`, house [format/main.ncl:3](/house/format/main.ncl#L3)
- path: `format.width`, kept in sync

{"end":{"character":9,"line":1},"start":{"character":0,"line":1}}
```

The definition of a value is the place that set it, and its declaration the registry's default:

```scrut
$ { asks definition "$rustfmt" '[1, 0]'; asks declaration "$rustfmt" '[1, 0]'; } | lsp | jq -cS '.result'
{"range":{"end":{"character":21,"line":3},"start":{"character":19,"line":3}},"uri":"/project/gens.ncl"}
{"range":{"end":{"character":25,"line":2},"start":{"character":22,"line":2}},"uri":"/house/format/main.ncl"}
```

gens knows nothing of a line it did not write:

```scrut
$ echo '# mine' >> "$project/rustfmt.toml" && asks hover "$rustfmt" '[2, 3]' | lsp | jq -c '.result'
null
```

Nor of what lies past the end of a line:

```scrut
$ asks hover "$rustfmt" '[0, 99]' | lsp | jq -c '.result'
null
```

A hover tells of the text the editor holds, not of the one on the disk:

```scrut
$ { opens "$rustfmt" <(sed 's/90/80/' "$project/rustfmt.toml"); asks hover "$rustfmt" '[1, 0]'; } | lsp | jq -r 'select(.id).result.contents.value' | head -1
`80`, set in [gens.ncl:4](/project/gens.ncl#L4), edited to 80 since gens wrote it; gens would write 90
```

One element of a list is a value of its own:

```scrut
$ mkdir listing && echo '{ own.outputs."tool.toml".names = ["x", "y"] }' > listing/gens.ncl && gens -C listing sync && perl -pi -e 's/"y"/"mine", "y"/' listing/tool.toml && cat listing/tool.toml
tool.toml#names[="x"]: created "x", from no registry entry
tool.toml#names[="y"]: created "y", from no registry entry
names = ["x", "mine", "y"]
```

```scrut
$ for at in 10 16 24; do asks hover "$here/listing/tool.toml" "[0, $at]"; done | lsp | jq -r '.result.contents.value | tostring | split("\n")[0]'
`"x"`, from no registry entry, as gens wrote it
null
`"y"`, from no registry entry, as gens wrote it
```

So is one table of a keyed list, told from the project's by what it holds:

```scrut
$ mkdir keyed && echo 'let gens = import gens in { own.outputs."tool.toml".rules | gens.Keyed "id" = { one.level = "warn" } }' > keyed/gens.ncl && gens -C keyed sync && printf '[[rules]]\nid = "mine"\n\n' | cat - keyed/tool.toml > tool.toml && mv tool.toml keyed/ && cat keyed/tool.toml
tool.toml#rules[id="one"]: created { id = "one" }, from no registry entry
tool.toml#rules[id="one"].level: created "warn", from no registry entry
[[rules]]
id = "mine"

[[rules]]
id = "one"
level = "warn"
```

```scrut
$ for line in 1 5; do asks hover "$here/keyed/tool.toml" "[$line, 0]"; done | lsp | jq -r '.result.contents.value | tostring | split("\n")[0]'
null
`"warn"`, from no registry entry, as gens wrote it
```

In a list inside such a table, too:

```scrut
$ mkdir inner && echo 'let gens = import gens in { own.outputs."tool.yaml".rules | gens.Keyed "id" = { one.on | gens.Keyed "path" = { src.level = "warn" } } }' > inner/gens.ncl && gens -C inner sync > /dev/null && printf 'rules:\n  - id: mine\n  - id: one\n    on:\n      - path: tests\n        level: off\n      - path: src\n        level: warn\n' > inner/tool.yaml && gens -C inner sync --check
```

```scrut
$ for at in '1, 6' '5, 9' '7, 9' '6, 9'; do asks hover "$here/inner/tool.yaml" "[$at]"; done | lsp | jq -r '.result.contents.value | tostring | split("\n")[0]'
null
3 values, as gens wrote them
`"warn"`, from no registry entry, as gens wrote it
2 values, as gens wrote them
```

A hover on a table tells how many values gens wrote into it, and each of them:

```scrut
$ mkdir nested && echo '{ own.outputs."tool.toml".lint = { strict = true } }' > nested/gens.ncl && gens -C nested sync
tool.toml#lint.strict: created true, from no registry entry
```

```scrut
$ asks hover "$here/nested/tool.toml" '[0, 1]' | lsp | jq -r '.result.contents.value'
1 value, as gens wrote it

- `strict` = `true`: from no registry entry

```

Nor does gens know a value whose origin an older gens lost:

```scrut
$ cp -R nested lost && mv lost/.gens/state.ncl lost/.gens/before.ncl && echo '(import "before.ncl") |> std.record.map (fun _ written => std.record.remove "origins" written)' > lost/.gens/state.ncl && asks hover "$here/lost/tool.toml" '[1, 0]' | lsp | jq -c '.result'
null
```

A hover on a value in a Nickel file shows what gens writes from it, by the text the editor holds:

```scrut
$ { opens "$gens" <(sed 's/90/70/' "$project/gens.ncl"); asks hover "$gens" '[3, 19]'; } | lsp | jq -r 'select(.id).result.contents.value'
`rustfmt.toml#max_width`

`90`, set in [gens.ncl:4](/project/gens.ncl#L4), as gens wrote it; gens now writes 70

- default: `100`, house [format/main.ncl:3](/house/format/main.ncl#L3)
- path: `format.width`, kept in sync

_From the Nickel files as the editor holds them, unsaved._

```

```scrut
$ { opens "$gens" "$project/gens.ncl"; asks hover "$gens" '[3, 19]'; } | lsp | jq 'select(.id).result.contents.value | contains("unsaved")'
false
```

A hover on a written value counts the lines of that text too:

```scrut
$ { opens "$gens" <(echo; cat "$project/gens.ncl"); asks hover "$rustfmt" '[1, 0]'; } | lsp | jq -r 'select(.id).result.contents.value' | head -1
`90`, set in [gens.ncl:5](/project/gens.ncl#L5), as gens wrote it
```

A package only that text merges has its registry's defaults:

```scrut
$ mkdir merging && printf 'let house = import house in\n{ registries.house.path = "../house" }\n' > merging/gens.ncl && { opens "$here/merging/gens.ncl" <(cat merging/gens.ncl; echo '& house.format & { format.width = 70 }'); asks hover "$here/merging/gens.ncl" '[2, 36]'; } | lsp | jq -r 'select(.id).result.contents.value'
`rustfmt.toml#max_width`

set in [gens.ncl:3](/merging/gens.ncl#L3), not in the file; gens writes 70

- default: `100`, house [format/main.ncl:3](/house/format/main.ncl#L3)
- path: `format.width`, kept in sync

_From the Nickel files as the editor holds them, unsaved._

```

Positions count bytes for an editor that offers to, and UTF-16 units otherwise; the server says
which:

```scrut
$ for encoding in utf-8 utf-16; do { opens "$gens" <(sed 's/{ format/{ format.edition = "é", format/' "$project/gens.ncl"); asks definition "$rustfmt" '[1, 0]'; } | lsp "\"$encoding\"" | jq 'select(.id).result.range.start.character'; jq -r 'select(.id == "initialize").result.capabilities.positionEncoding' said.all; done
42
utf-8
41
utf-16
```

## Errors

A project with an error in a value reports it there once its `gens.ncl` is open, and has no
definition to open:

```scrut
$ sed 's/90/"wide" + 1/' "$project/gens.ncl" > broken.ncl && { opens "$gens" broken.ncl; asks definition "$rustfmt" '[1, 0]'; } | lsp > said && jq -r 'select(.method).params.diagnostics[] | .source, .message, (.range | tojson)' said
gens
dynamic type error
(+) expects its 1st argument to be a Number
{"end":{"character":25,"line":3},"start":{"character":19,"line":3}}
gens
this expression has type String, but Number was expected
{"end":{"character":25,"line":3},"start":{"character":19,"line":3}}
```

```scrut
$ jq -r 'select(.id).error.message' said | head -n 2
dynamic type error
  ┌─ /project/gens.ncl:4:20
```

An error Nickel's own language server reports, one of syntax, is left to it:

```scrut
$ opens "$gens" <(echo '{ registries = ') | lsp | jq -c '.params.diagnostics'
[]
```

An error with no place of its own lies at the top of `gens.ncl`:

```scrut
$ opens "$gens" <(sed 's/..\/house/..\/gone/' "$project/gens.ncl") | lsp | jq -r '.params.diagnostics[] | .message, (.range | tojson)'
registry house: /gone has no main.ncl, and its gens.ncl names no `packages`
{"end":{"character":0,"line":0},"start":{"character":0,"line":0}}
```

A document opened again without the error clears it:

```scrut
$ { opens "$gens" broken.ncl; closes "$gens"; opens "$gens" "$project/gens.ncl"; } | lsp | jq -c '.params.diagnostics | length'
2
0
```

Typing is no reason to evaluate; the pause after it is. The errors come and go without a file saved
or asked about:

```scrut
$ changes() { jq -nc --arg uri "$1" --rawfile text "$2" '{method: "textDocument/didChange", params: {textDocument: {uri: $uri, version: 2}, contentChanges: [{text: $text}]}}'; }
```

```scrut
$ published() { for _ in $(seq 200); do [ "$(grep -c publishDiagnostics heard)" -ge "$1" ] && return; sleep 0.1; done; echo "published nothing more"; }
```

```scrut
$ mkfifo typed && { gens lsp < typed > heard & } && exec 3> typed && { echo '{"id":0,"method":"initialize","params":{"capabilities":{}}}'; echo '{"method":"initialized","params":{}}'; opens "$gens" broken.ncl; } | frame >&3; published 1; changes "$gens" "$project/gens.ncl" | frame >&3; published 2; { echo '{"id":1,"method":"shutdown"}'; echo '{"method":"exit"}'; } | frame >&3; exec 3>&-; wait; perl -0777 -pe 's/Content-Length: \d+\r\n\r\n/\n/g' heard | jq -c 'select(.method).params.diagnostics | length'
2
0
```

A value a sync would refuse to write is an error too, at the value and, while that file is closed,
at the top of `gens.ncl`:

```scrut
$ mkdir -p workspace/member && printf '[workspace]\nmembers = ["member"]\n' > workspace/Cargo.toml
```

```scrut
$ printf '[package]\nname = "member"\nversion = "0.1.0"\n\n[lints.rust]\nunsafe_code = "forbid"\n' > workspace/member/Cargo.toml
```

```scrut
$ cat > workspace/gens.ncl <<NCL
> let loqui = import loqui in
> { registries.loqui.path = "$registry/loqui" }
> & loqui.rust
> NCL
```

```scrut
$ opens "$here/workspace/gens.ncl" workspace/gens.ncl | lsp | jq -r '.params | (.uri | split("/") | last) + ": " + .diagnostics[].message' | sort
cargo.ncl: member/Cargo.toml#lints.workspace: the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect]
gens.ncl: member/Cargo.toml#lints.workspace: the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect]
```
