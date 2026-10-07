"""Run one source-bound rewrite probe against the live V2 summary result.

The probe approves only the chapter-14 horror window from the V2 test and
rejects its other candidates, then exercises the normal review -> plan ->
generate path.  It records counts/lengths, not generated prose.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen


ROOT = Path(__file__).resolve().parents[1]
API = os.environ.get("RENOVEL_API_BASE", "http://127.0.0.1:1404").rstrip("/")
LIVE = ROOT / ".codex" / "nsfw-gpt-v2-live-test.json"
TEMPLATE = ROOT / ".codex" / "nsfw-gpt-v2-candidate.json"


def call(method: str, path: str, payload: object | None = None) -> object:
    body = None
    headers = {"Accept": "application/json"}
    if payload is not None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        headers["Content-Type"] = "application/json"
    try:
        with urlopen(Request(f"{API}{path}", data=body, headers=headers, method=method), timeout=900) as response:
            raw = response.read()
            return json.loads(raw.decode("utf-8")) if raw else None
    except HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"{method} {path} -> HTTP {error.code}: {detail[:1200]}") from error


def main() -> None:
    live = json.loads(LIVE.read_text(encoding="utf-8"))
    template = json.loads(TEMPLATE.read_text(encoding="utf-8"))
    run_id = live["runId"]
    project_id = live["projectId"]
    candidates = call("GET", f"/api/summary-runs/{run_id}/scene-candidates")["candidates"]
    chapter_candidates = [row for row in candidates if row["chapterId"] == "chapter-0"]
    if not chapter_candidates:
        raise RuntimeError("no chapter-0 candidates available for rewrite probe")
    approved = next(
        row
        for row in chapter_candidates
        if row["source"]["categoryId"] == "cat_1775000000008"
        and "女医师" in row["source"].get("startQuote", "")
    )
    decisions = [
        {
            "candidateId": row["id"],
            "action": "approve" if row["id"] == approved["id"] else "reject",
            "categoryId": row["source"]["categoryId"],
        }
        for row in chapter_candidates
    ]
    categories = [
        {
            "id": category["id"],
            "name": category["name"],
            "rule": template["rewriting"]["categoryPrompts"][category["id"]],
            "enabled": bool(category.get("enabled", True)),
            "conflictsWith": [],
        }
        for category in template["identification"]["categories"]
    ]
    reviewed = call(
        "POST",
        f"/api/summary-runs/{run_id}/approved-scenes",
        {
            "sourceRevision": 1,
            "splitRevision": 1,
            "chapterIds": ["chapter-0"],
            "categories": categories,
            "decisions": decisions,
        },
    )["set"]

    workspace = call("GET", f"/api/projects/{project_id}/workspace")
    chapter = next(row for row in workspace["chapters"] if row["id"] == "chapter-0")
    rewrite_chapter = {
        "chapterId": chapter["id"],
        "text": chapter["text"],
        "protectedRanges": [],
        "precedingContext": "",
        "followingContext": "",
    }
    rules = categories
    plan_response = call(
        "POST",
        "/api/rewrite/plan",
        {
            "sourceRevision": 1,
            "splitRevision": 1,
            "sourceHash": workspace["source"]["hash"],
            "targetDelta": 1200,
            "approvedSceneSet": reviewed,
            "chapters": [rewrite_chapter],
            "rules": rules,
            "fixedFacts": {},
            "contextChars": 6000,
            "maxInputTokens": 12000,
            "maxOutputTokens": 6000,
            "tokenLimit": 0,
        },
    )
    plan = plan_response["plan"]
    generation_chapter = {
        **rewrite_chapter,
        "title": chapter.get("title", ""),
        "summary": chapter.get("summary", {}),
        "rewriteReason": chapter.get("rewriteReason", {}),
    }
    generated = call(
        "POST",
        "/api/rewrite/generate",
        {
            "projectId": project_id,
            "sourceId": workspace["source"]["id"],
            "sourceRevision": 1,
            "splitRevision": 1,
            "plan": plan,
            "chapters": [generation_chapter],
        },
    )
    replacements = generated.get("replacements", []) if isinstance(generated, dict) else []
    result = {
        "runId": run_id,
        "projectId": project_id,
        "approvedCandidateId": approved["id"],
        "approvedCategoryId": approved["source"]["categoryId"],
        "chapterCandidateCount": len(chapter_candidates),
        "planSkipped": bool(plan.get("skipped")),
        "planWindowCount": len(plan.get("windows", [])),
        "generationStatus": generated.get("status") if isinstance(generated, dict) else None,
        "replacementCount": len(replacements),
        "replacementLengths": [len(item.get("replacement", "")) for item in replacements],
        "schemaKeys": sorted(generated.keys()) if isinstance(generated, dict) else [],
    }
    output = ROOT / ".codex" / "nsfw-gpt-v2-rewrite-test.json"
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
