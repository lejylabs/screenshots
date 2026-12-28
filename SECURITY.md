# Security

## Reporting a vulnerability

Please do not open a public issue. Use
[Report a vulnerability](https://github.com/lejylabs/screenshots/security/advisories/new) instead;
only the maintainers can read it. A GitHub account is required.

Helpful details are the version (bottom left in the app), the operating system, what an attacker
could do and the steps to reproduce it. Leave out real screenshots, passwords and keys.

We keep you informed in the report and publish an advisory once a fixed version is available. You
are named in it if you wish.

## Supported versions

Fixes go into the next version only. Please check with the newest
[release](https://github.com/lejylabs/screenshots/releases) or nightly build before reporting.

## What matters most

- Updates that install without a valid signature
- Images, recordings or credentials that leave the computer without being asked for
- Files or links that run code when they are opened, imported or dropped into the app
- Uploads that accept the wrong server

The checks for vulnerable dependencies run on every change of the dependencies and every day. How
releases are signed and protected is described in [docs/releasing.md](docs/releasing.md), and how
to verify the Linux and macOS packages as well.
