import { useState } from "react";
import { NumberInput } from "./ui";

const UNITS = [
  { label: "H/s", factor: 1 },
  { label: "kH/s", factor: 1e3 },
  { label: "MH/s", factor: 1e6 },
  { label: "GH/s", factor: 1e9 },
  { label: "TH/s", factor: 1e12 },
  { label: "PH/s", factor: 1e15 },
  { label: "EH/s", factor: 1e18 },
];

export function HashInput(props: { value: number; onChange: (hs: number) => void; defaultUnit?: number }) {
  const [unit, setUnit] = useState(props.defaultUnit ?? 1e3);
  return (
    <div style={{ display: "grid", gridTemplateColumns: "1fr 84px", gap: 6 }}>
      <NumberInput value={props.value ? props.value / unit : 0} onChange={(v) => props.onChange((v ?? 0) * unit)} min={0} />
      <select value={unit} onChange={(e) => setUnit(Number(e.target.value))} aria-label="Unit">
        {UNITS.map((u) => (
          <option key={u.label} value={u.factor}>{u.label}</option>
        ))}
      </select>
    </div>
  );
}

