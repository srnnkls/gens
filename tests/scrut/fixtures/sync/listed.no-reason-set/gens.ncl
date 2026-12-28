let keyed = import keyed in
{ registries.keyed.path = "../keyed" }
& keyed.deny
& { cargo-deny.bans.deny.redb.wrappers = ["store"] }
