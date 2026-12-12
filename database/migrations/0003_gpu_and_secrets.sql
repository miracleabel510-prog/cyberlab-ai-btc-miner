-- 0003: GPU backends (Phase 3) and encrypted pool passwords (Phase 6).
--
-- SQLite cannot change a CHECK constraint in place, so backend_binaries is
-- rebuilt with the wider list and its rows copied across.

CREATE TABLE backend_binaries_new (
    id              INTEGER PRIMARY KEY,
    backend         TEXT NOT NULL CHECK (backend IN ('xmrig', 'trex', 'teamredminer')),
    path            TEXT NOT NULL,
    sha256          TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes      INTEGER NOT NULL CHECK (size_bytes > 0),
    trusted_at      INTEGER NOT NULL,
    UNIQUE (backend, path)
);

INSERT INTO backend_binaries_new (id, backend, path, sha256, size_bytes, trusted_at)
    SELECT id, backend, path, sha256, size_bytes, trusted_at FROM backend_binaries;

DROP TABLE backend_binaries;

ALTER TABLE backend_binaries_new RENAME TO backend_binaries;

-- Optional pool password, encrypted with Windows DPAPI for the current
-- Windows user. Never stored in clear text and never sent back to the UI.
ALTER TABLE mining_pools ADD COLUMN password_dpapi BLOB;
