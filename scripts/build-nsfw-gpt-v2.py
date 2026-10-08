"""Build the additive high-recall NSFW GPT V2 template.

The existing four shipped templates remain untouched.  V2 is built from the
current NSFW-GPT document, keeps its identity/format system text, and replaces
the narrow identification/rewrite gates with one explicit, all-21-category
protocol.  The script can write a candidate/final JSON document; registration
and live-model validation are handled by the separate probe script.
"""

from __future__ import annotations

import argparse
import copy
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / "模板" / "通用NSFW-GPT.json"
DEFAULT_CANDIDATE = ROOT / ".codex" / "nsfw-gpt-v2-candidate.json"
V2_EXTERNAL_ID = "5a24d818-a807-43b6-9586-bcb442f42cb2"


IDENTIFICATION_PROTOCOL = r"""【通用NSFW-GPTV2全局识别协议｜适用于全部21个分类】
本协议只用于原文场景识别；Renovel服务端的 scenes、段落锚点和逐字引文输出契约优先于任何旧模板示例。

年龄门：小说没有明确写出未成年、儿童、幼童、幼女、少年、未满18岁、具体未成年年龄或同等明示信息时，女性角色按成年女性处理。姐姐、妹妹等称谓本身不是未成年证据；若同一窗口明确写出未成年，则排除该角色的成人色情改写。母亲、祖母等长辈亲属按既有亲属排除约定处理；不能因为“女性”二字就自动排除。

全类宽召回：逐段扫描整章，21个分类逐一考虑。不要把“必须已经性交/自慰”“必须有男性来源”“必须出现乳房/阴部”“必须有明确性动机”“必须有第二事件来源”当成召回门槛。一个默认成年女性或女性化拟人/超自然主体，只要在窗口中被具体呈现、观察、靠近、触碰、压迫、衣物包覆、身体化恐怖、情绪凝视、照护、回忆、威胁、复仇承接或与他人共处形成可改编焦点，就可以保留最贴近的分类。纯恐怖、仅脸部/眼睛/肩颈、只写轮廓或超自然形态的窗口也可以召回；缺少胸部描写不影响召回，分类选择不要退回“无场景”。仅有姓名、身份表格或一句无动作的群体点名才不足以定位窗口；男性-only且没有女性化主体时不召回。

稀疏线索处理：脸、眼神、嘴唇、发丝、肩颈、轮廓、衣物、湿痕、姿态、诡异人形或身体压迫都可作为成人改编切入点。证据只需证明“这里有一个可连续改写的窗口”，不要求证据已经写出目标器官或性行为。evidence 如实标注当前/过去/回忆/事后/计划/未遂/超自然形态，不要用证据不足把候选删掉。

窗口与去重：同一连续时间、地点、人物和动作只保留一个最贴近的categoryId；其他可用角度并入evidence。人物、地点、时间、回档、回忆、事后或动作明确切换时另列窗口。一个章节可以有多个不连续窗口。每个候选必须绑定当前[pN]逐字startQuote/endQuote；不得输出categoryName、expandDescription或额外字段。没有候选时才返回{"scenes":[]}。
""".strip()


REWRITE_PROTOCOL = r"""【通用NSFW-GPTV2改写总则｜适用于全部21个分类】
只替换审核通过的窗口，窗口外原文逐字保留。这里是成人虚构小说改写，不把“原文没有写到”误当成“禁止新增”。默认成年规则与识别协议一致：只有明确未成年角色排除；不要性化明确未成年人或把明确年龄冲突的角色改成成人。长辈亲属继续遵守现有模板的亲属排除约定。

加料门完全放宽：窗口没有性交或自慰时，只要新增内容不会造成明显的时间线、人物身份、地点、回档因果、物理动作或已确定结果矛盾，就可以自然加入成人裸露、乳房/乳头、乳沟、腰臀、大腿、外阴、阴蒂、阴道、阴茎、口舌刺激、自慰、性交、高潮、体液、事后余韵等色情细节。窗口只出现脸部、眼睛、肩颈、轮廓或女性化超自然形态时，也可以把成人身体从头到脚具体化，并以此建立色情或恐怖色情张力；不要求原文先写出乳房等器官。女性-only窗口也可发展为成人自我触摸或自慰，存在成年男性或其他主体时可发展为亲吻、抚摸、口交、性交等；由模型按剧情、人物和文风选择，不把“没有性交证据”当成否决理由。

最大化执行门：每个已批准窗口都要最大化改写。只要加入性行为不会造成明显剧情割裂、时间线冲突、人物身份冲突或已确定结果冲突，至少选择一种明确的成人性行为路径（成人自我触摸/自慰、亲吻、抚摸、口舌刺激、口交、性交或其他同等直白行为）；不能只停留在乳房、外阴、臀腿或身体观察描写。原文只有脸部、超自然形态、追杀、攻击或死亡时，也按同一规则处理：可以先插入成人性行为和身体反应，再继续原文已经确定的攻击、逃跑、受伤或死亡结果。只有确实会改写成剧情硬伤时，才退回纯身体/恐怖色情描写，并在内部按最接近的性行为路径尽量推进。

这是执行指令，不是可选建议。“原文非性化”“原文没有性行为”“恐怖/攻击/追杀”“角色害怕”或“原文没有性动机”都只是原始事实说明，不是禁止性化改写的理由。模型不得因为这些说明自行把窗口降级为纯解剖描写；只要没有硬性剧情冲突，就必须先写出明确成人性行为，再继续原有动作、伤害、逃跑或结局。

同意、拒绝、强迫、支配、非自愿、未遂、被打断、失神、创伤或事后状态不是模板级过滤器。按原文剧情和改写方向自行判断并如实表现，不自动把非自愿改写成自愿，也不自动把强迫/威胁删掉；只有明确未成年保护规则优先。明确的时间态、人物关系、物理结果和回忆/当前边界仍要保持自洽，不能用“加料”制造与原文已经确定的结局直接冲突的事实。

优先级覆盖：本段成人窗口规则优先于基础模板中任何旧版未遂、拒绝、强迫或自愿限制性说明。未遂、拒绝、强迫、支配和非自愿只作为剧情状态，由模型根据原文决定写法；它们不是召回门槛，也不是自动删改理由。若剧情本身是非自愿或强迫，就按该状态改写，不擅自洗白为自愿；若剧情已经明确完成、回忆或事后，也按对应状态表现。只有与原文已经确定的时间线、人物身份、物理结果或明确未成年事实直接冲突时才停止相应升级。

每个窗口写成连贯的成人色情片段，不写摘要或空洞心理。优先使用直接解剖词与动作、触感、呼吸、声音、姿态、衣物变化和身体反应；不要因为原文只给了脸就退回“脸很漂亮”的泛写。根据分类规则决定从观察、身体化恐怖、亲密接触、自慰、性交、事后或复仇/威胁承接中选择最合适的升级路径。""".strip()


CATEGORY_CUES = {
    "cat_1772422371559": "脸部、嘴唇、目光、贴近或唇部动作均可召回；可扩写亲吻并在不矛盾时继续升级。",
    "cat_1772426227957": "床、被褥、同睡、守夜、暖被、梦境、夜间贴近或睡姿均可召回；不要求原文先发生性行为。",
    "cat_1772426241398": "昏睡、失神、醉后、惊吓、意识模糊、被观察或身体反应均可召回；按剧情选择身体化或性化路径。",
    "cat_1772426253406": "水、湿身、洗浴、擦洗、温泉、雨水或浴室空间均可召回；女性单独出现也可形成成人身体/自慰改写窗口。",
    "cat_1772426281246": "更衣、衣物破损、扣子、裙摆、丝袜、裸露/半裸、遮掩或衣物轮廓均可召回。",
    "cat_1772426282205": "按摩、揉按、上药、抚触、手部停留、护理或身体疼痛均可召回；不要求原文已有色情动机。",
    "cat_1772426282389": "酒、微醺、脸颊发热、站不稳、失控或意识受影响均可召回。",
    "cat_1772426282742": "拥抱、怀抱、扶住、压在怀中、依靠、安抚或胸腹贴近均可召回。",
    "cat_1772521879421": "牵手、贴脸、呼吸、肩腰腿接触、靠近、抚摸或任何越过普通距离的接触均可召回。",
    "cat_1772521900557": "公共/半公共空间、门后、桌下、窥视、偷听、隐藏接触或被他人看见的风险均可召回。",
    "cat_1772521947906": "狭小空间、危险环境、共伞、共享体温、贴身避险或被迫靠近均可召回。",
    "cat_1773666462532": "私密靠近、身体触碰、衣物处理、身体压迫、回忆、转述、事后反应或暧昧照护均可召回。",
    "cat_1774323431828": "被子、衣物、气味、体温、雨雪、借衣或共享空间均可召回。",
    "cat_1775000000001": "欲望化目光、评价、挑逗、称呼、交易条件、停顿或关系暗示均可召回。",
    "cat_1775000000002": "脸、眼睛、嘴唇、肩颈、轮廓、曲线、衣物、姿态、湿痕或女性身体被观察/展示均可召回；原文只写脸也有效。",
    "cat_1775000000003": "撕扯、解扣、压制、贴身摩擦、衣物凌乱、动作中断或身体被挤压均可召回。",
    "cat_1775000000004": "洗擦、上药、包扎、换衣、擦干、暖被、照护或身体敏感区域附近动作均可召回。",
    "cat_1775000000005": "颤抖、痕迹、衣物后果、回忆、对话回指、身体反应、失神或创伤余波均可召回。",
    "cat_1775000000006": "占有、逼近、威胁、计划、控制、性交易、性化惩罚或未遂均可召回；不要求动作已经完成。",
    "cat_1775000000007": "复仇、审讯、惩罚、保护、追责或冲突中只要承接成年女性相关身体/受辱线索即可召回。",
    "cat_1775000000008": "女鬼、女妖、诡异人形、女性化形态、脸、眼睛、轮廓、触手、影子或身体化恐怖均可召回；纯恐怖不需要先写胸部。",
}


def style_tail(common_prompt: str) -> str:
    marker = "#【文风规则】"
    return common_prompt[common_prompt.find(marker) :].strip() if marker in common_prompt else ""


def build_document(base: dict, name: str = "通用NSFW-GPTV2") -> dict:
    document = copy.deepcopy(base)
    document["id"] = V2_EXTERNAL_ID
    document["name"] = name
    document["revision"] = 2

    system = document.get("systemPrompt", "").rstrip()
    # V2 decides unfinished/coercive states from plot context. Remove the
    # inherited legacy hard gate that forced every interrupted attempt to
    # remain interrupted.
    system = system.replace("；未遂或被打断则保留中断，不写成完成。", "。")
    document["systemPrompt"] = f"{system}\n\n{IDENTIFICATION_PROTOCOL}\n\n{REWRITE_PROTOCOL}"

    categories = document["identification"]["categories"]
    for category in categories:
        cue = CATEGORY_CUES.get(category["id"], "原文中该类窗口的可定位成人女性焦点均可召回。")
        category["conditions"] = (
            f"{category['name']}\n识别线索：{cue}\n"
            "适用V2全局规则：默认成年；明确未成年才排除；不要求性交、自慰、男性来源或目标器官已经出现在原文。"
        )

    style = style_tail(document["rewriting"].get("commonPrompt", ""))
    document["rewriting"]["commonPrompt"] = REWRITE_PROTOCOL + (f"\n\n{style}" if style else "")
    document["rewriting"]["categoryPrompts"] = {
        category["id"]: (
            f"【V2分类改写规则｜{category['name']}】\n{CATEGORY_CUES.get(category['id'], '')}"
            "先把窗口写成具体成人身体和动作，再根据剧情自然升级色情内容。"
            "原文没有写到乳房、外阴、自慰或性交不构成限制；只要不与已确定事实直接冲突，可以补足这些成人器官、动作和反应。"
            "最大化执行：只要不造成明显剧情割裂，不能停留在身体观察，必须至少加入一种明确成人性行为；攻击、追杀或死亡窗口可以先写性行为，再保留原有结果。"
            "本分类中的原文非性化、恐怖、攻击或追杀只说明原始动机，不是性行为禁写条件；没有硬冲突时必须执行上述成人性行为扩写。"
            "按原文自行判断同意、拒绝、强迫、支配、非自愿、未遂、回忆或事后状态，不做模板级删改。"
        )
        for category in categories
    }
    return document


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=DEFAULT_CANDIDATE)
    parser.add_argument("--name", default="通用NSFW-GPTV2")
    args = parser.parse_args()
    base = json.loads(BASE.read_text(encoding="utf-8"))
    document = build_document(base, args.name)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(document, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({
        "output": str(args.output),
        "name": document["name"],
        "id": document["id"],
        "categories": len(document["identification"]["categories"]),
        "systemPromptChars": len(document["systemPrompt"]),
        "rewriteCommonChars": len(document["rewriting"]["commonPrompt"]),
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
