
let house = import house in
{ registries.house.path = "../house" }
& house.format
& { format.width = 90 }
