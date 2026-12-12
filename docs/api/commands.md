# UI ↔ Rust command API

All commands are defined in `apps/windows/src-tauri/src/commands.rs` and
wrapped in `apps/windows/src/api.ts`. Errors are plain strings meant for the user.

| Command | Arguments | Returns | Notes |
| --- | --- | --- | --- |
| `get_overview` | — | `Overview` | Version, settings, cached hardware, status, log path |
| `list_coins` | — | `CoinView[]` | Registry plus status on detected hardware |
| `detect_hardware` | — | `DetectionReport` | Runs detection, records devices |
| `get_settings` | — | `Settings` | |
| `save_settings` | `settings` | `Settings` | Validated; `xmrig_path` only changes through `trust_backend` |
| `list_pools` / `save_pool` / `delete_pool` | — / `input` / `id` | `PoolRecord[]` | URL normalised and validated |
| `list_wallets` / `save_wallet` / `delete_wallet` | — / `input` / `id` | `WalletRecord[]` | Address validated; secrets refused |
| `inspect_backend` | `path` | `BackendInspection` | SHA-256, size, trusted flag |
| `trust_backend` | `path`, `sha256` | `Settings` | Re-hashes; must equal the inspected hash |
| `start_session` | `input {coin, pool_id, wallet_id}` | `StatusView` | Runs every start check |
| `pause_session` / `resume_session` / `stop_session` | — | `StatusView` | Resume re-validates |
| `get_status` | — | `StatusView` | Reads the status kept current by the background monitor |
| `get_system` | — | `SystemView` | Free memory, power, idle time, and what would block a start |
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
