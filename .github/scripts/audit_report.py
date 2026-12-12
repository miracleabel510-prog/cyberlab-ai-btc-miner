"""Report `cargo audit --json` and `npm audit --json` results as GitHub
annotations. Exits 1 if a vulnerability is found; unmaintained or
unsound crates are reported as warnings.

Usage: python .github/scripts/audit_report.py cargo cargo-audit.json
       python .github/scripts/audit_report.py npm npm-audit.json
"""
import json
import sys


def cargo(report: dict) -> int:
    vulns = report.get("vulnerabilities", {}).get("list", [])
    for v in vulns[:20]:
        a = v.get("advisory", {})
        p = v.get("package", {})
        patched = ", ".join(v.get("versions", {}).get("patched", [])) or "none"
        print(f"::error title={a.get('id')} {p.get('name')} {p.get('version')}::{a.get('title')} (patched: {patched}) {a.get('url') or ''}")
    warnings = report.get("warnings", {}) or {}
    shown = 0
    for kind, items in warnings.items():
        for w in items or []:
            if shown >= 15:
                break
            a = w.get("advisory") or {}
            p = w.get("package", {})
            print(f"::warning title={kind} {p.get('name')} {p.get('version')}::{a.get('id', '')} {a.get('title', '')}")
            shown += 1
    print(f"::notice title=cargo audit::{len(vulns)} vulnerabilit{'y' if len(vulns) == 1 else 'ies'}, {sum(len(v or []) for v in warnings.values())} warning(s)")
    return 1 if vulns else 0


def npm(report: dict) -> int:
    vulns = report.get("vulnerabilities", {})
    bad = 0
    for name, v in list(vulns.items())[:20]:
        sev = v.get("severity", "")
        level = "error" if sev in ("high", "critical") else "warning"
        bad += level == "error"
        via = ", ".join(x.get("title", "") if isinstance(x, dict) else str(x) for x in v.get("via", []))[:300]
        print(f"::{level} title=npm {sev} {name}::{via}")
    total = report.get("metadata", {}).get("vulnerabilities", {})
    print(f"::notice title=npm audit::{json.dumps(total)}")
    return 1 if bad else 0


if __name__ == "__main__":
    kind, path = sys.argv[1], sys.argv[2]
    try:
        data = json.load(open(path, encoding="utf-8"))
    except (OSError, ValueError) as e:
        print(f"::error::could not read {path}: {e}")
        sys.exit(1)
    sys.exit(cargo(data) if kind == "cargo" else npm(data))
