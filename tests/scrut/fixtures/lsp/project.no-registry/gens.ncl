let house = import house in
{ registries.house.path = "../gone" }
& house.format
& { format.width = 90 }
