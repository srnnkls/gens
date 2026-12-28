let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", tag = "v0.2.0" } }
& screws.screws
