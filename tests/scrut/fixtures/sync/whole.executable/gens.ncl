let gens = import gens in
{ tools = { check | default = "#!/bin/sh\necho ok\n", outputs = { "bin/check" | gens.Executable = tools.check } } }
