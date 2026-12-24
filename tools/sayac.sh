#!/bin/bash
# Anonim kurulum sayacı: toplam, son 30 günde etkin, platform ve sürüm dağılımı (D1 vynz-db).
# Gerekli: share-page içinde `npx wrangler login` yapılmış olmalı.
cd "$(dirname "$0")/../share-page" || exit 1
npx wrangler d1 execute vynz-db --remote --json --command "
SELECT 'toplam' k, '' v, COUNT(*) n FROM installs
UNION ALL SELECT 'etkin (30 gün)', '', COUNT(*) FROM installs WHERE last_seen >= unixepoch() - 30*86400
UNION ALL SELECT 'etkin (7 gün)', '', COUNT(*) FROM installs WHERE last_seen >= unixepoch() - 7*86400
UNION ALL SELECT * FROM (SELECT 'platform', os, COUNT(*) FROM installs WHERE last_seen >= unixepoch() - 30*86400 GROUP BY os ORDER BY 3 DESC)
UNION ALL SELECT * FROM (SELECT 'sürüm', os || ' ' || version, COUNT(*) FROM installs WHERE last_seen >= unixepoch() - 30*86400 GROUP BY os, version ORDER BY 3 DESC)
" 2>/dev/null | python3 -c '
import json, sys
for r in json.load(sys.stdin)[0]["results"]:
    print(r["k"].ljust(16), r["v"].ljust(20), r["n"])'
