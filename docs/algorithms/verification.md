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
   Task Manager).
7. **Payout received.** At least one pool payout reaches the configured
   address (proves the address flow end to end).

| Coin | Backend + version | SHA-256 | Hardware | Date | Result | By |
| --- | --- | --- | --- | --- | --- | --- |
| XMR | XMRig — | — | — | — | not yet verified | — |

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
