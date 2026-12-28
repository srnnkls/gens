let loqui = import loqui in
let extra = import extra in
{ registries = { loqui.git = "https://github.com/srnnkls/loqui", extra.path = "../extra" } }
& loqui.rust
& extra.width
