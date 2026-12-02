# Third-party components

OmarProxy now links PumboMC/PumboProx crates `pumbo-translate-mv`, `pumbo-data`,
`pumbo-protocol` and their dependencies, pinned to commit
`97232b45ffb5c293c7cdad51acb6a376dcbb097b`.
Source: https://github.com/PumboMC/PumboProx
License: GPL-3.0. Preserve upstream LICENSE/NOTICE and comply with GPL source
and licensing requirements when distributing the combined application.

`src/pumbo.rs` adapts the data-loading approach from upstream
`crates/pumbo-translate/src/multiversion.rs` under that license.
Upstream translation code contains additional attributions in its NOTICE files.
No Java process is launched by this integration.

OmarProxy also links Crefax/Ghast 0.4.7 (`ghast`, `ghast-client`,
`ghast-protocol` and supporting crates), pinned to commit
`43c089fd21514c74edfd64692af8e6c852906796`.
Source: https://github.com/Crefax/Ghast
License: MIT OR Apache-2.0. The selected features provide native clients for
protocols 47, 338, 340, 751, 753, 754, 775 and 776. Ghast is used as a bot
backend, not as a general-purpose protocol translation proxy. No Java process
is launched by this integration either.

## minecraft-data (PrismarineJS)

`assets/protocol/*.json` (protocol schemas and entity metadata names) and
`assets/legacy/*` (pre-1.13 id tables) are derived from
https://github.com/PrismarineJS/minecraft-data, MIT License,
Copyright (c) 2015 PrismarineJS. Tables in `assets/versions` are generated
from vanilla server reports by `tools/gen_version_tables.py`.
