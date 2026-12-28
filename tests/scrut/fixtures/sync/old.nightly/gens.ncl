let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", tag = "nightly" } }
& screws.screws
