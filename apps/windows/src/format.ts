import type { SessionState, SupportStatus } from "./api";

const PREFIXES = ["", "k", "M", "G", "T", "P", "E"];

export function formatRate(value: number | null | undefined, unit = "H/s"): string {
  if (value == null || !Number.isFinite(value) || value < 0) return `— ${unit}`;
  let v = value;
  let i = 0;
  while (v >= 1000 && i < PREFIXES.length - 1) {
    v /= 1000;
    i += 1;
  }
  return `${v.toFixed(2)} ${PREFIXES[i]}${unit}`;
}

export function formatMoney(value: number | null | undefined, currency: string): string {
  if (value == null || !Number.isFinite(value)) return "—";
  const digits = Math.abs(value) < 1 ? 4 : 2;
  try {
    return new Intl.NumberFormat(undefined, {
      style: "currency",
      currency,
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(value);
  } catch {
    return `${value.toFixed(digits)} ${currency}`;
  }
}

export function formatNumber(value: number | null | undefined, digits = 6): string {
  if (value == null || !Number.isFinite(value)) return "—";
  if (value !== 0 && Math.abs(value) < 10 ** -digits) return value.toExponential(2);
  return value.toLocaleString(undefined, { maximumFractionDigits: digits });
}

export function formatMb(mb: number | null | undefined): string {
  if (mb == null) return "—";
  return mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${mb} MB`;
}

export function formatDuration(secs: number | null | undefined): string {
  if (secs == null) return "—";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function formatTime(unix: number | null | undefined): string {
  if (!unix) return "—";
  return new Date(unix * 1000).toLocaleString();
}

export const STATUS_TEXT: Record<SupportStatus, string> = {
  supported_tested: "Supported and tested",
  supported_experimental: "Experimental",
  hardware_incompatible: "Hardware incompatible",
  not_yet_implemented: "Not yet implemented",
};

export const STATUS_TONE: Record<SupportStatus, "good" | "warn" | "muted" | "bad"> = {
  supported_tested: "good",
  supported_experimental: "warn",
  hardware_incompatible: "bad",
  not_yet_implemented: "muted",
};

export function stateTone(s: SessionState): "good" | "warn" | "muted" | "bad" {
  switch (s.state) {
    case "mining":
      return "good";
    case "failed":
      return "bad";
    case "stopped":
      return "muted";
    default:
      return "warn";
  }
}

export function stateCoin(s: SessionState): string | null {
  switch (s.state) {
    case "start_requested":
    case "mining":
    case "paused":
      return s.coin;
    case "switching":
      return `${s.from} → ${s.to}`;
    default:
      return null;
  }
}
