let low = import low in
let mid = import mid in
let top = import top in
{ registries = { low.path = "low", mid.path = "mid", top.path = "top" } }
& low.low & mid.mid & top.top
