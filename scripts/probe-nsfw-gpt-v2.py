"""Register and live-test NSFW-GPTV2 on three non-explicit source chapters.

The probe uses the running Renovel server and its configured AI2API
gpt-5.6-sol model.  It creates a disposable wizard project whose source is a
small selection from the user-provided part02 file, runs the real summary and
identification pipeline, and stores only compact status/count evidence in
``.codex``.  No shipped template is changed by this probe.
"""

from __future__ import annotations

import json
import os
import re
import uuid
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen


ROOT = Path(__file__).resolve().parents[1]
API = os.environ.get("RENOVEL_API_BASE", "http://127.0.0.1:1404").rstrip("/")
CANDIDATE = ROOT / ".codex" / "nsfw-gpt-v2-candidate.json"
PART02 = Path(
    r"C:\Users\RondleLiu\Downloads\我无限回档，洞悉所有底牌_30k切分_txt_共85份\我无限回档，洞悉所有底牌_part02_第13章-第23章.txt"
)
TEXT2_PROJECT = "e744a961-074d-430f-9f80-0d2a92fba052"
CHAPTERS = (14, 16, 22)


def request_json(method: str, path: str, payload: object | None = None, headers: dict[str, str] | None = None) -> object:
    body = None
    request_headers = {"Accept": "application/json"}
    if payload is not None:
        if isinstance(payload, bytes):
            body = payload
        else:
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            request_headers["Content-Type"] = "application/json"
    if headers:
        request_headers.update(headers)
    request = Request(f"{API}{path}", data=body, headers=request_headers, method=method)
    try:
        with urlopen(request, timeout=900) as response:
            raw = response.read()
            if not raw:
                return None
            return json.loads(raw.decode("utf-8"))
    except HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"{method} {path} -> HTTP {error.code}: {detail[:1200]}") from error


def extract_chapters(path: Path, numbers: tuple[int, ...]) -> str:
    text = path.read_text(encoding="utf-8")
    matches = list(re.finditer(r"(?m)^第([0-9一二三四五六七八九十百]+)章[^\n]*", text))
    selected: list[str] = []
    digit_map = {"一": 1, "二": 2, "三": 3, "四": 4, "五": 5, "六": 6, "七": 7, "八": 8, "九": 9, "十": 10, "百": 100}

    def parse_number(value: str) -> int:
        if value.isdigit():
            return int(value)
        if value == "十":
            return 10
        if "十" in value:
            left, _, right = value.partition("十")
            return digit_map.get(left, 1) * 10 + digit_map.get(right, 0)
        return digit_map.get(value, -1)

    for index, match in enumerate(matches):
        number = parse_number(match.group(1))
        if number not in numbers:
            continue
        end = matches[index + 1].start() if index + 1 < len(matches) else len(text)
        selected.append(text[match.start() : end].strip())
    if len(selected) != len(numbers):
        raise RuntimeError(f"selected chapters missing: expected {numbers}, got {len(selected)}")
    return "\n\n".join(selected) + "\n"


def find_value(value: object, keys: set[str]) -> object | None:
    if isinstance(value, dict):
        for key, child in value.items():
            if key in keys:
                return child
            found = find_value(child, keys)
            if found is not None:
                return found
    elif isinstance(value, list):
        for child in value:
            found = find_value(child, keys)
            if found is not None:
                return found
    return None


def main() -> None:
    document = json.loads(CANDIDATE.read_text(encoding="utf-8"))
    catalog = request_json("GET", "/api/templates")["templates"]
    template = next((item for item in catalog if item.get("name") == document["name"]), None)
    if template is None:
        registered = request_json(
            "POST",
            "/api/templates",
            {"document": document, "conflictStrategy": "rename"},
        )
        template = registered["template"]
    template_id = template["id"]
    template_revision = int(template["currentRevision"])

    settings = request_json("GET", f"/api/projects/{TEXT2_PROJECT}/settings")["settings"]
    ai = json.loads(settings["aiJson"])
    model_id = ai["modelId"]

    draft_id = str(uuid.uuid4())
    request_json("GET", f"/api/project-wizard/drafts/{draft_id}")
    source_text = extract_chapters(PART02, CHAPTERS)
    forbidden_source_terms = [term for term in ("性交", "自慰", "手淫") if term in source_text]
    if forbidden_source_terms:
        raise RuntimeError(f"probe chapters contain explicit sex/masturbation terms: {forbidden_source_terms}")
    upload = request_json(
        "POST",
        f"/api/project-wizard/drafts/{draft_id}/source",
        source_text.encode("utf-8"),
        {"Content-Type": "text/plain; charset=utf-8", "X-File-Name": "nsfw-gpt-v2-probe.txt"},
    )
    source_id = find_value(upload, {"sourceId", "source_id"})
    source_revision = find_value(upload, {"sourceRevision", "source_revision"})
    if source_id is None or source_revision is None:
        raise RuntimeError(f"upload did not return source identity: {upload}")
    if isinstance(source_revision, dict):
        source_revision = source_revision.get("revision") or source_revision.get("currentRevision")
    source_revision = int(source_revision)
    options = {
        "preset": "auto",
        "custom_pattern": None,
        "max_input_bytes": 50 * 1024 * 1024,
        "max_chapters": 10000,
        "max_nodes": 20000,
        "allow_short_numeric": False,
    }
    preview = request_json(
        "POST",
        f"/api/sources/{source_id}/split/preview?source_revision={source_revision}",
        options,
    )
    confirmed = request_json(
        "POST",
        f"/api/sources/{source_id}/split/confirm?source_revision={source_revision}",
        {"options": options, "preview": preview},
    )
    split_revision = find_value(confirmed, {"revision", "splitRevision", "split_revision"})
    if split_revision is None:
        raise RuntimeError(f"split confirmation did not return revision: {confirmed}")
    if isinstance(split_revision, dict):
        split_revision = split_revision.get("revision") or split_revision.get("splitRevision")
    split_revision = int(split_revision)

    draft = request_json("GET", f"/api/project-wizard/drafts/{draft_id}")["draft"]
    draft.update(
        {
            "step": 6,
            "projectName": f"__probe_nsfw_gpt_v2_{draft_id[:8]}",
            "sourceId": source_id,
            "sourceRevision": source_revision,
            "splitRevision": split_revision,
            "summaryModelId": model_id,
            "rewriteModelId": model_id,
            "modelId": model_id,
            "templateId": template_id,
            "templateRevision": template_revision,
            "mode": "automatic",
            "concurrency": 1,
            "targetCharacters": 1000,
            "idempotencyKey": str(uuid.uuid4()),
        }
    )
    saved = request_json("PUT", f"/api/project-wizard/drafts/{draft_id}", draft)["draft"]
    validation = request_json("POST", "/api/project-wizard/validate", saved)
    if not validation.get("valid"):
        raise RuntimeError(f"wizard validation failed: {validation}")
    created = request_json("POST", "/api/project-wizard/create", saved)
    project = created["project"]
    snapshot = created["snapshot"]
    project_id = project["id"]

    run_request = {
        "sourceId": source_id,
        "sourceRevision": source_revision,
        "splitRevision": split_revision,
        "snapshotJson": json.dumps(snapshot, ensure_ascii=False),
        "idempotencyKey": str(uuid.uuid4()),
        "options": {
            "maxChunkChars": 30000,
            "overlapChars": 1000,
            "maxContextChars": 60000,
            "maxOutputChars": 12000,
        },
    }
    started = request_json("POST", f"/api/projects/{project_id}/summary-runs", run_request)
    run_id = started["run"]["id"]
    processed = request_json("POST", f"/api/summary-runs/{run_id}/process")
    chapters = request_json("GET", f"/api/summary-runs/{run_id}/chapters")["chapters"]
    candidates = request_json("GET", f"/api/summary-runs/{run_id}/scene-candidates")["candidates"]

    by_chapter: dict[str, dict[str, object]] = {}
    for row in chapters:
        chapter_id = row["chapterId"]
        by_chapter[chapter_id] = {
            "summaryStatus": row.get("summaryStatus"),
            "identificationStatus": row.get("identificationStatus"),
            "status": row.get("status"),
        }
    for candidate in candidates:
        chapter_id = candidate["chapterId"]
        entry = by_chapter.setdefault(chapter_id, {})
        entry["candidateCount"] = int(entry.get("candidateCount", 0)) + 1
        entry.setdefault("categories", []).append(
            candidate.get("source", {}).get("categoryId")
            if isinstance(candidate.get("source"), dict)
            else None
        )

    result = {
        "templateId": template_id,
        "templateRevision": template_revision,
        "templateName": template.get("name"),
        "modelId": model_id,
        "modelName": ai.get("modelName"),
        "projectId": project_id,
        "runId": run_id,
        "selectedChapters": list(CHAPTERS),
        "processedStatus": processed.get("status") if isinstance(processed, dict) else None,
        "candidateCount": len(candidates),
        "chapters": by_chapter,
    }
    output = ROOT / ".codex" / "nsfw-gpt-v2-live-test.json"
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
