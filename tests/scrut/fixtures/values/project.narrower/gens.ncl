let kit = import kit in
{ registries.kit.path = "../kit" }
& kit.kit
& { format.width = 80 }
