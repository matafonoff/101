# Generate self-signed dev certificates for game101 local TLS testing.
# Outputs under .dev-certs/ (git-ignored). Requires openssl >= 3.0 in PATH.
# Usage: .\scripts\dev-generate-certs.ps1 [-Days 365]

param(
    [int]$Days = 365
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Root = (Get-Item "$PSScriptRoot\..").FullName
$Dir = Join-Path $Root ".dev-certs"
New-Item -ItemType Directory -Force -Path $Dir | Out-Null

Write-Host "Generating dev certs in $Dir (valid for $Days days)..."

# --- CA ---
& openssl req -x509 -newkey ed25519 -keyout "$Dir\ca-key.pem" -out "$Dir\ca-cert.pem" `
    -days $Days -nodes -subj "/CN=game101-dev-ca"

# --- Server ---
& openssl req -newkey ed25519 -keyout "$Dir\server-key.pem" -out "$Dir\server-csr.pem" `
    -nodes -subj "/CN=localhost"

$ExtFile = New-TemporaryFile
Set-Content -Path $ExtFile -Value "subjectAltName=DNS:localhost,IP:127.0.0.1"
& openssl x509 -req -in "$Dir\server-csr.pem" -CA "$Dir\ca-cert.pem" -CAkey "$Dir\ca-key.pem" `
    -CAcreateserial -out "$Dir\server-cert.pem" -days $Days -extfile $ExtFile
Remove-Item $ExtFile

# --- Client (mTLS) ---
& openssl req -newkey ed25519 -keyout "$Dir\client-key.pem" -out "$Dir\client-csr.pem" `
    -nodes -subj "/CN=game101-dev-client"

& openssl x509 -req -in "$Dir\client-csr.pem" -CA "$Dir\ca-cert.pem" -CAkey "$Dir\ca-key.pem" `
    -CAcreateserial -out "$Dir\client-cert.pem" -days $Days

Remove-Item -Force "$Dir\*.csr.pem", "$Dir\*.srl" -ErrorAction SilentlyContinue

Write-Host "Done. Files:"
Get-ChildItem $Dir | Select-Object -ExpandProperty Name
Write-Host ""
Write-Host "NOTE: These are for local development only. Never commit .dev-certs/."
