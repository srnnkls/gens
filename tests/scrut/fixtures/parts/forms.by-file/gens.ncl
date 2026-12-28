let l = import loqui in
let part = l.git.hk in
{ registries.loqui.path = "../loqui" }
& l.python & (import "shared.ncl")
