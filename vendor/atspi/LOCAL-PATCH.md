# Local zbus 6 migration

Base: published `atspi` 0.30.0 (Apache-2.0 OR MIT), archive SHA-256
`6bf601cccedfffec598ec2db1f9d6745885458bccc0e8916d7023f017c94b3d0`,
<https://github.com/odilia-app/atspi> revision `7c3ce193accd9b48929c6c845afca9c6cf250710`, path `atspi`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

Only the manifest changes, to zbus 6.9. Upstream still requires zbus 5, whose zvariant and zbus_names packages
are unmaintained (RUSTSEC-2026-0370, 2026-0371, 2026-0372 and 2026-0724). Data model and wire
signatures are unchanged. Remove this copy once upstream uses zbus 6.
