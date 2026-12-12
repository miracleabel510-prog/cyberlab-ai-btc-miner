# Security

## Guarantees

| Principle | How it is enforced |
| --- | --- |
| No mining without the user | `StartRequest::by_user` is the only way out of `STOPPED`. No autostart entries, no tray persistence. Crashed sessions are reported, never resumed. |
| Always stoppable | Stop is valid in every state and idempotent. Window close and app exit call the same procedure. `ManagedWorker` kills its process on drop; release builds keep `panic = "unwind"` so drop runs. |
| No hidden processes | Workers keep their own console window and appear in Task Manager. Only short system queries (`reg`, `powershell`, `nvidia-smi`) run windowless. |
| No executable downloads | The app has no download code. Backends are user-supplied, SHA-256 pinned, and re-verified before every launch. |
| No unauthorized remote mining | Pool URLs: Stratum schemes only, no credentials, paths or query strings; private and loopback hosts need explicit opt-in per pool. |
| No secrets | Only public payout addresses. Seed phrases, 64-hex private keys and extended private keys are refused before storage. |
| Local API only | Miner statistics are read from `127.0.0.1` with a random 256-bit token per session; the HTTP client cannot connect anywhere else and rejects header injection. |
| Auditable | Append-only `audit_logs` (DB triggers). Logs shorten long identifiers and hide tokens. |
| Minimal webview surface | Tauri capability `core:default` only: no shell, filesystem or process plugins. Strict CSP. |
| ASICs on the local network only | The cgminer API has no authentication, so ASIC addresses must resolve to private IPv4 ranges. A miner is added only after it answers. The network scan covers one private /24, runs only when the user ticks a permission box and presses Scan, and is audited. Pool changes use the API's privileged commands, which stock firmware usually refuses; the app explains this instead of trying other ways in. |
| Outbound requests | The app contacts the internet only for live market data: CoinGecko, xmrchain.net, mempool.space and litecoinspace.org, over HTTPS, at fixed URLs. That happens when you press **Fill with live data**, or every 15 minutes while a session runs with auto-stop turned on. Those services see your IP address. Results are cached, and implausible jumps are rejected. |
| Automatic actions | The background monitor never starts a session. Inside a session you started, it may pause for a resource guard, resume a guard pause when conditions allow (re-running every start check), and stop when auto-stop is on and live data shows a loss. A pause you make yourself is never resumed automatically. |
| Misleading data | The profit engine rejects non-finite values, data from the future and a hashrate larger than the network's. `SnapshotGuard` flags implausible jumps between updates. |

## Known gaps, tracked

1. **Job Object.** If the app is killed hard (Task Manager, power loss),
   `Drop` doesn't run and the miner keeps going. The next launch reports its
   PID. Fix: put workers in a Windows Job Object with
   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` (Phase 6).
2. **Hash-then-spawn race.** The backend is hashed and then started. Someone
   who can write to that folder between the two steps could swap the file. That
   requires write access to the user's files, which already allows arbitrary
   code execution. Fix: open the file with a deny-write share mode across the
   spawn (Phase 6).
3. **DPAPI.** Phase 1 stores no secrets. The first feature that needs one (ASIC
   credentials, Phase 2) must use DPAPI.
4. **Release signing and SBOM.** Configure in CI before distribution: code
   signing certificate, `cargo audit`, `npm audit`, and SBOM generation.
5. **Temperature limits.** The limit tracker is wired in, but CPU temperature
   is not readable without a kernel driver. GPU telemetry arrives in Phase 4.
