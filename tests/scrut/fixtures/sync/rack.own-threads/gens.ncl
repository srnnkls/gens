let bolts = import bolts in
let nuts = import nuts in
{ registries = { bolts.git = "https://git.test/bolts", threads = { git = "https://git.test/threads", tag = "v1" }, nuts.path = "../nuts" } }
& bolts.bolts
& nuts.nuts
