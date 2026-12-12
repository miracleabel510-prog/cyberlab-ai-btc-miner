# CyberLab AI BTC Miner

A Windows desktop app for managing cryptocurrency mining with explicit user
control. It has manual mining, a profitability engine for Smart Mining, and a
registry that only claims the support it actually has.

> **Status: all seven phases built (version 0.2.0).** The app mines
> **Monero on the CPU (XMRig)** and **Ravencoin, Ethereum Classic and Ergo on
> NVIDIA or AMD graphics cards (T-Rex, TeamRedMiner)**, runs **Smart Mining**
> that switches between the coins you pick with live data, **monitors ASICs**
> on your local network, enforces GPU temperature and power limits, protects
> laptops, and ships through a signed-if-configured, checksummed release
> pipeline. Every mining integration stays *experimental* until it has mined
> accepted shares on reference hardware; nothing here claims more than that.

## What it does

| Area | What you get |
| --- | --- |
| Session control | Start, pause, resume, stop. Strict state machine; mining starts only when you press Start (or Start Smart Mining) and stops when the app closes. |
| CPU mining | XMR via XMRig, a visible supervised process with a CPU-share limit and priority. |
| GPU mining | RVN (KAWPOW), ETC (Etchash) and ERG (Autolykos v2) via T-Rex on NVIDIA or TeamRedMiner on AMD. The backend is chosen from the detected card. Developer fees (1–2%) are shown before you start and counted in every estimate. Integrated graphics such as Intel HD are recognised as unable to mine. |
| Backends | You point the app at miners you downloaded; it hashes each file, you confirm, and every launch re-checks the hash through a handle that stops the file being changed until the process has started. Nothing is ever downloaded. |
| Supervision | Each miner runs in a Windows Job Object that ends it, and anything it started, if the app closes or crashes. |
| Pools | Strict Stratum URL validation, worker names, priorities, cooldown after failures. Optional pool password, encrypted with Windows DPAPI. |
| Payouts | Checksummed validation for every listed coin: Monero, Bitcoin (legacy, P2SH, SegWit, Taproot), Litecoin, Dogecoin, Ravencoin (burn addresses refused), Ethereum Classic (EIP-55), Zcash transparent addresses, Ergo. Seed phrases and private keys are refused. |
| Hardware | CPU and GPU detection with Windows tools and `nvidia-smi`; live GPU temperature, power and fan readings. |
| Safety limits | Stops a session if the hottest card passes your temperature limit, or all cards pass your power limit, three readings in a row. The limit is also handed to the miner as a second safety net. |
| ASICs | Add miners by local IP (or find them with an opt-in scan of one private /24). Live hashrate, shares, errors, temperatures, fans and pools over the cgminer API; switch pools where the firmware allows. |
| Smart Mining | Live prices (CoinGecko) and network data (xmrchain.net, mempool.space, litecoinspace.org, Ravencoin Blockbook, Blockscout, Ergo explorer). Net-profit ranking after electricity, pool and developer fees. A Smart session starts the best of your coins and switches only when the gain clears your threshold and enough time has passed; every switch is audited. Optional auto-stop for manual sessions. |
| Laptop guards | Won't start without enough free memory; pauses on battery and continues on mains; optional idle-only mining. Guard pauses resume automatically, but only inside a session you started. |
| Updates | Optional, off by default: tells you when a newer release exists and opens its page. It never downloads or installs anything. |
| Records | SQLite: sessions, shares, hashrate, temperatures, power, profitability snapshots, append-only audit log. |

## Quick start (Windows 10/11)

Prerequisites: the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/)
(Microsoft C++ Build Tools and WebView2), Rust stable, and Node.js 20 or newer.

```powershell
cd apps\windows
npm install
npm run tauri dev        # run the app
npm run tauri build      # build the .exe installer (NSIS) and .msi
npm run dev:demo         # UI only, in a browser, against sample data
```

The step-by-step guide for users is [docs/user-guide.md](docs/user-guide.md).
In short:

1. Download the miner for your hardware from its official releases (XMRig for
   the CPU; T-Rex for NVIDIA cards; TeamRedMiner for AMD cards) and check the
   published SHA-256.
2. In **Settings → Mining programs**, enter the full path, press **Inspect**,
   compare the hash, and press **Trust this file**. Turn on **Allow
   experimental integrations**.
3. In **Pools & payouts**, add a pool and your public payout address for each
   coin.
4. Press **Start mining** on the Dashboard, or pick several coins on **Smart
   Mining** and press **Start Smart Mining**.

To monitor an ASIC, open **ASICs** and add it by its local IP address, or
scan your network for it. The app reads it over the cgminer API on port 4028;
the ASIC keeps mining on its own firmware.

## Running the checks

```powershell
cargo test --workspace                          # all Rust tests
cargo clippy --workspace --all-targets
python tests\database\test_schema.py            # schema tests (stdlib only)
cd apps\windows; npm run build                  # TypeScript check + production bundle
```

Or run `scripts\check.ps1`. CI runs the same checks on every push, plus a
dependency audit (RustSec and npm), an SPDX software bill of materials, and a
check of every live data source against the real services.

## Repository layout

```text
apps/windows/              Tauri 2 desktop app
  src/                     React + TypeScript UI (dashboard, coin-manager, hardware-manager,
                           smart-mining, settings, pages)
  src-tauri/               Rust shell: commands, controller, database, logging
crates/
  mining-core/             Shared types: coins, algorithms, compute classes
  hashes/                  SHA-256, Keccak-256 and BLAKE2b-256, tested against published vectors
  json-lite/               Forgiving JSON reader shared by the ASIC and market-data clients
  algorithm-registry/      Algorithm and coin registry with support status (also the coin manager)
  session-manager/         Session state machine and start checks
  profitability-engine/    Net-profit estimates, freshness, confidence, break-even
  smart-mining/            Ranking, switching policy, Smart session planning, snapshot guard
  pool-manager/            Stratum endpoint validation, worker names, failover, cooldowns
  wallet-manager/          Payout addresses for every listed coin; secret refusal
  hardware-manager/        CPU/GPU discovery, laptop readings, NVIDIA telemetry
  mining-orchestrator/     Hash pinning, locked verified launch, Job Objects, XMRig/T-Rex/TeamRedMiner command lines
  performance-monitor/     Loopback-only stats clients (XMRig, T-Rex, TeamRedMiner), limits, guards
  security-manager/        Audit events, session tokens, log redaction, DPAPI
  asic-manager/            cgminer API client, status parsing, local scan
  market-data/             Live prices and network data from free, keyless sources
database/migrations/       SQLite schema
tests/database/            Schema tests
docs/                      User guide, architecture, security, algorithms, deployment, command API
.github/workflows/         CI (tests, audits, SBOM, live data) and the draft-release pipeline
```

How these map to the original plan's modules is in
[docs/architecture/overview.md](docs/architecture/overview.md).

## Safety principles

* Mining never starts on its own: not at boot, not at launch. A crashed session
  is reported on the next launch, never resumed.
* Closing the window runs the same stop procedure as the Stop button, and
  confirms the miner process has exited.
* Miners are ordinary visible processes with their own console window, held
  in a Job Object so they cannot outlive the app.
* No executable downloads, for miners or for the app itself. Backends are
  hash-pinned and checked through a write-denying lock at every launch.
* Smart Mining acts only inside a session you started; it may switch or stop,
  never start.
* Only public payout addresses. Seed phrases and private keys are refused.
* Every session and every capability change is in an append-only audit log.

Details and known gaps are in [docs/security.md](docs/security.md).

## Before you publish

* **Licence.** Choose one before publishing. XMRig is GPL-3.0; T-Rex and
  TeamRedMiner are closed-source freeware. The app runs each as a separate
  program and bundles none of them.
* **Code signing.** Buy a code-signing certificate and add it as the
  `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD` repository secrets;
  the release workflow then signs automatically. See
  [docs/deployment/windows.md](docs/deployment/windows.md).
* **Antivirus.** Windows Defender and most antivirus products flag miner
  programs as potentially unwanted software, even with a signed app.
* **Experimental status.** Each coin moves to "supported and tested" only after
  the procedure in [docs/algorithms/verification.md](docs/algorithms/verification.md)
  passes on real hardware.

## Releases

Push a tag such as `v0.2.0` (matching the version in `tauri.conf.json`,
`package.json`, `Cargo.toml` and a `CHANGELOG.md` section). The release
workflow tests, builds the `.exe` and `.msi` installers, signs them if a
certificate is configured, and creates a **draft** GitHub release with
`SHA256SUMS.txt` and an SPDX SBOM. Review the draft, then publish it.

## Roadmap

| Phase | Scope | State |
| --- | --- | --- |
| 1 Foundation | Desktop shell, Rust workspace, SQLite, logging, session manager, dashboard | Done |
| 2 Bitcoin | ASIC discovery (with consent), monitoring and pool switching; BTC/LTC/DOGE address validation | Done (experimental) |
| 3 Multi-coin | GPU backends for KAWPOW, Etchash and Autolykos v2 (T-Rex, TeamRedMiner); RVN/ETC/ERG/ZEC address validation | Done (experimental) |
| 4 Hardware | CPU/laptop guards; GPU telemetry with temperature and power limits | Done |
| 5 Smart Mining | Live market data for six coins; auto-stop; automatic switching inside a Smart session | Done |
| 6 Security & testing | Job Objects, locked verified launch, DPAPI pool passwords, RustSec/npm audits, SBOM, live-source checks | Done |
| 7 Distribution | Release pipeline (draft release, checksums, SBOM, optional signing), notify-only update check, user guide, changelog | Done; signing needs your certificate |

What remains is outside the code: buying the code-signing certificate, and
verifying each coin on real hardware so its status can move from experimental
to tested.
