let base = import base in {
  low = { low = { size | default = base.size, outputs."low.toml" = { size = low.size } } },
}
