let owners = import owners in
{ registries.owners.path = "../owners" }
& owners.page
& { page = { team = "storage", dir = "groups", notice = "open\n" } }
& {
