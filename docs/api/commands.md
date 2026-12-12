# UI ↔ Rust command API

All commands are defined in `apps/windows/src-tauri/src/commands.rs` and
wrapped in `apps/windows/src/api.ts`. Errors are plain strings meant for the user.

| Command | Arguments | Returns | Notes |
| --- | --- | --- | --- |
| `get_overview` | — | `Overview` | Version, settings, cached hardware, status, log path, last update check |
| `list_coins` | — | `CoinView[]` | Registry plus status on detected hardware, the backend that would run each coin here and its developer fee |
| `detect_hardware` | — | `DetectionReport` | Runs detection, records devices |
| `get_settings` | — | `Settings` | |
| `save_settings` | `settings` | `Settings` | Validated; backend paths only change through `trust_backend` / `forget_backend` |
| `list_pools` / `save_pool` / `delete_pool` | — / `input` / `id` | `PoolRecord[]` | URL normalised and validated. `input.password`: absent keeps the stored one, `""` removes it, anything else is DPAPI-encrypted. Records only say `has_password`. |
| `list_wallets` / `save_wallet` / `delete_wallet` | — / `input` / `id` | `WalletRecord[]` | Address validated; secrets refused |
| `inspect_backend` | `path`, `backend?` (`xmrig`, `trex`, `teamredminer`; default `xmrig`) | `BackendInspection` | SHA-256, size, trusted flag, whether the name looks right |
| `trust_backend` | `path`, `sha256`, `backend?` | `Settings` | Re-hashes; must equal the inspected hash |
| `forget_backend` | `backend` | `Settings` | Clears the path in Settings |
| `start_session` | `input {coin, pool_id, wallet_id}` | `StatusView` | Manual session; runs every start check and picks the backend for the hardware |
| `start_smart_session` | `input {coins: [{coin, pool_id, wallet_id}]}` | `StatusView` | Fetches live data if older than 15 min, plans, starts the best coin; the monitor re-evaluates every 5 min |
| `measured_hashrates` | — | `MeasuredHashrate[]` | 30-day average hashrate per coin from this machine's sessions |
| `pause_session` / `resume_session` / `stop_session` | — | `StatusView` | Resume re-validates |
| `get_status` | — | `StatusView` | Status kept current by the background monitor: state, mode, backend and fee, live stats with per-GPU readings, Smart view |
| `get_system` | — | `SystemView` | Free memory, power, idle time, memory needed by CPU and GPU miners, and what would block a start |
| `fetch_market_data` | `force` | `MarketReport` | Live prices and network data; cached 5 min (1 min with `force`) |
| `dismiss_notice` | — | `StatusView` | |
| `list_sessions` | `limit` | `SessionRecord[]` | |
| `list_audit` | `limit` | `AuditRow[]` | |
| `estimate_profitability` | `inputs: CalcInput[]` | `CalcResult` | Estimates, ranking, decision; saves snapshots |
| `list_asics` | — | `AsicRecord[]` | |
| `add_asic` | `input {label, host, port?, coin?, power_watts?}` | `AsicRecord[]` | Local addresses only; a miner must answer first |
| `remove_asic` | `id` | `AsicRecord[]` | |
| `asic_statuses` | — | `AsicView[]` | Queries all ASICs in parallel; samples every 5 min |
| `scan_network` | `subnet`, `port?` | `FoundMiner[]` | One private /24; audited |
| `switch_asic_pool` | `id`, `pool` | message | Privileged; often refused by stock firmware |
| `check_for_updates` | — | `UpdateInfo` | Asks GitHub for the newest published release; never downloads |
| `open_release_page` | `url` | — | Opens a release page of this repository in the browser; other URLs are refused |
