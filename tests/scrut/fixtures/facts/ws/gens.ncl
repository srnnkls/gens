let probe = import probe in
{ registries.probe.path = "../probe" }
& probe.layout
