let common = import common in
{ registries.common.path = "../common" }
& common.templated
