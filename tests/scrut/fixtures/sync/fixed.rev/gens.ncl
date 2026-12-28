let screws = import screws in
{ registries.screws = { git = "https://git.test/screws", rev = "8672ce219b99aa6dcb67e79d7b95bc68de47f965" } }
& screws.screws
