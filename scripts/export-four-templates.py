"""Export the supported prompt templates from the local Renovel store.

The database is the source of truth for imported templates.  This exporter
keeps the user-facing general pair, the two stable NSFW variants, and the
separately tested high-additive GPT V2 variant in the repository's 模板
folder; obsolete probe/high-recall variants are not exported.
"""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path


DB_PATH = Path(r"C:\Users\RondleLiu\.renovel-data\renovel.db")
BLOB_DIR = DB_PATH.parent / "blobs"
OUTPUT_DIR = Path(__file__).resolve().parents[1] / "模板"

# Keep the stable IDs so a duplicate/renamed database row cannot silently
# change which template is shipped.
EXPORTS = {
    "c85816e1-a9e7-4000-8981-e21cc0da9b1e": "通用GPT.json",
    "1a57b268-7fa1-40f1-a70d-53b378634692": "通用Gemini.json",
    # The strengthened template is the NSFW template shipped to users.  Its
    # latest revision contains the tested high-recall, adult-default policy.
    "6b7249f6-ce77-463b-8c4a-2145d7502ddf": "通用NSFW-GPT.json",
    "7d6d7934-6979-42c3-810e-e6b1db1bb975": "通用NSFW-GEMINI.json",
    # V2 is intentionally separate: it permits adult body inference and
    # sexual escalation from sparse, non-explicit source windows.
    "2bbdf06f-92b7-4499-880e-eae2002d6796": "通用NSFW-GPTV2.json",
}


def main() -> None:
    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
    connection = sqlite3.connect(DB_PATH)
    connection.row_factory = sqlite3.Row
    try:
        for template_id, filename in EXPORTS.items():
            row = connection.execute(
                """
                SELECT t.name, t.current_revision, r.blob_hash
                FROM templates AS t
                JOIN template_revisions AS r ON r.id = t.current_revision_id
                WHERE t.id = ?
                """,
                (template_id,),
            ).fetchone()
            if row is None:
                raise SystemExit(f"missing template row: {template_id}")
            blob_path = BLOB_DIR / row["blob_hash"]
            if not blob_path.is_file():
                raise SystemExit(f"missing template blob: {blob_path}")
            document = json.loads(blob_path.read_text(encoding="utf-8"))
            destination = OUTPUT_DIR / filename
            destination.write_text(
                json.dumps(document, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
            print(f"exported {destination.name}: {destination.stat().st_size} bytes")
    finally:
        connection.close()


if __name__ == "__main__":
    main()
