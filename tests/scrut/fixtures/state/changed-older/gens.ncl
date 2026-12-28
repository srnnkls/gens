let kit = import kit in
{ registries.kit.path = "../kit" }
& { kit.a = 2 } & kit.kit
