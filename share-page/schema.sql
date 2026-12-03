-- Vynz Cloudflare D1 şeması (Google/Discord hesapları, oturumlar, bulut yedekleri, anonim kurulum sayacı)

CREATE TABLE IF NOT EXISTS accounts (
    user_key TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    name TEXT NOT NULL DEFAULT '',
    account_created_at INTEGER NOT NULL DEFAULT 0,
    mfa_enabled INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    user_key TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (user_key) REFERENCES accounts(user_key) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS backups (
    user_key TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (user_key) REFERENCES accounts(user_key) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS installs (
    id_hash TEXT PRIMARY KEY,
    version TEXT NOT NULL,
    os TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_installs_last_seen ON installs(last_seen);
CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_key);
CREATE INDEX IF NOT EXISTS idx_sessions_created ON sessions(created_at);
CREATE INDEX IF NOT EXISTS idx_backups_created ON backups(created_at);

CREATE TABLE IF NOT EXISTS opened (n TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_opened_at ON opened(at);
