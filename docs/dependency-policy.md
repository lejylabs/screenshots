# Native dependency policy

| Check | Where | When | Blocks a release |
| --- | --- | --- | --- |
| Licenses | job `licenses` in `ci.yml` | every change except documentation | yes |
| Fingerprints of `vendor/` | `cargo xtask check vendor`, in `ci.yml` after the tests | every change except documentation | yes |
| Security advisories | `advisories.yml` | daily, and when `Cargo.lock` or the policy changes | versions yes, nightlies only get a warning |

Advisories appear without a change here, so they stop no other change: the run fails and GitHub mails it.
A version is published without anyone being asked, so the release build refuses to start while the last
run on `main` failed.

Cargo Deny skips advisory matching for packages whose metadata source is `None`; its registry
advisory pass alone does not cover our vendored patches. They have a second check of their own.

`deny.toml` selects exactly the existing Linux x86_64/aarch64, Windows x86_64
MSVC and macOS ARM64/x86_64 targets, normal/build dependencies and default
features. It enables no optional backend, all-features, browser or fuzzing
configuration. Unpublished roots stay checked; workspace dev dependencies
are excluded. Only advisories and licenses run, without bans/source checks.
Unknown/unlicensed packages have no allowance.

The explicit SPDX families are MIT, Apache-2.0 (including its separately named
LLVM exception), BSD-2/3-Clause, ISC, Zlib, BSL-1.0, 0BSD, CC0-1.0 and Unicode-3.0.
MPL-2.0 is limited to exact cbindgen 0.28.0, dwrote 0.11.5 and option-ext 0.2.0.
GPL-3.0-or-later is limited to the crates of this repository.
The main policy has no advisory ignores; vulnerabilities, all selected
unmaintained/unsound matches and yanked versions fail.

## Vendored upstream advisory coverage

The job uses one actual locked default-feature Cargo metadata snapshot for both checks. Cargo Deny's
own filtered crate listing identifies selected native packages. The explicit `--exclude-dev` flag is
used for listings and checks: the listing route does not merge every graph flag from configuration
like the check route.

`cargo xtask vendored-advisory-view` creates a separately labeled published-base
advisory view. Each selected local third-party package requires a reviewed
name/version/path mapping in `config/vendored-upstream-advisories.json`. The
script verifies its complete regular source-byte fingerprint, downloads the
exact published base archive, verifies its pinned publisher checksum and checks
its original manifest identity. The committed checksums were independently
confirmed through the official crates.io version API. Unknown mappings, changed
source and archive mismatches fail. First-party workspace packages are classified
separately and never assigned a false crates.io identity.

Only a verified vendor package's advisory source identity changes. Actual IDs,
versions, checksums, resolve edges, features and target predicates stay unchanged;
no upstream dependency graph is resolved. The sparse crates.io identity is
deliberate: pinned Cargo Deny recognizes it for RustSec, while pinned krates 0.21.2
does not replace local features with published index features for that spelling.
The job compares the entire actual/projected selected crate listing and fails
on any difference.

The second check runs advisories only against this view and the same freshly
fetched RustSec snapshot, with fetching disabled in that second stage. The view
is never used for builds, dependency resolution or license acceptance. It reports
advisories conservatively against the published base version; it does not claim
our patched source is an unmodified registry package. Listing licenses in the
view is solely a selected-graph comparison, not a license-policy pass.

## No advisory exceptions

The main and the generated policy are both ignore-free. The only former exception,
RUSTSEC-2024-0429 for a patched GLib 0.18.5, was removed on 2026-12-27 together with
GTK/GLib itself. Any advisory that matches a vendored package's published base
fails until the package is updated, replaced or removed.

## Changing a vendored crate

`cargo xtask check vendor` fails as soon as a file in `vendor/` changes and prints the new
fingerprint. Review the change, then copy the value to `local_source` in
`config/vendored-upstream-advisories.json`. `.gitattributes` keeps the bytes of these files the same on
every system, so the fingerprint does not depend on where it was computed.

## Obligations and cost

cargo-deny 0.20.2 is installed as a prebuilt program whose checksum the pinned install action
verifies. The RustSec database is always fetched afresh.

Until 2026-12-30 one job compiled cargo-deny from source, recorded evidence for every run and tested
the tool with artificial advisories and licenses (`dependency-policy-controls`). It failed often,
blocked releases for reasons unrelated to them and was replaced by the checks above. The controls are
in the Git history, for instance to try a new version of cargo-deny.

This machine compatibility policy does not establish legal approval or complete
distribution compliance. Preserve original copyright/license/patent notices,
MPL-covered source availability and modification notices, native-library terms
and separate runtime notices. Existing package notice/source checks remain
required. The application's GPL-3.0-or-later license does not replace dependency terms or
approve a future FFmpeg bundle.

Fingerprinting excludes only root `target`, `.git` and `.cargo-ok` bookkeeping.
Each package admits at most 4096 regular files, 8192 entries and 32 MiB of source;
each file is at most 16 MiB. Selected source totals are capped at 256 MiB. Archives
are at most 8 MiB each and 64 MiB in total, processed sequentially with fixed public
URLs and checksum checks. Each unpacked tar is capped at 64 MiB/4096 members;
reader/container copies add bounded CI memory.
Metadata is capped at 16 MiB, provenance at 1 MiB and selected listings at 4 MiB.
This is work for CI and development only: no application dependency, startup action, resident worker,
runtime/timer, background network check, pixel allocation or PLAN budget change.

References: [Cargo Deny configuration](https://embarkstudios.github.io/cargo-deny/checks/cfg.html),
[pinned advisory matching](https://github.com/EmbarkStudios/cargo-deny/blob/bca0dde53651ee946720e4540b5ce2610bec8f06/src/advisories/helpers/db.rs),
[removed GLib advisory](https://rustsec.org/advisories/RUSTSEC-2024-0429.html).
