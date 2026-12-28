{ templated = { python | default = "3.13", outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as 'Template) { python = templated.python } } } }
