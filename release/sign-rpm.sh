#!/bin/sh
# Signs an .rpm with the maintainer's GPG key and writes the public key beside it, so `rpm` and `dnf` can check the file.
# Usage: release/sign-rpm.sh <key id or name> <file.rpm>...
# The key is made once, on the maintainer's computer: gpg --quick-generate-key "HorizonMods packages" rsa4096 sign 3y
# People import the public key once: sudo rpm --import HorizonMods-packages.asc
set -eu
[ $# -ge 2 ] || { echo "usage: $0 <key id or name> <file.rpm>..." >&2; exit 2; }
command -v rpmsign >/dev/null || { echo "rpmsign is missing. On Fedora: sudo dnf install rpm-sign" >&2; exit 1; }
key=$1; shift
gpg --list-secret-keys "$key" >/dev/null
for f in "$@"; do
  rpmsign --define "_gpg_name $key" --addsign "$f"
  gpg --armor --yes --export --output "$(dirname "$f")/HorizonMods-packages.asc" "$key"
  # checked against that key alone, not against what this computer already trusts
  db=$(mktemp -d)
  rpm --dbpath "$db" --import "$(dirname "$f")/HorizonMods-packages.asc"
  rpm --dbpath "$db" --checksig "$f"
  rm -rf "$db"
done
