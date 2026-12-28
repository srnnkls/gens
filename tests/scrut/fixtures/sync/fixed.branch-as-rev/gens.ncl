let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", rev = "main" } }
& screws.screws
