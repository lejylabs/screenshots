# Local zbus 6 migration

Base: published `accesskit_unix` 0.24.2 (MIT OR Apache-2.0), archive SHA-256
`f3306042385f495780540ed0689c8caf3b976b13a6caccda93be9b745417060e`,
<https://github.com/AccessKit/accesskit> revision `6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8`, path `adapters/unix`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

The adapter uses `zbus::wire` types and the zbus 6 builder. Its accessibility thread runs
`zbus::block_on`, and zbus drives both connections itself. The adapter's own executor
(`executor.rs`) and its tasks are therefore gone. Adding an interface to the object server now
returns `None` when it was new.
Upstream still requires zbus 5, see `vendor/atspi-common/LOCAL-PATCH.md`. The accessibility data
model is unchanged.

The published crate omits the license files. `LICENSE-MIT` and `LICENSE-APACHE` are the unchanged
files of the revision above.
