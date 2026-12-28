{
  rustfmt = {
    width | default = 90,
    tabs | default = false,
    notes | default = "Formatted by gens.\n",
    outputs = {
      "rustfmt.toml" = { max_width = rustfmt.width, hard_tabs = rustfmt.tabs },
      "NOTES.md" = rustfmt.notes,
    },
  },
}
