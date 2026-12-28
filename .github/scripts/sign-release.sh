#!/usr/bin/env bash
# Writes the signed files of a release, in the form crates/app-core/src/update.rs expects. Nightlies
# and regular versions have a key of their own.
#   SIGNING_KEY=<private key as PEM> sign-release.sh <version> <folder with both programs> <new folder>
# It uses only OpenSSL and jq, so that no code of a dependency runs beside the key.
set -euo pipefail
version=$1 input=$2 output=$3
case $version in *nightly.*) trusted=config/nightly-public-key.txt ;; *) trusted=config/update-public-key.txt ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(umask 077 && printf '%s\n' "$SIGNING_KEY" > "$work/key.pem")

public=$(openssl pkey -in "$work/key.pem" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \r\n')
if [ "$public" != "$(tr -d '\r\n' < "$trusted")" ]; then
  echo "The key does not belong to $trusted" >&2
  exit 1
fi

mkdir "$output"
program=$output/screenshots-windows-x64.exe
cp "$input/screenshots.exe" "$program"
cp "$input/screenshots-setup.exe" "$output/screenshots-windows-x64-setup.exe"
jq -n --arg version "$version" --arg file "$(basename "$program")" \
  --argjson size "$(wc -c < "$program")" --arg sha256 "$(sha256sum < "$program" | cut -d ' ' -f 1)" \
  '{format: 1, version: $version, artifacts: [{target: "x86_64-pc-windows-msvc", file: $file, size: $size, sha256: $sha256}]}' \
  > "$output/release.json"
openssl pkeyutl -sign -rawin -inkey "$work/key.pem" -in "$output/release.json" -out "$output/release.json.sig"
openssl pkey -in "$work/key.pem" -pubout -out "$work/public.pem"
openssl pkeyutl -verify -rawin -pubin -inkey "$work/public.pem" -in "$output/release.json" -sigfile "$output/release.json.sig"
