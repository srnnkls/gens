{
  hooks = {
    layers | default = {},
    outputs = { "hooks.txt" = std.string.join "\n" (std.record.fields hooks.layers) ++ "\n" },
  },
}
