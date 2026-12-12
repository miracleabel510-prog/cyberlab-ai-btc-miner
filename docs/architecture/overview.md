# Architecture

```text
┌────────────────────────────── Windows desktop app (Tauri 2) ──────────────────────────────┐
│ React + TypeScript UI ──invoke──► commands.rs ──► Controller ──► session-manager (state)   │
│                                        │              │                                    │
│                                        ▼              ├──► mining-orchestrator ──► XMRig   │
│                                      db.rs (SQLite)   │        (hash-pinned, supervised)   │
│                                                       ├──► performance-monitor ◄── 127.0.0.1│
│                                                       ├──► pool-manager / wallet-manager   │
│                                                       └──► algorithm-registry              │
│  smart-mining ◄── profitability-engine ◄── market snapshots (manual now, feeds in Phase 5)  │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Plan modules and where they live

| Plan module | Implementation |
| --- | --- |
| Desktop Shell | `apps/windows/src-tauri` (`main.rs`, window-close and exit hooks) |
| Mining Engine / Orchestrator | `crates/mining-orchestrator`, driven by `controller.rs` |
| Algorithm Registry | `crates/algorithm-registry` |
| Coin Manager | Merged into `algorithm-registry`: coin profiles depend on algorithm facts, and one registry keeps status consistent |
| Hardware Manager | `crates/hardware-manager` (this computer) and `crates/asic-manager` (network ASICs) |
| Pool Manager | `crates/pool-manager` |
| Smart Mining | `crates/smart-mining` |
| Profitability engine | `crates/profitability-engine` |
| Wallet Manager | `crates/wallet-manager` |
| Performance Monitor | `crates/performance-monitor` + `xmrig_api.rs` |
| Session Manager | `crates/session-manager` |
| Reporting | SQL in `db.rs` (`list_sessions`, metrics, shares) and the History page |
| Security Manager | `crates/security-manager`, plus hash pinning in the orchestrator |
| (shared) | `crates/hashes`: SHA-256 and Keccak-256 used by the orchestrator and wallet manager |

The plan's top-level `algorithms/`, `hardware/` and `protocols/` folders are
not created yet. Hashing is delegated to external backends, so there is no
kernel code to put there. ASIC support lives in `crates/asic-manager`, because
ASICs are reached over the cgminer API rather than device drivers. GPU backend
adapters (Phase 3) and a native Stratum client (needed for Stratum V2 and for
detecting in-flight shares) will add those folders when they have content.

## ASICs

ASICs run their own firmware and connect to their pools themselves, so the
app manages them rather than mining on them. `asic-manager` speaks the
cgminer RPC API: one JSON request per TCP connection, with a NUL-terminated
JSON reply that starts with a `STATUS` section. It sends `summary` (required),
then `version`, `pools`, `stats` and `devs`. Anything other than `summary`
that fails becomes a warning. Hashrate fields are matched by pattern
(`MHS 5s`, `GHS av`, ...) and converted to H/s. Temperatures and fans come
from numeric `temp…`/`fan…` fields in `stats`, or `Temperature` in `devs`.
The JSON reader accepts firmware quirks: a trailing NUL, `}{` with no comma,
trailing commas, and numbers sent as strings. Statuses are read in parallel,
and a sample is stored every 5 minutes per ASIC.

## Session lifecycle

```text
STOPPED ─Start(user)─► START REQUESTED ─validated─► MINING ─Pause─► PAUSED ─Resume─► START REQUESTED
   ▲                         │ failed                 │ worker exited                     
   │                         ▼                        ▼                                    
   └──WorkersStopped── STOPPING ◄──Stop── (any)     FAILED ─Start / Reset─► …
```

* A `StartRequest` can only be built with `StartRequest::by_user`, called only
  from the Start command.
* Validation checks hardware and integration status, pool (exists, matches the
  coin, valid URL, worker name, not cooling down), payout address (matches the
  coin, checksum), backend (trusted, hash unchanged) and the electricity limit.
  Every failing check is reported at once.
* Resume re-runs every check.
* Stop terminates the worker, waits for the OS to confirm the exit, records
  the outcome, and closes the session row. If the exit can't be confirmed,
  the session is marked failed and the PID is shown.
* On launch, sessions left open by a crash are closed as failed, and the user
  is told the PID, which may still be running.

## Background monitor

A thread started at launch runs every 2 seconds. Each tick it reads the
system (free memory, mains power, idle time), checks the worker and its local
API, records metrics, and applies the resource guards. With auto-stop on, it
also refreshes live market data every 15 minutes and evaluates the running
coin with the Smart Mining policy. The UI only reads the status, so
monitoring continues while the window is hidden.

## Live market data

`market-data` fetches prices for every coin in one CoinGecko call, then
network data per coin from its own source. Block rewards come from emission
schedules (Monero's 0.6 XMR tail emission; Bitcoin and Litecoin halvings) and
leave out fees, so estimates err low. Each new figure is checked against the
previous one by `SnapshotGuard`; an implausible jump keeps the old figure
and reports why. HTTP sits behind a `Fetcher` trait, so parsers and
assembly are tested with canned replies.

## Concurrency

`AppState`'s mutexes are always locked in the same order,
**controller → db → hardware → asic_sampled**, to rule out deadlocks. The
market cache is only locked on its own, and network calls never run while a
lock is held. Commands that may block
(process control, hashing, hardware queries, HTTP to the miner) are `async` so
they run off the UI thread. Mutex poisoning is recovered from, so shutdown
still works after a panic, and dropping a `ManagedWorker` kills its process.

## Data

See `database/migrations/0001_init.sql`. The code registry is synced into the
`coins` and `algorithms` tables on every launch, keeping the user's `enabled`
flag. At most one session can be open (enforced by a unique partial index).
The audit log rejects UPDATE and DELETE (enforced by triggers).
