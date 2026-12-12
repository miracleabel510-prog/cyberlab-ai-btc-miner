import { useEffect, useState } from "react";
import { api, type CoinId, type PoolInput, type PoolRecord, type WalletRecord } from "../api";
import { useAppData } from "../AppData";
import { Banner, Card, Field, NumberInput, PageHead, Pill, errorText } from "../components/ui";
import { formatTime } from "../format";

const emptyPool = (coin: CoinId): PoolInput => ({
  id: null,
  coin,
  label: "",
  url: "",
  worker_name: "rig1",
  priority: 0,
  pool_fee_percent: 1,
  allow_private_host: false,
});

export function PoolsWallets() {
  const { coins } = useAppData();
  const [pools, setPools] = useState<PoolRecord[]>([]);
  const [wallets, setWallets] = useState<WalletRecord[]>([]);
  const [pool, setPool] = useState<PoolInput>(emptyPool("XMR"));
  // The stored password is never shown; this only holds a new one.
  const [password, setPassword] = useState("");
  const [clearPassword, setClearPassword] = useState(false);
  const editingHasPassword = pool.id != null && pools.find((p) => p.id === pool.id)?.has_password;
  const [wallet, setWallet] = useState<{ coin: CoinId; label: string; address: string }>({ coin: "XMR", label: "", address: "" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void Promise.all([api.pools(), api.wallets()])
      .then(([p, w]) => {
        setPools(p);
        setWallets(w);
      })
      .catch((e) => setError(errorText(e)));
  }, []);

  async function act<T>(fn: () => Promise<T>, then: (v: T) => void) {
    setBusy(true);
    setError(null);
    try {
      then(await fn());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const coinOptions = coins.map((c) => (
    <option key={c.coin} value={c.coin}>{c.coin} · {c.name}</option>
  ));

  return (
    <>
      <PageHead
        title="Pools & payouts"
        intro="Where to mine and where earnings go. Pool addresses are validated strictly, and payout addresses are checked against the coin's format and checksum. Only public payout addresses are accepted: never enter a seed phrase or private key."
      />
      {error && <Banner kind="bad" onClose={() => setError(null)}>{error}</Banner>}

      <div className="grid grid-2">
        <Card title="Mining pools" sub="Lower priority numbers are tried first.">
          <div className="list">
            {pools.length === 0 && <p className="empty">No pools yet.</p>}
            {pools.map((p) => (
              <div className="list-item" key={p.id}>
                <div>
                  <div className="title">
                    {p.label} <span className="muted">· {p.coin}</span>{" "}
                    {p.cooldown_until && p.cooldown_until * 1000 > Date.now() && (
                      <Pill tone="warn">cooling down until {formatTime(p.cooldown_until)}</Pill>
                    )}
                  </div>
                  <div className="meta mono">{p.url}</div>
                  <div className="meta">
                    worker {p.worker_name} · fee {p.pool_fee_percent}% · priority {p.priority}
                    {p.has_password ? " · password stored encrypted" : ""}
                  </div>
                </div>
                <div className="actions">
                  <button
                    className="btn small"
                    onClick={() => {
                      setPool({ ...p });
                      setPassword("");
                      setClearPassword(false);
                    }}
                  >
                    Edit
                  </button>
                  <button className="btn small danger" disabled={busy} onClick={() => void act(() => api.deletePool(p.id), setPools)}>
                    Delete
                  </button>
                </div>
              </div>
            ))}
          </div>

          <h3>{pool.id ? "Edit pool" : "Add a pool"}</h3>
          <div className="form-row">
            <Field label="Coin">
              <select value={pool.coin} onChange={(e) => setPool({ ...pool, coin: e.target.value as CoinId })}>{coinOptions}</select>
            </Field>
            <Field label="Name">
              <input value={pool.label} maxLength={60} placeholder="My XMR pool" onChange={(e) => setPool({ ...pool, label: e.target.value })} />
            </Field>
          </div>
          <Field label="Pool address" help="stratum+tcp://host:port or stratum+ssl://host:port, as listed by your pool">
            <input className="mono" value={pool.url} placeholder="stratum+ssl://pool.example.com:443" onChange={(e) => setPool({ ...pool, url: e.target.value })} />
          </Field>
          <div className="form-row">
            <Field label="Worker name">
              <input value={pool.worker_name} maxLength={32} onChange={(e) => setPool({ ...pool, worker_name: e.target.value })} />
            </Field>
            <Field label="Pool fee (%)">
              <NumberInput value={pool.pool_fee_percent} min={0} max={99} onChange={(v) => setPool({ ...pool, pool_fee_percent: v ?? 0 })} />
            </Field>
            <Field label="Priority">
              <NumberInput value={pool.priority} step={1} onChange={(v) => setPool({ ...pool, priority: Math.round(v ?? 0) })} />
            </Field>
          </div>
          <Field
            label="Pool password (optional)"
            help={
              editingHasPassword
                ? "A password is stored, encrypted with Windows for your account only. Type a new one to replace it."
                : "Most pools don't need one. Stored encrypted with Windows (DPAPI) for your account only, never shown again."
            }
          >
            <input
              type="password"
              autoComplete="off"
              value={password}
              maxLength={128}
              disabled={clearPassword}
              placeholder={editingHasPassword ? "•••••• (unchanged)" : ""}
              onChange={(e) => setPassword(e.target.value)}
            />
          </Field>
          {editingHasPassword && (
            <label className="check">
              <input type="checkbox" checked={clearPassword} onChange={(e) => setClearPassword(e.target.checked)} />
              <span>Remove the stored password</span>
            </label>
          )}
          <label className="check">
            <input type="checkbox" checked={pool.allow_private_host} onChange={(e) => setPool({ ...pool, allow_private_host: e.target.checked })} />
            <span>
              Allow a local or private-network address
              <span className="help">Only for a mining proxy you run yourself.</span>
            </span>
          </label>
          <div className="actions">
            <button
              className="btn primary"
              disabled={busy || !pool.label.trim() || !pool.url.trim()}
              onClick={() =>
                void act(
                  () => api.savePool({ ...pool, password: clearPassword ? "" : password ? password : undefined }),
                  (p) => {
                    setPools(p);
                    setPool(emptyPool(pool.coin));
                    setPassword("");
                    setClearPassword(false);
                  },
                )
              }
            >
              {pool.id ? "Save changes" : "Add pool"}
            </button>
            {pool.id && (
              <button
                className="btn ghost"
                onClick={() => {
                  setPool(emptyPool(pool.coin));
                  setPassword("");
                  setClearPassword(false);
                }}
              >
                Cancel
              </button>
            )}
          </div>
        </Card>

        <Card title="Payout addresses" sub="Public receiving addresses only.">
          <Banner kind="warn">
            Never enter a seed phrase or private key. Mining needs only a public address, and the app refuses anything that
            looks like a secret.
          </Banner>
          <div className="list">
            {wallets.length === 0 && <p className="empty">No payout addresses yet.</p>}
            {wallets.map((w) => (
              <div className="list-item" key={w.id}>
                <div>
                  <div className="title">{w.label} <span className="muted">· {w.coin}</span></div>
                  <div className="meta mono">{w.address}</div>
                  <div className="meta">{w.address_kind}</div>
                </div>
                <button className="btn small danger" disabled={busy} onClick={() => void act(() => api.deleteWallet(w.id), setWallets)}>
                  Delete
                </button>
              </div>
            ))}
          </div>

          <h3>Add an address</h3>
          <div className="form-row">
            <Field label="Coin">
              <select value={wallet.coin} onChange={(e) => setWallet({ ...wallet, coin: e.target.value as CoinId })}>{coinOptions}</select>
            </Field>
            <Field label="Name">
              <input value={wallet.label} maxLength={60} placeholder="Main payout" onChange={(e) => setWallet({ ...wallet, label: e.target.value })} />
            </Field>
          </div>
          <Field label="Address" help="Monero, Bitcoin, Litecoin and Dogecoin addresses are fully verified, checksum included. Other coins are accepted once their integration lands.">
            <input className="mono" value={wallet.address} autoComplete="off" spellCheck={false} onChange={(e) => setWallet({ ...wallet, address: e.target.value })} />
          </Field>
          <div className="actions">
            <button
              className="btn primary"
              disabled={busy || !wallet.label.trim() || !wallet.address.trim()}
              onClick={() => void act(() => api.saveWallet(wallet), (w) => { setWallets(w); setWallet({ ...wallet, label: "", address: "" }); })}
            >
              Add address
            </button>
          </div>
        </Card>
      </div>
    </>
  );
}
