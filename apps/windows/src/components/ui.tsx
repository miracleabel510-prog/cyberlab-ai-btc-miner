import type { ReactNode } from "react";

export function Card(props: { title?: ReactNode; sub?: ReactNode; actions?: ReactNode; children: ReactNode }) {
  return (
    <section className="card">
      {(props.title || props.actions) && (
        <div className="card-head">
          <div>
            {props.title && <h2>{props.title}</h2>}
            {props.sub && <div className="sub">{props.sub}</div>}
          </div>
          {props.actions && <div className="actions">{props.actions}</div>}
        </div>
      )}
      {props.children}
    </section>
  );
}

export function Pill(props: { tone: "good" | "warn" | "muted" | "bad"; big?: boolean; children: ReactNode }) {
  return <span className={`pill tone-${props.tone}${props.big ? " big" : ""}`}>{props.children}</span>;
}

export function Stat(props: { label: string; value: ReactNode; hint?: ReactNode }) {
  return (
    <div className="stat">
      <span className="label">{props.label}</span>
      <span className="value">{props.value}</span>
      {props.hint && <span className="hint">{props.hint}</span>}
    </div>
  );
}

export function Banner(props: { kind: "info" | "warn" | "bad" | "demo"; children: ReactNode; onClose?: () => void }) {
  return (
    <div className={`banner ${props.kind}`} role={props.kind === "bad" ? "alert" : "status"}>
      <div>{props.children}</div>
      {props.onClose && (
        <button className="btn ghost small" onClick={props.onClose} aria-label="Dismiss">
          Dismiss
        </button>
      )}
    </div>
  );
}

export function PageHead(props: { title: string; intro?: ReactNode; actions?: ReactNode }) {
  return (
    <header className="page-head">
      <div>
        <h1>{props.title}</h1>
        {props.intro && <p>{props.intro}</p>}
      </div>
      {props.actions && <div className="actions">{props.actions}</div>}
    </header>
  );
}

export function Field(props: { label: string; help?: ReactNode; children: ReactNode }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      {props.children}
      {props.help && <span className="help">{props.help}</span>}
    </label>
  );
}

export function NumberInput(props: {
  value: number | null;
  onChange: (v: number | null) => void;
  step?: number;
  min?: number;
  max?: number;
  placeholder?: string;
  allowEmpty?: boolean;
}) {
  return (
    <input
      type="number"
      inputMode="decimal"
      value={props.value ?? ""}
      step={props.step ?? "any"}
      min={props.min}
      max={props.max}
      placeholder={props.placeholder}
      onChange={(e) => {
        const raw = e.target.value;
        if (raw === "") return props.onChange(props.allowEmpty ? null : 0);
        const n = Number(raw);
        if (Number.isFinite(n)) props.onChange(n);
      }}
    />
  );
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
