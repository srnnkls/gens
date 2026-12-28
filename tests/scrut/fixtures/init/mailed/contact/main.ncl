let gens = import gens in
{ contact = { mail | String | gens.Init | default = gens.host.git.email, outputs."contact.json".mail = contact.mail } }
