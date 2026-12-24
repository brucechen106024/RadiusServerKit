#!/usr/bin/env bash
set -euo pipefail
umask 077
HELPER="$(realpath "${1:-target/release/rsk-helper}")"
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
"$HELPER" pki-init-ca "$TMP/ca" Test-CA
"$HELPER" pki-csr "$TMP/csr" camera01 ECCP256
"$HELPER" pki-sign "$TMP/ca" camera01 "$TMP/csr/camera01.csr" client
"$HELPER" pki-crl "$TMP/ca"
"$HELPER" pki-verify "$TMP/ca/issued/camera01.pem" "$TMP/ca/ca.pem" sslclient "$TMP/ca/ca.crl.pem"
"$HELPER" pki-revoke "$TMP/ca" camera01
if "$HELPER" pki-verify "$TMP/ca/issued/camera01.pem" "$TMP/ca/ca.pem" sslclient "$TMP/ca/ca.crl.pem"; then
 echo "FAIL: revoked cert accepted";exit 1
fi
echo "PASS: CSR issuance and revocation"
