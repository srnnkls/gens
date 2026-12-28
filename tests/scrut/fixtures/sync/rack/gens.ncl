let bolts = import bolts in
let nuts = import nuts in
{ registries = { bolts.git = "https://git.test/bolts", nuts.path = "../nuts" } }
& bolts.bolts
& nuts.nuts
