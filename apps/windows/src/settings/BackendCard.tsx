import { useState } from "react";
import { api, BACKEND_NAME, type BackendInspection, type BackendKind, type Settings } from "../api";
import { Card, Field, Pill, errorText } from "../components/ui";

const INFO: Record<BackendKind, { file: string; source: string; hardware: string; fee: string; pathKey: keyof Settings }> = {
  xmrig: {
    file: "xmrig.exe",
    source: "github.com/xmrig/xmrig (releases)",
    hardware: "Monero on the processor (CPU)",
    fee: "1% developer donation",
    pathKey: "xmrig_path",
  },
  trex: {
    file: "t-rex.exe",
    source: "github.com/trexminer/T-Rex (releases)",
    hardware: "Ravencoin, Ethereum Classic and Ergo on NVIDIA graphics cards",
    fee: "1% developer fee (2% on Ergo)",
    pathKey: "trex_path",
  },
  teamredminer: {
    file: "teamredminer.exe",
    source: "github.com/todxx/teamredminer (releases)",
    hardware: "Ravencoin, Ethereum Classic and Ergo on AMD graphics cards",
    fee: "2% developer fee (1% on Ethereum Classic)",
    pathKey: "teamredminer_path",
  },
};

/** Inspect a miner executable, show its SHA-256 and trust exactly that file. */
export function BackendCard(props: {
  backend: BackendKind;
  settings: Settings;
  onSettings: (s: Settings) => void;
  usable?: boolean;
}) {
  const info = INFO[props.backend];
  const name = BACKEND_NAME[props.backend];
  const current = props.settings[info.pathKey] as string | null;
  const [path, setPath] = useState(current ?? "");
  const [inspection, setInspection] = useState<BackendInspection | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Card
      title={`${name} executable`}
      sub={`${info.hardware}. Keeps a ${info.fee}. Get it yourself from ${info.source}, check the published SHA-256, then trust it here.`}
      actions={
        current ? <Pill tone="good">trusted</Pill> : props.usable === false ? <Pill tone="muted">no matching hardware</Pill> : <Pill tone="warn">not set</Pill>
      }
    >
      <div className="form-row end" style={{ gridTemplateColumns: "1fr auto" }}>
        <Field label={`Full path to ${info.file}`}>
          <input
            className="mono"
            value={path}
            placeholder={`C:\\Miners\\${info.file}`}
            onChange={(e) => {
              setPath(e.target.value);
              setInspection(null);
            }}
          />
        </Field>
        <button
          className="btn"
          disabled={busy || !path.trim()}
          onClick={() => void run(async () => setInspection(await api.inspectBackend(path, props.backend)))}
        >
          Inspect
        </button>
      </div>
      {error && <p className="tone-bad">{error}</p>}
      {current && !inspection && (
        <p className="muted">
          Trusted now: <span className="mono">{current}</span>{" "}
          <button
            className="btn ghost small"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const s = await api.forgetBackend(props.backend);
                props.onSettings(s);
                setPath("");
              })
            }
          >
            Remove
          </button>
        </p>
      )}
      {inspection && (
        <div className="list-item" style={{ alignItems: "flex-start" }}>
          <div style={{ display: "grid", gap: 6 }}>
            <div className="title">
              {inspection.file_name} <span className="muted">· {(inspection.size_bytes / 1_048_576).toFixed(1)} MB</span>{" "}
              {inspection.trusted ? <Pill tone="good">trusted</Pill> : <Pill tone="warn">not trusted yet</Pill>}
            </div>
            <div>
              <span className="faint">SHA-256 </span>
              <span className="hash">{inspection.sha256}</span>
            </div>
            {!inspection.looks_like_expected && (
              <span className="tone-warn">This file is not named like {name}. Make sure it is the program you expect.</span>
            )}
            <span className="faint">Compare this hash with the one published for your download before trusting it.</span>
          </div>
          {!inspection.trusted && (
            <button
              className="btn primary"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  const s = await api.trustBackend(inspection.path, inspection.sha256, props.backend);
                  props.onSettings(s);
                  setInspection({ ...inspection, trusted: true });
                })
              }
            >
              Trust this file
            </button>
          )}
        </div>
      )}
    </Card>
  );
}
