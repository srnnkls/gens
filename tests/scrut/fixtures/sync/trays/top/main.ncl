let base = import base in {
  top = { top = { size | default = base.size, outputs."top.toml" = { size = top.size } } },
}
