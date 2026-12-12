# Integration verification

A coin may move from `SupportedExperimental` to `SupportedTested` in
`crates/algorithm-registry` only after every step below passes on reference
hardware, with the result recorded in the table at the end.

1. **Backend pinned.** Record the backend's version and SHA-256, and where the
   published hash came from.
2. **Start checks.** A session starts only with a valid pool, payout address,
   trusted backend and runnable status. Each check is tried once in its failing
   state, and the session must refuse to start.
3. **Accepted shares.** Mine for at least 60 minutes on a public pool. Shares
   are accepted, the rejected rate is under 2%, and the pool dashboard shows
   the worker under the configured payout address.
4. **Stats.** Hashrate and share counts in the app match the backend's own
   output within 5%.
5. **Stop paths.** Stop, Pause→Resume→Stop, closing the window, and killing
   the backend from Task Manager each end with the expected state, a confirmed
   exit and a closed session row.
6. **Resource limits.** CPU share and priority settings are honoured (check in
   Task Manager). For GPU coins: lower the temperature limit below the card's
   running temperature and confirm the session stops after three readings;
   do the same with the power limit; confirm the per-GPU readings match
   `nvidia-smi` (NVIDIA) or the miner's own output (AMD).
8. **Crash containment (Windows).** End the CyberLab app from Task Manager
   while mining. The miner process must disappear with it (Job Object).
7. **Payout received.** At least one pool payout reaches the configured
   address (proves the address flow end to end).

| Coin | Backend + version | SHA-256 | Hardware | Date | Result | By |
| --- | --- | --- | --- | --- | --- | --- |
| XMR | XMRig — | — | — | — | not yet verified | — |
| RVN | T-Rex — | — | NVIDIA — | — | not yet verified | — |
| RVN | TeamRedMiner — | — | AMD — | — | not yet verified | — |
| ETC | T-Rex — | — | NVIDIA — | — | not yet verified | — |
| ETC | TeamRedMiner — | — | AMD — | — | not yet verified | — |
| ERG | T-Rex — | — | NVIDIA — | — | not yet verified | — |
| ERG | TeamRedMiner — | — | AMD — | — | not yet verified | — |

### GPU backend facts the code relies on

Checked against each backend's documentation; re-check when updating a
backend, and record mismatches here.

| Backend | Fact | Where it is used |
| --- | --- | --- |
| T-Rex | `-a kawpow/etchash/autolykos2 -o -u -p`, `--api-bind-http 127.0.0.1:PORT`, `--api-read-only`, `--no-watchdog`, `--temperature-limit`, `--temperature-start` | `mining-orchestrator/src/gpu.rs` |
| T-Rex | `GET /summary`: `hashrate`, `hashrate_minute`, `hashrate_hour` (H/s), `accepted_count`, `rejected_count`, `uptime`, `gpus[].device_id/name/hashrate/temperature/fan_speed`; power read if present | `performance-monitor/src/miner_stats.rs` |
| TeamRedMiner | `-a kawpow/etchash/autolykos2 -o -u -p`, `--api_listen=127.0.0.1:PORT` (sgminer API), `--temp_limit`, `--temp_resume` | `gpu.rs`, `asic-manager` status reader |
| Both | Pools take `wallet.worker` as the user name | `gpu.rs` |

## Smart switching

1. With two coins picked and live data, Start Smart Mining starts the coin
   the ranking puts first.
2. A switch happens only after the minimum interval and when the gain clears
   the threshold; the History page shows the old session closed as "switched
   to …" and a new session; the audit log has `session_switched`.
3. When every picked coin loses money (raise the electricity price to force
   it), the session stops with an explanation.

## ASIC monitoring

ASIC support is monitoring and pool switching, not mining, so it has its own
checks. Record one row per firmware family.

1. Adding the miner by IP works, and a public IP is refused.
2. Hashrate in the app matches the miner's own web page within 5%.
3. Accepted/rejected shares, hardware errors, temperatures and fans match the
   web page.
4. The pool list matches, and the pool in use is marked.
5. Make primary either works, or shows the access-denied explanation.
6. Unplugging the miner shows it as offline within one refresh.

| Firmware | Model | Date | Result | By |
| --- | --- | --- | --- | --- |
| — | — | — | not yet verified | — |
