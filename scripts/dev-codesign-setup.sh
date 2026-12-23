#!/usr/bin/env bash
# Create a stable local signing identity for development.
#
# A changing development signature can trigger repeated Keychain and TCC prompts after rebuilds.
#
# Run bash scripts/dev-codesign-setup.sh once.
#
# Prefer Apple Development if available (ADR-0022). Set MOJIROKU_DEV_SIGN_IDENTITY in the ignored
# .mojiroku-dev-sign.env at the root. Grant TCC permissions once after switching identities or
# renewing the certificate. Otherwise use mojiroku-dev.
set -euo pipefail

IDENTITY="mojiroku-dev"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -v -p codesigning 2>/dev/null | grep -q "$IDENTITY"; then
  echo "Identity already exists: $IDENTITY (no changes)"
  exit 0
fi

# Prefer Homebrew OpenSSL. Use config extensions for macOS LibreSSL compatibility.
OPENSSL=/usr/bin/openssl
[ -x /opt/homebrew/opt/openssl@3/bin/openssl ] && OPENSSL=/opt/homebrew/opt/openssl@3/bin/openssl

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/req.cnf" <<'CNF'
[req]
distinguished_name = dn
x509_extensions    = ext
prompt             = no
[dn]
CN = mojiroku-dev
[ext]
basicConstraints   = critical,CA:FALSE
keyUsage           = critical,digitalSignature
extendedKeyUsage   = critical,codeSigning
CNF

# Use a 20-year self-signed certificate to avoid annual ACL resets.
"$OPENSSL" req -x509 -newkey rsa:2048 -sha256 -days 7300 -nodes \
  -keyout "$TMP/key.pem" -out "$TMP/cert.pem" \
  -config "$TMP/req.cnf" -extensions ext >/dev/null 2>&1

# OpenSSL 3 needs legacy PKCS12 for macOS security import. LibreSSL uses it by default and lacks the
# flag.
LEGACY=""
"$OPENSSL" version | grep -qE "^OpenSSL [3-9]" && LEGACY="-legacy"

"$OPENSSL" pkcs12 -export $LEGACY -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
  -out "$TMP/id.p12" -name "$IDENTITY" -passout pass:mojiroku >/dev/null 2>&1

# Import the key into the login keychain and authorize codesign.
security import "$TMP/id.p12" -k "$KEYCHAIN" -P mojiroku \
  -T /usr/bin/codesign -T /usr/bin/security >/dev/null

echo "Created: $IDENTITY"
# Use find-certificate because find-identity omits untrusted self-signed certificates.
security find-certificate -c "$IDENTITY" -Z 2>/dev/null | sed -n 's/^SHA-1 hash: /  SHA-1: /p' || true
echo
echo "Keychain will ask for permission the next time you run just dev."
echo "Choose Always Allow to avoid password prompts after rebuilding."
