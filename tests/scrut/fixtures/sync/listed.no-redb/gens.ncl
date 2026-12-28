let keyed = import keyed in
{ registries.keyed.path = "../keyed" }
& keyed.deny
