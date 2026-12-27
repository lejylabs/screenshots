# Local zbus 6 migration

Base: published `atspi-proxies` 0.14.0 (Apache-2.0 OR MIT), archive SHA-256
`53403acd3ab2fdb5914f6558da22e540fc07656fce5510f8c02be0e6ef68413e`,
<https://github.com/odilia-app/atspi> revision `7c3ce193accd9b48929c6c845afca9c6cf250710`, path `atspi-proxies`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

The proxies use the zbus 6 builder and `zbus::wire` types. Upstream still requires zbus 5, whose zvariant and zbus_names packages
are unmaintained (RUSTSEC-2026-0370, 2026-0371, 2026-0372 and 2026-0724). Data model and wire
signatures are unchanged. Remove this copy once upstream uses zbus 6.
