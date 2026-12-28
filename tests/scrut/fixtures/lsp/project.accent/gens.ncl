let house = import house in
{ registries.house.path = "../house" }
& house.format
& { format.edition = "é", format.width = 90 }
