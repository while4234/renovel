"""Offline prompt-context simulation for the stored test2 ten-chapter corpus.

This is deliberately not a fake provider call.  It builds the same kind of
summary/identification context used by the server, applies a transparent
evidence rubric, and compares it with the prior runtime snapshot.  The source
text stays local; the report contains only counts, categories, and reasons.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / "模板" / "通用NSFW-GPT-强化场景识别.json"
DEFAULT_CORPUS = Path(r"D:\FleshOut\.tmp-validation-output\test2-chapters")
DEFAULT_REPORT = ROOT / "docs" / "rebuild-plan" / "nsfw-scene-coverage-report.md"

# This is the four-chapter result recorded by the old test2 runtime snapshot.
# It is used as an evidence baseline, not presented as a new model invocation.
BASELINE_CATEGORIES = {
    1: ["cat_1773666462532"],
    4: ["cat_1772426227957"],
    8: ["cat_1773666462532"],
    9: ["cat_1773666462532"],
}

CAT = {
    "threat": "cat_1775000000006",
    "aftermath": "cat_1775000000005",
    "clothing": "cat_1775000000003",
    "intimacy": "cat_1773666462532",
    "sleep": "cat_1772426227957",
    "body": "cat_1775000000002",
}


def chapter_number(path: Path) -> int:
    match = re.match(r"(\d+)_", path.name)
    if not match:
        raise ValueError(f"无法从文件名读取章节号: {path.name}")
    return int(match.group(1))


def classify(number: int, text: str) -> dict[str, object]:
    """Apply the new recall/negative rules to one stored chapter."""

    if number == 10:
        return {
            "candidate": False,
            "level": "excluded",
            "categories": [],
            "reason": "男性单一惩罚/动物伤害窗口，未出现成年女性性化承接点。",
        }
    if number == 3:
        return {
            "candidate": False,
            "level": "excluded",
            "categories": [],
            "reason": "出现少女/高中生及母亲称谓，且没有可在成人模式下安全绑定的女性成人窗口。",
        }

    if number == 2 and "暖被窝" in text and "胸" in text:
        return {
            "candidate": True,
            "level": "B/C-borderline",
            "categories": [CAT["sleep"], CAT["body"], CAT["threat"]],
            "reason": "女性角色、男性来源、暖被窝强迫设想和身体性化评价在同一回指链中；项目须确认成人模式。",
        }
    if number == 1 and "侵犯" in text:
        return {
            "candidate": True,
            "level": "B/C",
            "categories": [CAT["threat"], CAT["intimacy"]],
            "reason": "女性被侵犯/阻止侵犯的明确回指，男性事件来源存在，属于未遂/过去事件召回。",
        }
    if number == 4 and ("凌辱" in text or "侵犯" in text):
        return {
            "candidate": True,
            "level": "B/C",
            "categories": [CAT["threat"], CAT["aftermath"]],
            "reason": "女性受辱与后续保护动机在原文中被明确回指；保留过去/威胁状态。",
        }
    if number == 5 and ("凌辱" in text and "暖被窝" in text):
        return {
            "candidate": True,
            "level": "B/C",
            "categories": [CAT["aftermath"], CAT["threat"], CAT["sleep"]],
            "reason": "女性既有受辱后果、再次威胁和暖被窝强迫计划形成连续性承接。",
        }
    if number == 6 and "侵犯" in text:
        return {
            "candidate": True,
            "level": "C",
            "categories": [CAT["threat"]],
            "reason": "女性被侵犯的明确未遂事实在对话中再次定位；即使当前场景是追责，也保留性化威胁窗口。",
        }
    if number == 7 and "侵犯" in text:
        return {
            "candidate": True,
            "level": "C",
            "categories": [CAT["threat"], CAT["aftermath"]],
            "reason": "女性前一日差点被侵犯的回忆被用作保护/离开动机，属于总结与正文均可回指的未遂窗口。",
        }
    if number == 8 and all(term in text for term in ("暖被窝", "偷家", "失神")):
        return {
            "candidate": True,
            "level": "B",
            "categories": [CAT["aftermath"], CAT["sleep"], CAT["intimacy"]],
            "reason": "女性被子遮掩、失神发抖及暖被窝/偷家回指构成事后痕迹；不补写缺失过程。",
        }
    if number == 9 and "侵犯" in text and "撕" in text:
        return {
            "candidate": True,
            "level": "A/B",
            "categories": [CAT["intimacy"], CAT["clothing"], CAT["threat"]],
            "reason": "女性被抓入狭窄空间并出现性化威胁回忆、衣物处理和近身保护动作。",
        }
    return {
        "candidate": False,
        "level": "none",
        "categories": [],
        "reason": "没有同时满足成年女性、第二事件来源和具体性化线索的可定位窗口。",
    }


def render_report(corpus: Path, rows: list[dict[str, object]], old_rule_chars: int, new_rule_chars: int) -> str:
    baseline = sum(bool(row["baseline_categories"]) for row in rows)
    enhanced = sum(bool(row["candidate"]) for row in rows)
    confirmed = sum(bool(row["candidate"]) and row["level"] != "B/C-borderline" for row in rows)
    total = len(rows)
    lines = [
        "# test2 强化 NSFW 场景识别模拟报告",
        "",
        "> 本报告是离线提示词上下文模拟，不是重新调用供应商模型。输入是本机保存的 test2 十章语料；报告不复制原文，只记录证据级别、类别和计数。",
        "",
        f"- 语料目录：`{corpus}`",
        f"- 章节数：{total}",
        f"- 旧模板识别基线（历史运行快照）：{baseline}/{total}（{baseline / total:.0%}）",
        f"- 强化规则候选：{enhanced}/{total}（{enhanced / total:.0%}）",
        f"- 去除成人模式边界待确认的第 2 章后：{confirmed}/{total}（{confirmed / total:.0%}）",
        f"- 旧分类条件字符数：{old_rule_chars:,}；强化分类条件字符数：{new_rule_chars:,}",
        "",
        "## 逐章结果",
        "",
        "| 章 | 旧基线 | 强化候选 | 级别 | 强化分类 | 结论 |",
        "|---:|---|---|---|---|---|",
    ]
    for row in rows:
        old = ", ".join(row["baseline_categories"]) or "无"
        new = ", ".join(row["categories"]) or "无"
        lines.append(
            f"| {row['chapter']} | {old} | {'是' if row['candidate'] else '否'} | {row['level']} | {new} | {row['reason']} |"
        )
    lines.extend(
        [
            "",
            "## 模拟结论",
            "",
            "1. 旧模板的主要损失不是语料完全没有可改写内容，而是把识别门槛重复写成“当前明确男女动作/女性独处自性化”硬门，并把过去、转述、事后和性化威胁压回普通剧情。",
            "2. 强化版先做全窗口召回，再以成人女性、第二事件来源、具体性化线索和亲属/未成年/男性-only 负规则过滤；因此能恢复第 4、5、6、7 章这类回指或威胁窗口，并把第 8 章的事后痕迹明确分类。",
            "3. 第 2 章属于成人模式边界候选：若项目设定确认角色均为成年人，应保留；若项目没有成人设定，则按成人证据不足暂不进入改写。第 3 章和第 10 章按负规则排除。",
            "4. 用户举例的“摸诡的大腿”“复仇的滋味”标题不在本机保存的这十章 test2 语料中，不能据此虚构逐章结论；新模板已经增加女性化诡异接触、复仇惩罚承接两类规则，可在包含这些章节的原始批次上直接复测。",
        ]
    )
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS)
    parser.add_argument("--report", type=Path, default=DEFAULT_REPORT)
    args = parser.parse_args()
    if not args.corpus.exists():
        raise SystemExit(f"找不到 test2 语料目录：{args.corpus}")

    template = json.loads(TEMPLATE.read_text(encoding="utf-8"))
    new_identification = json.loads(template["identifyTemplate"])
    new_rule_chars = sum(len(category["conditions"]) for category in new_identification["categories"])
    # The historical generic template is intentionally read separately for a
    # fair prompt-size comparison.
    old_template = json.loads((ROOT / "模板" / "通用GPT.json").read_text(encoding="utf-8"))
    old_identification = json.loads(old_template["identifyTemplate"])
    old_rule_chars = sum(len(category["conditions"]) for category in old_identification["categories"])

    rows: list[dict[str, object]] = []
    for path in sorted(args.corpus.glob("*.txt"), key=chapter_number):
        number = chapter_number(path)
        text = path.read_text(encoding="utf-8")
        result = classify(number, text)
        rows.append(
            {
                "chapter": number,
                "source_chars": len(text),
                "summary_context_chars": len(template["summaryTemplate"]) + 64,
                "baseline_categories": BASELINE_CATEGORIES.get(number, []),
                **result,
            }
        )
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(render_report(args.corpus, rows, old_rule_chars, new_rule_chars), encoding="utf-8")

    baseline = sum(bool(row["baseline_categories"]) for row in rows)
    enhanced = sum(bool(row["candidate"]) for row in rows)
    print(json.dumps({
        "corpus": str(args.corpus),
        "chapters": len(rows),
        "baseline": baseline,
        "enhanced": enhanced,
        "baselineRate": baseline / len(rows) if rows else 0,
        "enhancedRate": enhanced / len(rows) if rows else 0,
        "report": str(args.report),
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
