"""Schema tests for database/migrations. Standard library only.

Run:  python tests/database/test_schema.py
"""

import pathlib
import sqlite3
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
MIGRATIONS = sorted((ROOT / "database" / "migrations").glob("*.sql"))


def fresh_db() -> sqlite3.Connection:
    db = sqlite3.connect(":memory:")
    db.execute("PRAGMA foreign_keys = ON")
    for path in MIGRATIONS:
        db.executescript(path.read_text(encoding="utf-8"))
    db.execute("INSERT INTO algorithms (id, name, hashrate_unit) VALUES ('randomx', 'RandomX', 'H/s')")
    db.execute(
        "INSERT INTO coins (ticker, name, algorithm_id, target_block_time_secs, integration_status, synced_at)"
        " VALUES ('XMR', 'Monero', 'randomx', 120, 'supported_experimental', 0)"
    )
    return db


def open_session(db: sqlite3.Connection, started_at: int = 100) -> int:
    cur = db.execute(
        "INSERT INTO mining_sessions (coin, mode, pool_url, backend, backend_sha256, started_at)"
        " VALUES ('XMR', 'manual', 'stratum+tcp://pool.example.com:3333', 'xmrig', ?, ?)",
        ("a" * 64, started_at),
    )
    return cur.lastrowid


class SchemaTests(unittest.TestCase):
    def test_all_planned_tables_exist(self):
        db = fresh_db()
        tables = {r[0] for r in db.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}
        expected = {
            "coins", "algorithms", "hardware_devices", "mining_pools", "wallet_profiles",
            "mining_sessions", "share_records", "performance_metrics",
            "profitability_snapshots", "audit_logs", "app_settings", "backend_binaries",
            "asic_devices", "asic_samples",
        }
        self.assertTrue(expected <= tables, expected - tables)

    def test_foreign_keys_are_enforced(self):
        db = fresh_db()
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(
                "INSERT INTO wallet_profiles (coin, label, address, address_kind, created_at)"
                " VALUES ('NOPE', 'x', 'y', 'z', 0)"
            )

    def test_only_one_open_session(self):
        db = fresh_db()
        first = open_session(db)
        with self.assertRaises(sqlite3.IntegrityError):
            open_session(db)
        db.execute(
            "UPDATE mining_sessions SET ended_at = 200, end_state = 'stopped', end_reason = 'user' WHERE id = ?",
            (first,),
        )
        open_session(db, 300)  # allowed once the first is closed

    def test_session_end_must_be_consistent(self):
        db = fresh_db()
        sid = open_session(db, 100)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute("UPDATE mining_sessions SET ended_at = 50, end_state = 'stopped' WHERE id = ?", (sid,))
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute("UPDATE mining_sessions SET ended_at = 150 WHERE id = ?", (sid,))

    def test_audit_log_is_append_only(self):
        db = fresh_db()
        db.execute("INSERT INTO audit_logs (at, actor, action, detail) VALUES (1, 'user', 'session_started', '')")
        with self.assertRaises(sqlite3.DatabaseError):
            db.execute("UPDATE audit_logs SET detail = 'tampered'")
        with self.assertRaises(sqlite3.DatabaseError):
            db.execute("DELETE FROM audit_logs")
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute("INSERT INTO audit_logs (at, actor, action) VALUES (1, 'attacker', 'x')")

    def test_metrics_cascade_with_their_session(self):
        db = fresh_db()
        sid = open_session(db)
        db.execute("INSERT INTO performance_metrics (session_id, recorded_at, hashrate_60s) VALUES (?, 1, 5000.0)", (sid,))
        db.execute("INSERT INTO share_records (session_id, recorded_at, accepted_total, rejected_total) VALUES (?, 1, 3, 0)", (sid,))
        db.execute("DELETE FROM mining_sessions WHERE id = ?", (sid,))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM performance_metrics").fetchone()[0], 0)
        self.assertEqual(db.execute("SELECT COUNT(*) FROM share_records").fetchone()[0], 0)

    def test_deleting_a_pool_keeps_session_history(self):
        db = fresh_db()
        pool = db.execute(
            "INSERT INTO mining_pools (coin, label, url, worker_name, created_at, updated_at)"
            " VALUES ('XMR', 'p', 'stratum+tcp://pool.example.com:3333', 'rig1', 0, 0)"
        ).lastrowid
        sid = open_session(db)
        db.execute("UPDATE mining_sessions SET pool_id = ? WHERE id = ?", (pool, sid))
        db.execute("DELETE FROM mining_pools WHERE id = ?", (pool,))
        row = db.execute("SELECT pool_id, pool_url FROM mining_sessions WHERE id = ?", (sid,)).fetchone()
        self.assertEqual(row, (None, "stratum+tcp://pool.example.com:3333"))

    def test_check_constraints(self):
        db = fresh_db()
        bad = [
            "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES ('xmrig', 'p', 'short', 1, 0)",
            "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES ('curl', 'p', '" + "a" * 64 + "', 1, 0)",
            "INSERT INTO mining_pools (coin, label, url, worker_name, pool_fee_percent, created_at, updated_at) VALUES ('XMR', 'p', 'u', 'w', 100, 0, 0)",
            "INSERT INTO hardware_devices (device_key, compute_class, vendor, name, first_seen_at, last_seen_at) VALUES ('x', 'fpga', 'v', 'n', 0, 0)",
        ]
        for sql in bad:
            with self.assertRaises(sqlite3.IntegrityError, msg=sql):
                db.execute(sql)

    def test_asic_devices(self):
        db = fresh_db()
        add = "INSERT INTO asic_devices (label, host, port, added_at) VALUES ('s9', '192.168.1.50', ?, 0)"
        asic = db.execute(add, (4028,)).lastrowid
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(add, (4028,))  # same host and port twice
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute("INSERT INTO asic_devices (label, host, port, added_at) VALUES ('x', 'h', 70000, 0)")
        db.execute("INSERT INTO asic_samples (asic_id, recorded_at, hashrate) VALUES (?, 1, 1.3e13)", (asic,))
        db.execute("DELETE FROM asic_devices WHERE id = ?", (asic,))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM asic_samples").fetchone()[0], 0)

    def test_gpu_backends_and_pool_passwords(self):
        db = fresh_db()
        sha = "b" * 64
        for backend in ("xmrig", "trex", "teamredminer"):
            db.execute(
                "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES (?, 'p', ?, 1, 0)",
                (backend, sha),
            )
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(
                "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES ('lolminer', 'q', ?, 1, 0)",
                (sha,),
            )
        pool = db.execute(
            "INSERT INTO mining_pools (coin, label, url, worker_name, created_at, updated_at, password_dpapi)"
            " VALUES ('XMR', 'p', 'u', 'w', 0, 0, X'01020304')"
        ).lastrowid
        self.assertEqual(db.execute("SELECT password_dpapi FROM mining_pools WHERE id = ?", (pool,)).fetchone()[0], b"\x01\x02\x03\x04")

    def test_upgrade_keeps_trusted_backends(self):
        """Rows trusted before 0003 survive the table rebuild."""
        db = sqlite3.connect(":memory:")
        db.execute("PRAGMA foreign_keys = ON")
        before = [m for m in MIGRATIONS if m.name < "0003"]
        after = [m for m in MIGRATIONS if m.name >= "0003"]
        for path in before:
            db.executescript(path.read_text(encoding="utf-8"))
        db.execute(
            "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES ('xmrig', 'C:/x.exe', ?, 7, 3)",
            ("c" * 64,),
        )
        for path in after:
            db.executescript(path.read_text(encoding="utf-8"))
        self.assertEqual(
            db.execute("SELECT backend, path, size_bytes FROM backend_binaries").fetchall(),
            [("xmrig", "C:/x.exe", 7)],
        )


if __name__ == "__main__":
    unittest.main()
