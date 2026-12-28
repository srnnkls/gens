let axe = import axe in
let drill = import drill in
{ registries = { axe.path = "../axe", drill.path = "../drill" } }
& axe.axe
& drill.drill
