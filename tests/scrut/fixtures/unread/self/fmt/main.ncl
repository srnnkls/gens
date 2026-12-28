let widths = (import "../gens.ncl").widths in
{ fmt = { width | default = widths.narrow, outputs."fmt.json" = { width = fmt.width } } }
