#!/usr/bin/env python3
"""Create deterministic, large LAN-sync acceptance data.

The output is a JSON fixture plus content-addressed blobs.  The Android
acceptance harness copies the fixture into the emulator's app data directory
before starting the native server; no model provider is contacted.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from uuid import NAMESPACE_URL, uuid5


def project(name: str, chapters: int, seed: str, *, empty: bool = False) -> dict:
    project_id = str(uuid5(NAMESPACE_URL, f"renovel-fixture:{seed}"))
    sync_key = str(uuid5(NAMESPACE_URL, f"renovel-sync-key:{seed}"))
    rows = []
    for index in range(chapters):
        body = f"{name} 第{index + 1}章\n这是用于局域网同步验收的确定性正文 {seed}-{index + 1}。"
        summary = f"第{index + 1}章摘要：{seed}。"
        scene = {"chapterIndex": index, "categories": ["plot"], "summary": summary}
        rewritten = f"{name} 第{index + 1}章改写正文：{seed}-{index + 1}。"
        rows.append({"chapterId": f"{project_id}-chapter-{index + 1:04d}", "order": index,
                     "body": body, "summary": summary, "scene": scene,
                     "rewrittenBody": None if empty else rewritten})
    source_hash = hashlib.sha256("\n".join(row["body"] for row in rows).encode()).hexdigest()
    return {"projectId": project_id, "syncKey": sync_key, "name": name,
            "sourceHash": source_hash, "splitRevision": 1,
            "chapterCount": chapters, "rewrittenChapterCount": 0 if empty else chapters,
            "pipelineStatus": "completed", "chapters": rows}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=Path(".codex/sync-emulator-fixture.json"))
    parser.add_argument("--blob-dir", type=Path, default=Path(".codex/sync-emulator-blobs"))
    args = parser.parse_args()
    projects = [project("同步验收项目 A", 120, "A"),
                project("同步验收项目 B", 180, "B"),
                project("同名冲突项目", 240, "C"),
                project("同名冲突项目", 120, "D"),
                project("已有空壳项目", 0, "empty", empty=True)]
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.blob_dir.mkdir(parents=True, exist_ok=True)
    for item in projects:
        for chapter in item["chapters"]:
            for field in ("body", "summary", "rewrittenBody"):
                if not chapter[field]:
                    continue
                data = chapter[field].encode()
                digest = hashlib.sha256(data).hexdigest()
                (args.blob_dir / digest).write_bytes(data)
                chapter[field + "Hash"] = digest
    args.output.write_text(json.dumps({"fixtureVersion": 1, "projects": projects}, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"wrote {len(projects)} projects to {args.output}")


if __name__ == "__main__":
    main()
