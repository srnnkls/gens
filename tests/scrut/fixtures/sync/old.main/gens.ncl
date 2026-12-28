let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", branch = "main" } }
& screws.screws
