#!/usr/bin/env bash
# Generate self-signed dev certificates for game101 local TLS testing.
# Outputs under .dev-certs/ (git-ignored). Requires openssl >= 3.0.
# Usage: ./scripts/dev-generate-certs.sh [DAYS=365]

set -euo pipefail

DAYS="${1:-365}"
DIR="$(cd "$(dirname "$0")/.." && pwd)/.dev-certs"
mkdir -p "$DIR"

echo "Generating dev certs in $DIR (valid for $DAYS days)..."

# --- CA ---
openssl req -x509 -newkey ed25519 -keyout "$DIR/ca-key.pem" -out "$DIR/ca-cert.pem" \
  -days "$DAYS" -nodes \
  -subj "/CN=game101-dev-ca"

# --- Server ---
openssl req -newkey ed25519 -keyout "$DIR/server-key.pem" -out "$DIR/server-csr.pem" \
  -nodes -subj "/CN=localhost"

openssl x509 -req -in "$DIR/server-csr.pem" -CA "$DIR/ca-cert.pem" -CAkey "$DIR/ca-key.pem" \
  -CAcreateserial -out "$DIR/server-cert.pem" -days "$DAYS" \
  -extfile <(printf "subjectAltName=DNS:localhost,IP:127.0.0.1")

# --- Client (mTLS) ---
openssl req -newkey ed25519 -keyout "$DIR/client-key.pem" -out "$DIR/client-csr.pem" \
  -nodes -subj "/CN=game101-dev-client"

openssl x509 -req -in "$DIR/client-csr.pem" -CA "$DIR/ca-cert.pem" -CAkey "$DIR/ca-key.pem" \
  -CAcreateserial -out "$DIR/client-cert.pem" -days "$DAYS"

rm -f "$DIR"/*.csr.pem "$DIR"/*.srl

echo "Done. Files:"
ls -1 "$DIR"
echo ""
echo "NOTE: These are for local development only. Never commit .dev-certs/."
