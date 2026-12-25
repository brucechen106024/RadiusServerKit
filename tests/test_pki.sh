#!/usr/bin/env bash
set -euo pipefail
umask 077
HELPER="$(realpath "${1:-target/release/rsk-helper}")"
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
CA="$TMP/ca"
verify() { "$HELPER" pki-verify "$CA/issued/$1.pem" "$CA/ca.pem" sslclient "$CA/ca.crl.pem"; }
fail() { echo "FAIL: $1"; exit 1; }
"$HELPER" pki-init-ca "$CA" Test-CA
# camera02 is never revoked: it shows that the CRL itself still works.
for id in camera01 camera02; do
  "$HELPER" pki-csr "$TMP/csr" "$id" ECCP256
  "$HELPER" pki-sign "$CA" "$id" "$TMP/csr/$id.csr" client
done
"$HELPER" pki-crl "$CA"
verify camera01 || fail "new cert rejected"
"$HELPER" pki-revoke "$CA" camera01
verify camera02 || fail "unrevoked cert rejected; the CRL or the verifier is broken"
if verify camera01; then fail "revoked cert accepted"; fi
# A rejection alone proves nothing: it must be for revocation.
reason="$(openssl verify -CAfile "$CA/ca.pem" -CRLfile "$CA/ca.crl.pem" -crl_check "$CA/issued/camera01.pem" 2>&1 || true)"
grep -q 'certificate revoked' <<<"$reason" || fail "rejected for another reason: $reason"
echo "PASS: CSR issuance and revocation"
