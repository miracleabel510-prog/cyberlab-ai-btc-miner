# Security

## Guarantees

| Principle | How it is enforced |
| --- | --- |
| No mining without the user | `StartRequest::by_user` is the only way out of `STOPPED`. No autostart entries, no tray persistence. Crashed sessions are reported, never resumed. |
| Always stoppable | Stop is valid in every state and idempotent. Window close and app exit call the same procedure. `ManagedWorker` kills its process on drop; release builds keep `panic = "unwind"` so drop runs. |
| Miners cannot outlive the app | Every worker is assigned to a Windows Job Object created with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. The app holds the only handle, so a crash, Task Manager kill or power-off of the app ends the miner and anything it started. Stop also calls `TerminateJobObject`. If a worker cannot be placed in a job, it is killed and the start fails. T-Rex runs with `--no-watchdog` so there is a single process. |
| No hidden processes | Workers keep their own console window and appear in Task Manager. Only short system queries (`reg`, `powershell`, `nvidia-smi`) run windowless. |
| No executable downloads | The app has no download code, for miners or for itself. Backends are user-supplied and SHA-256 pinned. At every launch the file is opened with read-only sharing (no writer, rename or delete can open it), hashed through that handle, started, and only then released, so the file checked is the file run. |
| Stored secrets | The only stored secret is an optional pool password, encrypted with Windows DPAPI for the current Windows user with an application-specific entropy value. It is never returned to the UI. A database copied to another account or computer cannot decrypt it; the app then asks for the password again. |
| No unauthorized remote mining | Pool URLs: Stratum schemes only, no credentials, paths or query strings; private and loopback hosts need explicit opt-in per pool. |
| No secrets | Only public payout addresses. Seed phrases, 64-hex private keys and extended private keys are refused before storage. |
| Local API only | Miner statistics are read from `127.0.0.1` only. XMRig's API uses a random 256-bit token per session; T-Rex's API is bound to 127.0.0.1 and read-only; TeamRedMiner's sgminer API is bound to 127.0.0.1. The HTTP client cannot connect anywhere else and rejects header injection. |
| Auditable | Append-only `audit_logs` (DB triggers). Logs shorten long identifiers and hide tokens. |
| Minimal webview surface | Tauri capability `core:default` only: no shell, filesystem or process plugins. Strict CSP. |
| ASICs on the local network only | The cgminer API has no authentication, so ASIC addresses must resolve to private IPv4 ranges. A miner is added only after it answers. The network scan covers one private /24, runs only when the user ticks a permission box and presses Scan, and is audited. Pool changes use the API's privileged commands, which stock firmware usually refuses; the app explains this instead of trying other ways in. |
| Outbound requests | Besides the pools you configure, the app contacts only fixed HTTPS addresses: CoinGecko, xmrchain.net, mempool.space, litecoinspace.org, blockbook.ravencoin.org, etc.blockscout.com and api.ergoplatform.com for live data (when you press **Fill with live data**, when a Smart session starts, and every 15 minutes while a Smart or auto-stop session runs), and api.github.com for the update check (only when you press **Check now**, or at launch if you turned that on). Those services see your IP address. Results are cached, and implausible jumps are rejected. |
| Automatic actions | The background monitor never starts a session. Inside a session you started, it may pause for a resource guard, resume a guard pause when conditions allow (re-running every start check), stop on a temperature or power limit, stop when auto-stop or Smart Mining sees a loss, and, in a Smart session, switch to another coin you picked (a full stop, every start check, a new start; audited as `session_switched`). A pause you make yourself is never resumed automatically. |
| Thermal and power limits | GPU temperature and power come from the miner's own API, with `nvidia-smi` filling gaps. Three readings in a row over the limit stop the session. The limit is also passed to T-Rex and TeamRedMiner, which rest a card at the limit. |
| Updates | Notify-only. The app compares its version with GitHub's newest published release and can open that release's page (only URLs under this repository's releases are accepted). It never downloads or runs an installer. |
| Supply chain | CI audits Rust dependencies against RustSec and UI dependencies with `npm audit`, produces an SPDX SBOM, and the release workflow attaches the SBOM, lock files and `SHA256SUMS.txt` to every draft release. Installers are code-signed when a certificate is configured. |
| Misleading data | The profit engine rejects non-finite values, data from the future and a hashrate larger than the network's. `SnapshotGuard` flags implausible jumps between updates. |

## Known gaps

1. **CPU temperature.** Windows exposes no CPU temperature without a kernel
   driver, so the temperature limit applies to graphics cards only. CPU
   sessions rely on the CPU-share limit, priority and laptop guards.
2. **Job assignment window.** A worker is placed in its Job Object
   immediately after it is created, not before its first instruction. A miner
   that started a child process within those microseconds could leave that
   child outside the job. None of the supported miners does this (T-Rex runs
   with `--no-watchdog`).
3. **Pool password on the command line.** Miners take the pool password as a
   command-line argument, which other programs running as the same user can
   read. Pool passwords are rarely secret ("x" is common); don't reuse an
   important password for a pool.
4. **Unsigned builds.** Until a code-signing certificate is configured, the
   installers are unsigned and SmartScreen warns about them. Users should
   compare the installer's SHA-256 with `SHA256SUMS.txt`.
5. **Closed-source miners.** T-Rex and TeamRedMiner are closed source. The
   app limits what they can do (local API, Job Object, no admin rights
   requested) but cannot audit them.
