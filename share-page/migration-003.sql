-- Vynz D1 migration 003: paylaşım sayfası sekmesinin kapanması için tek kullanımlık açılış kodları.
-- Canlıya uygulama:
--   npx wrangler d1 execute vynz-db --remote --file=migration-003.sql

CREATE TABLE IF NOT EXISTS opened (n TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_opened_at ON opened(at);
