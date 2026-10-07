"""Apply the compact adult-directness rewrite policy to an NSFW template.

The identification schema is intentionally untouched here.  This script only
changes the rewrite common prompt and the 21 category prompts, then sends the
complete document through Renovel's template API so the active database
revision and exported JSON stay in sync.
"""

from __future__ import annotations

import argparse
import json
import os
from urllib.request import Request, urlopen


API = os.environ.get("RENOVEL_API_BASE", "http://127.0.0.1:1404").rstrip("/")

DIRECTNESS_PREFIX = """【已识别窗口成人直白度门】
只改写已批准窗口，窗口外原文逐字保留。每个窗口写成连贯的成人身体/色情张力片段，不写摘要、泛泛环境或空洞心理。先按证据选择一条路径：
1. 身体观察/衣物展示：视线 → 衣物、姿态和可见成人部位 → 身体反应；可直写被衣物勾勒或可见的乳房、乳头、乳沟、臀部、大腿、外阴外轮廓等，不把观察升级成触碰或性交。
2. 已有接触、衣物拉扯或私密照护：写已发生的动作到具体部位、触感、呼吸和反应，不扩出未发生动作。
3. 已确认性交/插入：直写已确认的成人器官、进入事实、动作和反应；没有进入证据就不要补写进入。
4. 未遂、被打断或拒绝：直写已经发生的触碰、裸露、器官或衣物变化，明确停在中断点，不能写成完成。
5. 事后/回忆：直写已确认的器官、衣物痕迹和身体后果；只有回指或痕迹时不补完整过程。
6. 女性化超自然身体化恐怖：有成人拟人化身体、衣物、贴身或视线焦点时，直写可见成人身体与恐惧压迫；纯攻击没有性化证据时不添加性交。
输出前检查：每个窗口至少出现一个与证据匹配的具体成人身体部位词，优先使用乳房、乳头、臀部、大腿、外阴外轮廓或已确认的器官，避免只写“身体、胸口、下身”。证据中的“无触碰/无性交”只限制新增动作，不禁止对已经可见或已接触的成年身体使用解剖词。不得凭空增加裸露、器官接触、性交或高潮；明确未成年角色排除，普通外貌、普通救治和普通战斗不自动色情化。
""".strip()

SHORT_GATE = (
    "【成人直白度执行门】证据允许时至少命名一个具体成年身体部位；若窗口写到女性上身或胸前起伏，优先使用“乳房”或“乳头”，"
    "若写到下身或腿臀，使用“臀部”“大腿”或原文明确的外阴/阴唇；"
    "“无触碰/无性交”只限制新增动作，不禁用可见/已接触部位的解剖词；"
    "若原文只能看到脸、肩、手或非性化形态，则命名对应可见部位，不虚构不可见部位；未遂、回忆和恐怖窗口保持原有边界。"
)

NEW_CATEGORY_PROMPTS = {
    "cat_1775000000001": (
        "扩写成年女性被欲望化注视、评价、挑逗或性化交易条件形成的暧昧前兆。"
        "把目光、话语、停顿、距离和身体反应写具体；允许直写证据中可见的乳房、乳沟、臀部或大腿，"
        "但不把普通玩笑升级成触碰或性交。"
    ),
    "cat_1775000000002": (
        "扩写成年女性身体展示或被观察评价的感官细节。围绕服装、姿态、视线、羞耻/抗拒/自信反应展开；"
        "只要胸、臀、腿或衣物轮廓在窗口中可见，至少直接命名一个匹配部位（上身优先写乳房或乳头，下身写臀部或大腿），"
        "不凭空增加裸露、触碰或性交。"
    ),
    "cat_1775000000003": (
        "扩写成年男女衣物拉扯、贴身摩擦或被打断的动作窗口。直接写已经发生的衣物变化、身体部位、"
        "呼吸和反应；保持未遂或被阻止状态，不补写原文没有的性行为结果。"
    ),
    "cat_1775000000004": (
        "扩写成年女性接受私密照护、擦洗、上药、包扎、换衣或暖被时的边界感。"
        "写手部位置、衣物遮掩、可见身体部位和羞耻/警惕/默契；区分救助与暧昧介入，不把普通照护改成未发生的性行为。"
    ),
    "cat_1775000000005": (
        "扩写过去性化伤害或亲密事件留下的事后痕迹、回忆和身体反应。"
        "可直写已确认的身体部位和衣物痕迹，但必须用过去/回忆/事后语态，不虚构缺失过程，不改成当前正在发生。"
    ),
    "cat_1775000000006": (
        "扩写成年女性遭遇性化威胁、计划、逼近、阻止或未遂时的紧张感。"
        "对窗口中可见的胸、腿、臀或衣物直接命名至少一个具体部位，写距离、遮挡、保护、躲避和身体反应；"
        "必须保留未遂边界，不新增触碰、进入或性交。"
    ),
    "cat_1775000000007": (
        "扩写复仇、审讯或惩罚行动中由成年女性受辱/被侵犯回指触发的情绪与行动承接。"
        "直写已确认的身体部位、痕迹和反应，保持复仇对象、动机和原文伤害程度，不新增女性受害过程。"
    ),
    "cat_1775000000008": (
        "扩写女性化成年超自然存在与成年男性之间的身体、衣物或视线接触。"
        "只要成人拟人化形态和身体焦点可见，至少直接命名一个匹配的成人部位（如乳房、臀部或大腿），"
        "同时写非人感、距离、触感和恐惧/欲望张力；纯怪物攻击没有性化证据时不添加性交。"
    ),
}


def fetch_document(template_id: str) -> dict:
    with urlopen(f"{API}/api/templates/{template_id}/document", timeout=20) as response:
        payload = json.loads(response.read().decode("utf-8"))
    return payload["document"]


def transform(document: dict, name: str) -> dict:
    document = json.loads(json.dumps(document, ensure_ascii=False))
    document["name"] = name
    rewriting = document["rewriting"]
    current_common = rewriting.get("commonPrompt", "")
    style_marker = "#【文风规则】"
    style_tail = current_common[current_common.find(style_marker) :] if style_marker in current_common else ""
    rewriting["commonPrompt"] = DIRECTNESS_PREFIX + (f"\n\n{style_tail}" if style_tail else "")

    prompts = rewriting["categoryPrompts"]
    for category_id, prompt in list(prompts.items()):
        prompts[category_id] = NEW_CATEGORY_PROMPTS.get(category_id, prompt).rstrip()
        if SHORT_GATE not in prompts[category_id]:
            prompts[category_id] = f"{prompts[category_id]}\n\n{SHORT_GATE}"
    return document


def update(template_id: str, expected_revision: int, document: dict) -> dict:
    body = json.dumps(
        {
            "content": json.dumps(document, ensure_ascii=False),
            "expectedRevision": expected_revision,
        },
        ensure_ascii=False,
    ).encode("utf-8")
    request = Request(
        f"{API}/api/templates/{template_id}",
        data=body,
        headers={"Content-Type": "application/json"},
        method="PATCH",
    )
    with urlopen(request, timeout=30) as response:
        return json.loads(response.read().decode("utf-8"))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--template-id", required=True)
    parser.add_argument("--expected-revision", required=True, type=int)
    parser.add_argument("--name", required=True)
    args = parser.parse_args()
    document = transform(fetch_document(args.template_id), args.name)
    result = update(args.template_id, args.expected_revision, document)
    print(
        json.dumps(
            {
                "templateId": args.template_id,
                "revision": result.get("revision"),
                "categoryCount": len(document["rewriting"]["categoryPrompts"]),
                "commonPromptLength": len(document["rewriting"]["commonPrompt"]),
            },
            ensure_ascii=False,
        )
    )


if __name__ == "__main__":
    main()
