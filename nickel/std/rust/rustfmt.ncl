# rustfmt configuration: whichever of its file names the project uses.
let core = import "core.ncl" in
let constants = import "constants.ncl" in
{
  inputs = fun _ => constants.rustfmt_configs,

  select = fun files => { config = core.one_of constants.rustfmt_configs files },
}
