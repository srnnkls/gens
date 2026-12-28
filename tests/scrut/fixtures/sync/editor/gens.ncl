let gens = import gens in
{
  editor.outputs."settings.jsonc".rulers.default =
    gens.alone "the editor takes either its default rulers or yours" true,
}
