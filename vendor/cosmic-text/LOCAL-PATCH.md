# Maintained font database

Base: published `cosmic-text` 0.19.0 (MIT OR Apache-2.0), archive SHA-256
`be17b688510d934ce13f48a2beba700e11583e281e0fda99c22bb256a14eda73`,
<https://github.com/pop-os/cosmic-text> revision `c24886c2471e5606587c46090cd25dbbf209186b`. The original
license files are kept. Cargo's lock file, original manifest and cache markers are left out.

fontdb 0.23 becomes 0.24, which no longer needs the unmaintained ttf-parser (RUSTSEC-2026-0192).
Only the manifest changes. Shaping still runs through HarfRust 0.5 and Skrifa.
