-- Vynz D1 migration 002: hesap yaşı/2FA kota sütunları ve ilk yedek zaman damgası.
-- Mevcut verileri korur. Canlıya uygulama:
--   npx wrangler d1 execute vynz-db --remote --file=migration-002.sql

ALTER TABLE accounts ADD COLUMN account_created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE accounts ADD COLUMN mfa_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE backups ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_sessions_created ON sessions(created_at);
CREATE INDEX IF NOT EXISTS idx_backups_created ON backups(created_at);
