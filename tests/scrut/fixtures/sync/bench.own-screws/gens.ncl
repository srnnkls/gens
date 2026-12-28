let axe = import axe in
let drill = import drill in
{ registries = { screws = { git = "https://git.test/screws", version = "0.2" }, axe.path = "../axe", drill.path = "../drill" } }
& axe.axe
& drill.drill
