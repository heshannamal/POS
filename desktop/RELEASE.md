# Windows desktop release and update security

This document covers Phase 10.9–10.11 packaging preparation. The Windows client remains **online-only** and must not process real payments until Windows hardware acceptance tests and API rollout have passed.

## CI channels

1. **Windows POS Desktop Installer** (automatic on changes in `desktop/`) builds an **unsigned** NSIS installer and runs `cargo test --lib` on Windows. The resulting `pos-cloud-desktop-windows` artifact is intended for staging/testing only.
2. **Signed Windows Desktop Release** (manual `workflow_dispatch`, protected `desktop-production` GitHub environment) builds the same app, runs native tests, then performs Windows Authenticode signing and verification. It refuses to upload a release artifact if signing fails or required credentials are missing. It does **not** publish to GitHub Releases or distribute updates.

## Set up Windows Authenticode signing

A valid code-signing certificate issued to the organization is required. Windows Authenticode signing is distinct from the Tauri updater's separate signing key.

In GitHub repository settings:

1. Create protected environment **`desktop-production`** and configure required deployment reviewers; restrict permitted branches to `main`.
2. Add environment secret **`WINDOWS_SIGNING_CERT_PFX_BASE64`** with the base64 encoding of the signing certificate's **PFX contents**. Do not commit the PFX.
3. Add environment secret **`WINDOWS_SIGNING_CERT_PASSWORD`** with its strong PFX password. Keep both secrets restricted to authorized maintainers.
4. From GitHub Actions, launch **Signed Windows Desktop Release**. The workflow compiles, timestamps, signs and verifies a single NSIS executable. The output is the `pos-cloud-desktop-SIGNED-windows` artifact alongside SHA-256 information.
5. Validate the published executable on a clean, non-admin Windows 11 test workstation: certificate trust, signature issuer, install/uninstall behavior, WebView2, antivirus, API connectivity and hardware.

If the signing key is HSM-backed or not exportable to PFX, **do not export private keys**. Replace the signing workflow with an approved HSM/managed-signing provider (e.g., a certificate-authority-backed signing service) using short-lived workload identity. The supplied PFX workflow is only one supported path.

## Automatic updates — not enabled yet

The current installer does **not** auto-update. A secured update channel requires all of:

- Dedicated Tauri updater signing key, with its **public key baked into the application**. Keep its private key protected in a CI secret or managed vault, completely separate from Windows Authenticode.
- An HTTPS update endpoint whose contents are controlled by the vendor. The update manifest must identify a single supported OS/architecture, version and signed payload.
- A release workflow that rejects unsigned or stale artifacts and only publishes after manual production approval.
- Rollback/recovery policy, compatibility checks for Laravel API v1, and staging testing for interruptions during an update.
- No updater endpoint/public key should be invented or enabled before these are provisioned.

Do not put signing material, access tokens, or other secrets in repo files, workflow output or support tickets. Never install arbitrary update binaries based solely on a server-provided URL without signature verification.

## Hardware acceptance

See [Phase 10 Hardware Integration](../docs/PHASE10-HARDWARE.md). Native Rust compilation and successful Windows spooling do not prove receipt printing, paper cut, or physical cash drawer movement. Perform end-to-end testing using supported ESC/POS printers, drawer wiring, and barcode scanners.

## Build locally

```powershell
cd C:\wamp64\www\POS\desktop
npm install
npx tauri icon src-tauri/icons/app-icon.svg
cd src-tauri
cargo test --lib
cd ..
npm run build:desktop
```

Built NSIS executables appear in `desktop\src-tauri\target\release\bundle\nsis\`.
