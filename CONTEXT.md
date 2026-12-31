# Context

Domain language for Cargopit. Seeded lazily during architecture reviews; terms are added as decisions crystallize, not upfront.

## Session

| Term | Definition | Aliases to avoid |
| --- | --- | --- |
| **Play session** | One running `cargopit play`: the simd mapping plus the configured devices ticked from live `SIMAPI.DAT`. | session, run, instance |
| **Device entry** | One configured device inside a profile: a type plus its settings keys. | device (ambiguous), row |
| **Device family** | A group of devices sharing a wire protocol and adapter behavior, such as shift lights, CSL pedals, or SimLED. | device type, class |
| **Port factory** | Opens live or captured device ports for one profile load and shares serial handles by configured path. | |
| **Device adapter** | The module in `cargopit-devices` that owns one **device family**'s open, tick, and release behavior behind a single small interface. | driver, handler, backend |

## Relationships

- A **device adapter** is implemented per **device family** and lives in `cargopit-devices` next to that family's protocol encoders.
- A **play session** holds one adapter instance per successfully opened **device entry**; the runtime keeps the per-entry counters (updates, overruns) and the scheduler registration. The adapter registry matches entries to a family, and each scheduled tick calls that adapter directly.
- The registry and adapters read each **device entry** through the config types and name tables in `cargopit-config`.
- A **device adapter** opens and releases its ports through the device crate. The **port factory** selects live or captured I/O and retains the baud rate from the first serial open.
