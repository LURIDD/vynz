#!/usr/bin/env python3
"""ui/fonts yazı tiplerinden f ile başlayan otomatik birleşimleri (fi, fl, ff, ffi, ffl) kaldırır.

  tools/fi-ayir.py [DOSYA...]     yazı tipi güncellenince yeniden çalıştır; fontTools ister

"fi" birleşiminde i'nin noktası kaybolur ve Türkçede "fikir", "fıkır" gibi okunur. Slint metnin dilini
yazı tipine bildirmediği için dosyadaki Türkçe kuralı devreye girmez.
"""
import sys
from pathlib import Path

from fontTools.ttLib import TTFont

for yol in sys.argv[1:] or sorted(map(str, (Path(__file__).resolve().parent.parent / "ui/fonts").glob("*.ttf"))):
    f = TTFont(yol, recalcBBoxes=False, recalcTimestamp=False)
    g = f["GSUB"].table
    liga = {i for r in g.FeatureList.FeatureRecord if r.FeatureTag == "liga" for i in r.Feature.LookupListIndex}
    silinen = []
    for i in liga:
        for t in g.LookupList.Lookup[i].SubTable:
            t = getattr(t, "ExtSubTable", t)
            if hasattr(t, "ligatures"):
                silinen += [x.LigGlyph for x in t.ligatures.pop("f", [])]
    if silinen:
        f.save(yol)
    print(Path(yol).name, " ".join(silinen) or "değişmedi")
