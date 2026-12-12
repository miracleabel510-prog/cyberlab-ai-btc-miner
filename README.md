# CyberLab AI BTC Miner

A Windows desktop app for managing cryptocurrency mining with explicit user
control. It has manual mining, a profitability engine for Smart Mining, and a
registry that only claims the support it actually has.

> **Status: Phases 1, 2, 5 and the CPU half of 4.** The app mines **Monero
> (XMR) on the CPU through XMRig**, **monitors ASICs** on your local network
> through the cgminer API, protects laptops (memory, battery, idle-only
> mining) and fetches **live prices and network data** for Smart Mining.
> Mining and ASIC support stay *experimental* until verified end to end on
> reference hardware. Every coin is listed with its true status.

## What it does today

| Area | Phase 1 |
| --- | --- |
| Session control | Start, pause, resume, stop. Strict state machine; mining starts only when you press Start and stops when the app closes. |
| Mining | XMR on CPU via XMRig, run as a visible, supervised process with a CPU-share limit and priority. |
| Backends | You point the app at an XMRig you downloaded; it hashes the file, you confirm, and it refuses to run the file if it later changes. Nothing is ever downloaded. |
| Pools | Strict Stratum URL validation, worker names, priorities, cooldown after failures. |
| Payouts | Full validation with checksums: Monero, Bitcoin (legacy, P2SH, SegWit, Taproot), Litecoin, Dogecoin. Seed phrases and private keys are refused. |
| Hardware | CPU and GPU detection with Windows tools and `nvidia-smi`. |
| ASICs | Add miners by local IP (or find them with an opt-in scan of one private /24). Live hashrate, shares, hardware errors, temperatures, fans and pools over the cgminer API on port 4028; switch pools where the firmware allows. |
| Smart Mining | Net-profit engine, ranking and switching policy (thresholds, minimum interval, cooldowns, no switch mid-share, manual override, electricity cap). Live data: prices from CoinGecko, network figures from xmrchain.net (XMR), mempool.space (BTC) and litecoinspace.org (LTC). Optional auto-stop when the coin being mined loses money; it never starts or switches mining by itself. |
| Laptop guards | Won't start without enough free memory for XMRig (fast or light RandomX mode); pauses on battery and continues on mains; optional idle-only mining. Guard pauses resume automatically, but only inside a session you started. |
| Records | SQLite: sessions, shares, hashrate, profitability snapshots, append-only audit log. |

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

To mine:

1. Download XMRig from its official releases at github.com/xmrig/xmrig and check
   the published SHA-256.
2. In **Settings**, enter the full path to `xmrig.exe`, press **Inspect**,
   compare the hash, and press **Trust this file**. Turn on **Allow
   experimental integrations**.
3. In **Pools & payouts**, add a Monero pool and your public Monero address.
4. On the **Dashboard**, press **Start mining**.

Use a clean XMRig folder, without a `config.json`, so that only the app's
settings apply.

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

Or run `scripts\check.ps1`. CI runs the same checks on every push.

## Repository layout

```text
apps/windows/              Tauri 2 desktop app
  src/                     React + TypeScript UI (dashboard, coin-manager, hardware-manager,
                           smart-mining, settings, pages)
  src-tauri/               Rust shell: commands, controller, database, logging
crates/
  mining-core/             Shared types: coins, algorithms, compute classes
  hashes/                  SHA-256 and Keccak-256, tested against published vectors
  json-lite/               Forgiving JSON reader shared by the ASIC and market-data clients
  algorithm-registry/      Algorithm and coin registry with support status (also the coin manager)
  session-manager/         Session state machine and start checks
  profitability-engine/    Net-profit estimates, freshness, confidence, break-even
  smart-mining/            Ranking, switching policy, snapshot plausibility guard
  pool-manager/            Stratum endpoint validation, worker names, failover, cooldowns
  wallet-manager/          Payout addresses: Monero, Bitcoin, Litecoin, Dogecoin; secret refusal
  hardware-manager/        CPU/GPU discovery with timeouts
  mining-orchestrator/     Backend hash pinning (SHA-256), XMRig command line, process supervision
  performance-monitor/     Loopback-only stats client, resource limits, rolling averages
  security-manager/        Audit events, session tokens, log redaction
  asic-manager/            cgminer API client, status parsing, local scan
  market-data/             Live prices and network data from free, keyless sources
database/migrations/       SQLite schema
tests/database/            Schema tests
docs/                      Architecture, security, algorithms, deployment, command API
```

How these map to the original plan's modules is in
[docs/architecture/overview.md](docs/architecture/overview.md).

## Safety principles

* Mining never starts on its own: not at boot, not at launch. A crashed session
  is reported on the next launch, never resumed.
* Closing the window runs the same stop procedure as the Stop button, and
  confirms the miner process has exited.
* Miners are ordinary visible processes with their own console window.
* No executable downloads. Backends are hash-pinned.
* Only public payout addresses. Seed phrases and private keys are refused.
* Every session and every capability change is in an append-only audit log.

Details and known gaps are in [docs/security.md](docs/security.md).

## Before you publish

* **Licence.** Choose one before publishing. XMRig is GPL-3.0; this app runs it
  as a separate program and does not link it.
* **Antivirus.** Windows Defender and most antivirus products flag miner
  programs as potentially unwanted software, even in signed installers. See
  [docs/deployment/windows.md](docs/deployment/windows.md).
* **Desktop shell build.** The Rust core crates are tested. The Tauri shell was
  written against the Tauri 2 and rusqlite APIs and type-checked, but its first
  real compile happens on your machine or in CI.

## Roadmap

| Phase | Scope | State |
| --- | --- | --- |
| 1 Foundation | Desktop shell, Rust workspace, SQLite, logging, session manager, dashboard | Done |
| 2 Bitcoin | ASIC discovery (with consent), monitoring and pool switching; BTC/LTC/DOGE address validation | **Done (experimental)** |
| 3 Multi-coin | GPU backends for KAWPOW, Etchash, Autolykos; per-coin verification | Planned |
| 4 Hardware | CPU/laptop guards (memory, battery, idle); GPU telemetry with temperature and power limits | **CPU part done**; GPU part with Phase 3 |
| 5 Smart Mining | Live market data; auto-stop when unprofitable; switching between coins | **Done** (switching waits for a second runnable coin) |
| 6 Security & testing | Windows Job Object for workers, DPAPI for stored secrets, dependency audits | Partly done |
| 7 Distribution | Signed installer, documentation, GitHub release | Planned |
