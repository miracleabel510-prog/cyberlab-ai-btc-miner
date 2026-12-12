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

Unsigned installers trigger SmartScreen warnings. Signing is wired into
`.github/workflows/release.yml` and switches on by itself when two repository
secrets exist (GitHub → Settings → Secrets and variables → Actions):

| Secret | Value |
| --- | --- |
| `WINDOWS_CERTIFICATE` | The code-signing certificate as a `.pfx`, base64-encoded: `[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))` |
| `WINDOWS_CERTIFICATE_PASSWORD` | The `.pfx` password |

The workflow imports the certificate on the build machine, passes its
thumbprint to Tauri (`bundle.windows.certificateThumbprint`, SHA-256 digest,
DigiCert timestamp), signs the app and both installers, and checks every
signature before uploading. Never sign from a developer machine.

An OV certificate removes "unknown publisher"; SmartScreen reputation still
builds up over downloads. An EV certificate, or Microsoft's Trusted Signing
service, earns reputation immediately. Certificates issued on hardware tokens
cannot be exported to a `.pfx`; for those, replace the import step with the
vendor's cloud-signing tool.

## Antivirus

Miner programs such as XMRig are commonly classified as potentially unwanted
applications (PUA) or "coin miners" by Windows Defender and other antivirus
products, whether or not the wrapper is signed. Expect this and plan for it:

* The installer does **not** bundle XMRig, T-Rex or TeamRedMiner. Users bring
  their own copies, so the installer itself contains no miner.
* The Mining programs section of Settings warns that antivirus may quarantine
  them and says to allow one only for a copy the user downloaded and verified.
* If the app itself is flagged, submit the signed build to Microsoft's
  security intelligence submission portal as a false positive, with a short
  description: user-initiated, visible, no persistence, no downloads.

## Releases

1. Update the version in `Cargo.toml`, `apps/windows/package.json` and
   `apps/windows/src-tauri/tauri.conf.json`, and add a `## [x.y.z]` section to
   `CHANGELOG.md` stating, per coin, the registry status shipped.
2. Tag and push: `git tag v0.2.0 && git push origin v0.2.0`. Without a
   terminal: on GitHub, **Releases → Draft a new release → Choose a tag**,
   type `v0.2.0`, pick **Create new tag on publish**, and publish. The
   workflow then attaches the installers and checksums to that release
   (allow about 20 minutes).
3. The release workflow checks that the tag, the three versions and the
   changelog agree, runs the tests, builds the installers (signed if
   configured), generates an SPDX SBOM, and creates a **draft** release with
   the installers, `SHA256SUMS.txt`, the SBOM and the lock files.
4. Review the draft on GitHub and press **Publish**. Only then can the app's
   update check see it.

## Updates

The app's update check is notify-only and off by default. It reads
`api.github.com/repos/<owner>/<repo>/releases/latest` (published releases
only) and, if that version is newer, offers to open the release page. Users
download and verify the installer themselves; the NSIS per-user installer
upgrades in place and keeps settings and history, which live in the user's
app-data folder.
