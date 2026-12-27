# Local zbus 6 migration

Base: published `accesskit_atspi_common` 0.21.2 (MIT OR Apache-2.0), archive SHA-256
`49d8189d4f4ea662799d2ecfc5274643d6c00ae0537f3b117e59cb71674ebb0a`,
<https://github.com/AccessKit/accesskit> revision `6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8`, path `adapters/atspi-common`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

Two imports take their types from `zbus::wire`.
Upstream still requires zbus 5, see `vendor/atspi-common/LOCAL-PATCH.md`. The accessibility data
model is unchanged.

The published crate omits the license files. `LICENSE-MIT` and `LICENSE-APACHE` are the unchanged
files of the revision above.
