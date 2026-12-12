# Building and distributing on Windows

## Build

```powershell
cd apps\windows
npm install
npm run tauri build
```

Installers are written to `target\release\bundle\nsis\` (`.exe`, per-user
install) and `target\release\bundle\msi\`.

## Code signing

Unsigned installers trigger SmartScreen warnings. Before a public release,
obtain a code-signing certificate and configure
`bundle.windows.certificateThumbprint` (or a signing command) in
`tauri.conf.json`, following the Tauri Windows signing guide. Sign in CI from
a protected secret, never from a developer machine.

## Antivirus

Miner programs such as XMRig are commonly classified as potentially unwanted
applications (PUA) or "coin miners" by Windows Defender and other antivirus
products, whether or not the wrapper is signed. Expect this and plan for it:

* The installer does **not** bundle XMRig. Users bring their own copy, so the
  installer itself contains no miner.
* The XMRig section of Settings warns that antivirus may quarantine it and
  says to allow it only for a copy the user downloaded and verified.
* If the app itself is flagged, submit the signed build to Microsoft's
  security intelligence submission portal as a false positive, with a short
  description: user-initiated, visible, no persistence, no downloads.

## Releases

Use GitHub Releases with release notes that state, per coin, the registry
status shipped in that version, and link to
`docs/algorithms/verification.md`.
