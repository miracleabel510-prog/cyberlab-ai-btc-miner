# Changelog

All notable changes. Versions follow [Semantic Versioning](https://semver.org/).
Each release states the registry status it ships, per coin.

## [0.2.0] - 2026-12-13

All seven phases of the plan are built. Every mining integration is
**experimental** until verified on reference hardware
(docs/algorithms/verification.md).

### Phase 3: GPU mining
- Ravencoin (KAWPOW), Ethereum Classic (Etchash) and Ergo (Autolykos v2) on
  NVIDIA cards through T-Rex and on AMD cards through TeamRedMiner. The
  backend is chosen from the detected hardware; developer fees are shown and
  counted in estimates.
- Payout address validation for Ravencoin (burn addresses refused), Ethereum
  Classic (EIP-55 checksum; unchecksummed addresses flagged), Zcash
  transparent addresses and Ergo (BLAKE2b-256 checksum). Every listed coin is
  now validated.
- Integrated graphics (Intel, small AMD/NVIDIA cards under 4 GB) are marked as
  unable to mine instead of being offered GPU coins.

### Phase 4: hardware telemetry and limits
- Per-GPU hashrate, temperature, power and fan readings from the miner's API,
  with `nvidia-smi` filling gaps.
- Temperature and total power limits stop a session after three readings in
  a row; the temperature limit is also passed to the miner.
- Temperatures and power are recorded with each metrics sample.

### Phase 5: Smart Mining
- Live network data for Ravencoin (Blockbook), Ethereum Classic (Blockscout)
  and Ergo (Ergo explorer), with the RVN halving and ETC ECIP-1017 schedules.
- Smart sessions: pick coins, and the app starts the most profitable one and
  switches when another is better by your threshold, no sooner than your
  minimum interval. Every switch is audited; nothing starts on its own.
- Measured hashrates (30-day average) replace typed estimates once available.

### Phase 6: security
- Miners run inside a Windows Job Object with kill-on-close: they cannot
  outlive the app, even after a crash.
- The miner file is hashed through a write-denying handle held until the
  process has started.
- Optional pool passwords, encrypted with Windows DPAPI.
- CI: RustSec and npm audits, SPDX SBOM, live checks of every data source,
  Windows-only tests, failures annotated on the run page.

### Phase 7: distribution
- Tag-triggered release workflow: tests, installers (.exe, .msi), optional
  code signing from repository secrets, SHA256SUMS.txt, SBOM and lock files,
  published as a draft for review.
- Notify-only update check (off by default): never downloads anything.
- User guide (docs/user-guide.md) and this changelog.

### Registry status in this release
| Coin | Status |
| --- | --- |
| XMR | Supported, experimental (CPU, XMRig) |
| RVN, ETC, ERG | Supported, experimental (GPU, T-Rex or TeamRedMiner) |
| BTC, LTC, DOGE, ZEC | ASIC only: monitoring on the ASICs page; not mined by the app |

## [0.1.0] - 2026-12-11

### Phase 1: foundation
- Tauri 2 desktop shell, Rust workspace, SQLite with migrations, logging,
  session state machine, dashboard. Monero on the CPU through XMRig.

### Phase 2: Bitcoin and ASICs
- ASIC discovery (opt-in /24 scan), monitoring and pool switching over the
  cgminer API. Bitcoin, Litecoin and Dogecoin address validation.

### Phase 4 (CPU part) and Phase 5 (first part)
- Laptop guards: free memory, battery, idle-only mining.
- Live prices and network data for Monero, Bitcoin and Litecoin; auto-stop
  when the coin being mined loses money.
