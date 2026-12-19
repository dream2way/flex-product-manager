<#
.SYNOPSIS
Safely Authenticode-signs and verifies an explicit Windows release artifact.

.DESCRIPTION
Day 9 signing readiness script for Flex Product Manager.
- Never generates self-signed certificates.
- Never exports or prints private-key material.
- Fails closed when certificate selection is missing, ambiguous, expired,
  missing Code Signing EKU (1.3.6.1.5.5.7.3.3), or lacks a private key.
- Requires explicit SHA-256 timestamp URL unless -TimestampUrl is approved.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ArtifactPath,

    [Parameter(Mandatory = $true)]
    [string]$CertificateThumbprint,

    [Parameter(Mandatory = $false)]
    [ValidateSet("CurrentUser", "LocalMachine")]
    [string]$StoreLocation = "CurrentUser",

    [Parameter(Mandatory = $true)]
    [string]$TimestampUrl
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# 1. Validate artifact path exists and is a regular file
if (-not (Test-Path -LiteralPath $ArtifactPath -PathType Leaf)) {
    throw "Artifact file does not exist: $ArtifactPath"
}
$resolvedArtifact = (Resolve-Path -LiteralPath $ArtifactPath).Path

# Validate approved HTTPS timestamp URL (never arbitrary or empty)
if ([string]::IsNullOrWhiteSpace($TimestampUrl) -or -not $TimestampUrl.StartsWith("https://", [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "TimestampUrl must be a non-empty verified https:// RFC-3161 timestamp endpoint."
}

# 2. Locate Windows SDK x64 signtool.exe
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
if (-not $signtool) {
    $cmd = Get-Command "signtool.exe" -ErrorAction SilentlyContinue
    if ($cmd) { $signtool = $cmd.Source }
}
if (-not $signtool -or -not (Test-Path -LiteralPath $signtool -PathType Leaf)) {
    throw "signtool.exe was not found in Windows Kits x64 directories or PATH."
}

# 3. Normalize thumbprint selector & inspect certificate metadata only
$normalizedThumb = ($CertificateThumbprint -replace "\s+", "").ToUpperInvariant()
if ($normalizedThumb -notmatch "^[0-9A-F]{40,64}$") {
    throw "CertificateThumbprint must be a 40- or 64-character hex thumbprint."
}

$storePath = "Cert:\$StoreLocation\My"
if (-not (Test-Path -LiteralPath $storePath)) {
    throw "Certificate store unavailable: $storePath"
}

$matches = @(Get-ChildItem -LiteralPath $storePath | Where-Object { $_.Thumbprint.ToUpperInvariant() -eq $normalizedThumb })
if ($matches.Count -eq 0) {
    throw "AUTHENTICODE SIGNING BLOCKED: No certificate matching thumbprint '$normalizedThumb' in $storePath."
}
if ($matches.Count -gt 1) {
    throw "AUTHENTICODE SIGNING BLOCKED: Ambiguous certificate selection ($($matches.Count) matches) for '$normalizedThumb'."
}

$cert = $matches[0]
$now = Get-Date
if ($now -lt $cert.NotBefore -or $now -gt $cert.NotAfter) {
    throw "AUTHENTICODE SIGNING BLOCKED: Certificate is outside validity window ($($cert.NotBefore) .. $($cert.NotAfter))."
}
if (-not $cert.HasPrivateKey) {
    throw "AUTHENTICODE SIGNING BLOCKED: Selected certificate does not have an accessible local private key."
}

$hasCodeSigningEku = ($cert.EnhancedKeyUsageList | Where-Object { $_.ObjectId -eq "1.3.6.1.5.5.7.3.3" }) -ne $null
if (-not $hasCodeSigningEku) {
    throw "AUTHENTICODE SIGNING BLOCKED: Certificate lacks Code Signing EKU (1.3.6.1.5.5.7.3.3)."
}

# Verify chain trust before signing
$chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
$chainBuilt = $chain.Build($cert)
if (-not $chainBuilt) {
    $statuses = ($chain.ChainStatus | ForEach-Object { $_.StatusInformation.Trim() }) -join "; "
    throw "AUTHENTICODE SIGNING BLOCKED: Certificate chain trust failed: $statuses"
}

Write-Host "Using verified Code Signing cert Subject='$($cert.Subject)' Issuer='$($cert.Issuer)' Expires='$($cert.NotAfter)'"

# 4. Execute signtool sign with SHA-256 digest & RFC-3161 SHA-256 timestamp
$signArgs = @(
    "sign",
    "/sha1", $cert.Thumbprint,
    "/fd", "sha256",
    "/tr", $TimestampUrl,
    "/td", "sha256",
    "/v",
    $resolvedArtifact
)
if ($StoreLocation -eq "LocalMachine") {
    $signArgs = @("sign", "/sm") + $signArgs[1..($signArgs.Length - 1)]
}

& $signtool @signArgs
if ($LASTEXITCODE -ne 0) {
    throw "signtool sign failed with exit code $LASTEXITCODE"
}

# 5. Strictly verify Authenticode signature after signing
& $signtool verify /pa /v $resolvedArtifact
if ($LASTEXITCODE -ne 0) {
    throw "signtool verify failed with exit code $LASTEXITCODE"
}

$finalSig = Get-AuthenticodeSignature -LiteralPath $resolvedArtifact
if ($finalSig.Status -ne "Valid") {
    throw "Post-sign Authenticode verification returned '$($finalSig.Status)' instead of 'Valid'."
}

$hash = (Get-FileHash -LiteralPath $resolvedArtifact -Algorithm SHA256).Hash
[PSCustomObject]@{
    artifact = $resolvedArtifact
    sha256 = $hash
    authenticode_status = $finalSig.Status.ToString()
    signer_subject = $finalSig.SignerCertificate.Subject
    timestamp_present = ($null -ne $finalSig.TimeStamperCertificate)
} | Format-List
