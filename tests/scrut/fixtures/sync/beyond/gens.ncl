let dist = true in
{
  tool = {
    width | default = 90,
    outputs =
      { "rustfmt.toml" = { max_width = tool.width } }
      & (if dist then { "dist.toml" = { ci = "github" } } else {}),
  }
  & (if dist then { outputs."extra.toml" = { on = true } } else {}),
}
