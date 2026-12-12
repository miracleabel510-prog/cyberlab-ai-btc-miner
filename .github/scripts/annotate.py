"""Turn compiler, test and type-checker failures in CI logs into GitHub
annotations, so they show on the run page without opening the logs.

Usage: python .github/scripts/annotate.py LOG [LOG ...]
"""
import re
import sys

MAX = 40  # GitHub shows at most 50 annotations per job
RUST_ERR = re.compile(r"^(error(?:\[E\d+\])?|warning): (.+)$")
RUST_LOC = re.compile(r"^\s*--> ([^:\s][^:]*):(\d+):(\d+)")
PANIC = re.compile(r"^thread '([^']+)'(?: \(\d+\))? panicked at ([^:]+):(\d+):(\d+):?\s*(.*)$")
TS = re.compile(r"^(.+?\.tsx?)[(:](\d+)[,:](\d+)\)?:? - error (TS\d+): (.+)$|^(.+?\.tsx?)\((\d+),(\d+)\): error (TS\d+): (.+)$")
FAILED_TEST = re.compile(r"^test (\S+) \.\.\. FAILED$")


def esc(s: str) -> str:
    return s.replace("%", "%25").replace("\r", "").replace("\n", "%0A")


def main() -> None:
    out = []
    seen = set()
    for path in sys.argv[1:]:
        try:
            lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
        except OSError:
            continue
        for i, line in enumerate(lines):
            line = re.sub(r"\x1b\[[0-9;]*m", "", line)
            m = RUST_ERR.match(line)
            if m and not m.group(2).startswith(("aborting due to", "could not compile", "test failed")):
                if m.group(1) == "warning" and "generated" in m.group(2):
                    continue
                loc = None
                for nxt in lines[i + 1 : i + 4]:
                    lm = RUST_LOC.match(nxt)
                    if lm:
                        loc = lm.groups()
                        break
                level = "error" if m.group(1).startswith("error") else "warning"
                if loc:
                    key = (loc, m.group(2))
                    if key in seen:
                        continue
                    seen.add(key)
                    out.append(f"::{level} file={loc[0]},line={loc[1]},col={loc[2]}::{esc(m.group(1) + ': ' + m.group(2))}")
                else:
                    out.append(f"::{level}::{esc(line)}")
                continue
            m = PANIC.match(line)
            if m:
                msg = m.group(5) or (lines[i + 1] if i + 1 < len(lines) else "")
                for extra in lines[i + 2 : i + 5]:
                    if extra.startswith("note:") or not extra.strip():
                        break
                    msg += " | " + extra.strip()
                out.append(f"::error file={m.group(2)},line={m.group(3)},col={m.group(4)}::{esc('test ' + m.group(1) + ' panicked: ' + msg[:900])}")
                continue
            m = TS.match(line)
            if m:
                g = [x for x in m.groups() if x is not None]
                out.append(f"::error file=apps/windows/{g[0]},line={g[1]},col={g[2]}::{esc(g[3] + ': ' + g[4])}")
                continue
            m = FAILED_TEST.match(line)
            if m:
                out.append(f"::error::{esc('failed test: ' + m.group(1))}")
    for line in out[:MAX]:
        print(line)
    if not out:
        print("::notice::no compiler or test errors recognised in the logs")


if __name__ == "__main__":
    main()
