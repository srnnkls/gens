let base = import base in {
  mid = { mid = { size | default = base.size, outputs."mid.toml" = { size = mid.size } } },
}
