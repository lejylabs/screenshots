# Local zbus 6 migration

Base: published `atspi-common` 0.14.0 (Apache-2.0 OR MIT), archive SHA-256
`f8a79bed3f5b408ce3152f36e07327a845e6ed5d7e2821a89264037dbcc11daf`,
<https://github.com/odilia-app/atspi> revision `7c3ce193accd9b48929c6c845afca9c6cf250710`, path `atspi-common`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

The wire types come from `zbus::wire`, `Value` is `Variant`, and signatures are ignored with
`deserialize_ignore_signature`. zbus-lockstep 0.8 is the published version. Upstream still requires zbus 5, whose zvariant and zbus_names packages
are unmaintained (RUSTSEC-2026-0370, 2026-0371, 2026-0372 and 2026-0724). Data model and wire
signatures are unchanged. Remove this copy once upstream uses zbus 6.
