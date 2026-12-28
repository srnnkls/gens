let own = import own in
{ name = "own", gens = "0.1", packages.format = "format" }
& own.format
& { rustfmt.width = 80 }
