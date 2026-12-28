{ templated = { values | default = {}, outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as 'Template) templated.values } } }
