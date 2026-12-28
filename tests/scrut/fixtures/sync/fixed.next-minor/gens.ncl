let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", version = "0.2" } }
& screws.screws
