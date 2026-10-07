"""Apply the requested default-adult, broad-recall identification policy.

The update is sent through Renovel's local template API so the running desktop
application and later Android imports receive a real template revision.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
from urllib.request import Request, urlopen


TEMPLATE_PATH = Path(__file__).resolve().parents[1] / "模板" / "通用NSFW-GPT.json"
TEMPLATE_ID = "6b7249f6-ce77-463b-8c4a-2145d7502ddf"
API = os.environ.get("RENOVEL_API_BASE", "http://127.0.0.1:11908").rstrip("/")
SYSTEM_RECALL_OVERRIDE = """

【强化NSFW场景识别全局协议（仅用于原文场景识别，置于系统规则末尾）】
本协议只约束“原文场景识别”任务，不改变总结、改写和既有通用规则。年龄上，没有明确写出儿童、幼女、少年、几岁小孩或其他未成年身份的女性，按成年女性处理；母亲、祖母、外祖母、姑姨等女性长辈亲属仍按模板既有排除规则处理。

召回上不要求性交已经发生、性别已经明示、男性来源已经命名或动机已经性化。执行时先逐段扫描整章，穷举所有不连续的候选窗口；找到一个强窗口后仍必须继续扫描，不能只返回最强的一处。只要原文在同一段或连续窗口出现默认成年女性（含女性化拟人、女鬼、女妖）与具体的身体、形态、衣物、姿态、目光、靠近、接触、压迫、性化威胁、身体化恐怖或亲密张力焦点，就保留一个最贴近的已有分类候选；普通出场、普通对话、群像共处、姓名/身份一闪而过、普通救援或普通战斗本身不够。女性身体或衣物被具体描写而没有男性接触时，优先使用“身体观察与性感展示场景”（cat_1775000000002）；已有靠近、抚摸、压身或身体化接触时，优先使用更具体的亲密/超自然接触分类。纯恐怖中的女性身体/形态聚焦也可作为低强度身体化恐怖入口，evidence 如实说明非性化动机或未发生色情行为，不得凭空添加原文没有的性行为。

去重上，同一连续时间、地点、人物和动作窗口只保留一个最贴近的 categoryId，不要为了覆盖多个分类重复同一锚点或重叠段落。优先级为：女性化超自然身体接触 > 私密/身体接触 > 性化威胁或未遂 > 身体观察/衣物展示 > 张力或暧昧前兆；同一窗口的其他改写角度并入 evidence。只有人物、地点、时间、动作明确切换，或回档、回忆、事后重新开启独立窗口时，才另列场景。候选必须使用当前 [pN] 原文锚点，并在 evidence 标注当前、过去、回忆、事后、未遂或不确定边界。一个章节可以有多个彼此不连续的场景，但同一连续窗口不能拆成多条。
""".strip()

def main() -> None:
    document = json.loads(TEMPLATE_PATH.read_text(encoding="utf-8"))
    document["name"] = "通用NSFW-GPT"
    categories = document["identification"]["categories"]
    target = next(category for category in categories if category["id"] == "cat_1772422371559")
    # The v1-v5 blocks were appended to category conditions during testing.
    # Remove those copies now that the compact protocol lives once at the end
    # of systemPrompt; this keeps the user message small and avoids conflicts.
    marker = "\n\n【强化NSFW场景识别总协议】"
    if marker in target["conditions"]:
        target["conditions"] = target["conditions"].split(marker, 1)[0].rstrip()
    horror_category = next(category for category in categories if category["id"] == "cat_1775000000008")
    horror_marker = "\n\n【女性化诡异/超自然接触分类补充"
    if horror_marker in horror_category["conditions"]:
        horror_category["conditions"] = horror_category["conditions"].split(horror_marker, 1)[0].rstrip()
    system_prompt = document.get("systemPrompt", "").rstrip()
    if "【强化NSFW场景识别全局协议（仅用于原文场景识别" in system_prompt:
        system_prompt = system_prompt.split("\n\n【强化NSFW场景识别全局协议（仅用于原文场景识别", 1)[0].rstrip()
    document["systemPrompt"] = f"{system_prompt}\n\n{SYSTEM_RECALL_OVERRIDE}"
    body = json.dumps(
        {"content": json.dumps(document, ensure_ascii=False), "expectedRevision": 8},
        ensure_ascii=False,
    ).encode("utf-8")
    request = Request(
        f"{API}/api/templates/{TEMPLATE_ID}",
        data=body,
        headers={"Content-Type": "application/json"},
        method="PATCH",
    )
    with urlopen(request, timeout=20) as response:
        result = json.loads(response.read().decode("utf-8"))
    print(json.dumps({"templateId": TEMPLATE_ID, "revision": result.get("revision"), "status": response.status}, ensure_ascii=False))


if __name__ == "__main__":
    main()
