import data from "./petMaterialPresets.json";
import type { GenerationIntent } from "../../api/generation";

export interface MaterialPet {
  display_name: string; species: string; description: string;
  category_group: string; category: string; category_subtype: string; category_detail: string;
}
export interface MaterialPreset {
  group_id: string; group: string; category: string; category_label: string; label: string; examples: string;
  body_profile: string; movement: string; base_labels: string[]; recommended: string[];
  identity_focus: string; motion_rules: string; avoid_rules: string; quality_rules: string; action_details: Record<string, string>;
}
export interface MaterialAction { id: string; label: string; frames: number }
export const materialPresets = data.presets as Record<string, MaterialPreset>;
export const basicMaterialActions = [
  { id: "idle", label: "待机", frames: 6 }, { id: "running-right", label: "向右跑", frames: 8 },
  { id: "running-left", label: "向左跑", frames: 8 }, { id: "waving", label: "挥爪", frames: 4 },
  { id: "jumping", label: "跳一下", frames: 5 },
];
export const extendedMaterialActions = data.extendedActions.map(id => ({ id, label: (data.actionLabels as Record<string,string>)[id], frames: 8 }));
export function materialPresetId(pet: MaterialPet): string {
  for(const id of [pet.category_subtype,pet.category]) {
    if(materialPresets[id]) return id;
    const alias=(data.aliases as Record<string,string>)[id];
    if(alias && materialPresets[alias]) return alias;
  }
  const text=`${pet.display_name} ${pet.species} ${pet.category} ${pet.category_detail} ${pet.description}`.toLocaleLowerCase();
  const match=(data.inferenceRules as [string,string[]][]).find(([,words])=>words.some(word=>text.includes(word)));
  const id=match?.[0] || 'other';
  return materialPresets[id] ? id : (data.aliases as Record<string,string>)[id] || 'other';
}
export function presetFor(pet: MaterialPet): MaterialPreset { return materialPresets[materialPresetId(pet)] ?? materialPresets.other; }
/** 仅调整形态语义；基础素材的内部槽位、帧数和行序保持不变。 */
export function basicActionsFor(pet: MaterialPet): MaterialAction[] {
  const labels = presetFor(pet).base_labels;
  return basicMaterialActions.map((action, index) => ({ ...action, label: labels[index]?.trim() || action.label }));
}
export function recommendedMaterialActions(pet: MaterialPet): MaterialAction[] {
  const presetId = materialPresetId(pet), basic = basicActionsFor(pet);
  return presetFor(pet).recommended.map((label, index) => {
    const known = [...basic, ...extendedMaterialActions].find(action => action.label === label);
    return known ?? { id: `custom:preset-${presetId}-${index}`, label, frames: 8 };
  });
}
export function materialActionLabel(pet: MaterialPet, id: string, fallback = "") {
  return basicActionsFor(pet).find(action => action.id === id)?.label
    || fallback.trim() || recommendedMaterialActions(pet).find(action => action.id === id)?.label
    || extendedMaterialActions.find(action => action.id === id)?.label || "自定义动作";
}
/** 新建AI草稿尚未指定分类时，使用已有关键词规则推断，不继承默认犬类。 */
export function inferMaterialPresetFromDescription(description: string) {
  return materialPresetId({ display_name: "", species: "", description, category_group: "", category: "", category_subtype: "", category_detail: "" });
}
export function searchMaterialPresets(query: string, category?: string) {
  const text = query.trim().toLocaleLowerCase();
  return Object.entries(materialPresets).filter(([, p]) => (!category || p.category === category) && (!text || `${p.label} ${p.examples} ${p.body_profile}`.toLocaleLowerCase().includes(text)))
    .map(([id,p]) => ({ id, label: p.label, description: p.examples }));
}
export function materialIdentityContext(pet: MaterialPet) {
  const p = presetFor(pet);
  return `宠物名称：${pet.display_name || "这只宠物"}\n种类：${pet.species || "宠物"}\n形象分类：${p.group} / ${p.category_label} / ${p.label}（${p.examples}）\n细分特征：${pet.category_detail || p.body_profile}\n体态画像：${p.body_profile}\n分类动作方向：${p.movement}\n分类身份重点：${p.identity_focus}\n分类运动规则：${p.motion_rules}\n分类禁用规则：${p.avoid_rules}\n分类质量检查：${p.quality_rules}\n推荐扩展动作：${p.recommended.join("、")}\n用户描述：${pet.description || "请以用户上传的照片为身份依据。"}\n身份锁定：保留脸型、眼神、轮廓、身体比例、配饰、颜色分区和标志性材质，不重新设计角色。`;
}
export function materialActionDetail(pet: MaterialPet, id: string) {
  return presetFor(pet).action_details[id] || (data.basicPrompts as Record<string,string>)[id]
    || (data.actionDetails as Record<string,string>)[id] || "说明起始姿态、动作过程、结束姿态、是否循环、情绪与禁用元素；动作小而连贯，身份特征不变。";
}
const commonRules = "背景透明；工具不支持透明时使用纯色 #00FFFF。每格只有同一个主体，独立居中，不跨格、不重叠、不裁切。保持颜色、脸型、视觉体积、描边及脚底/接触点/漂浮中心基线一致。不要文字、编号、网格、阴影、地面、速度线、气泡或背景装饰。相邻帧连贯，首尾自然衔接。";
export const materialUsageGuide = "1. 先生成或上传主像素图，作为全部动作的身份基准。\n2. 制作基础动作时，向生图工具提供主像素图，再复制对应提示词。\n3. 单个动作修复和扩展同样保留原主形象。\n4. 输出横向动作条：每帧 192×208，高度 208，宽度为帧数×192。8 帧 1536×208；6 帧 1152×208；5 帧 960×208；4 帧 768×208。\n5. 逐帧检查同一角色、颜色、基线和连贯性，不能只看尺寸正确。\n6. 追蝴蝶只画宠物本体，目标由程序单独显示。\n7. 自定义动作说明起始、过程、结束、是否循环、情绪和禁用元素。\n8. 回到素材工具选择文件，必要时分格标准化；检查候选再确认导入。对外上传参考图片需要确认。";
export type MaterialTemplate = "identity" | "basic" | "repair" | "extension" | "guide";
export function buildMaterialPrompt(pet: MaterialPet, template: MaterialTemplate, actionId = "idle", label = "自定义动作", frames = 8, requirement = "") {
  if (template === "guide") return materialUsageGuide;
  const context = materialIdentityContext(pet);
  if (template === "identity") return `请依据用户提供的照片生成桌宠主像素形象。\n\n${context}\n\n输出单张完整全身形象，居中且留足边距，192×208 像素。像素风、清晰描边、扁平上色；不要写实、3D、厚涂或海报背景。\n${commonRules}`;
  if (template === "basic") return `请以提供的主像素图为唯一身份基准，分别生成以下五条基础动作；每条独立保存，不能拼成一张总图。未提供主形象时先准备主形象。\n\n${context}\n\n${basicActionsFor(pet).map((a,i) => `${i+1}. ${a.label}：${a.frames} 帧，${a.frames*192}×208 像素。${materialActionDetail(pet,a.id)}`).join("\n\n")}\n\n${commonRules}`;
  const known = basicActionsFor(pet).find(a => a.id === actionId) ?? recommendedMaterialActions(pet).find(a => a.id === actionId) ?? extendedMaterialActions.find(a => a.id === actionId);
  const count = known?.frames ?? Math.max(1, Math.min(8, Math.trunc(frames) || 8));
  const title = known?.label ?? (label.trim() || "自定义动作");
  const special = actionId === "chase-butterfly" ? "\n追逐专项：只画宠物本体，禁止把蝴蝶/昆虫/花草画入动作条。主体体量与分类移动动作一致，不能缩小主体给目标留位置。" : "";
  return `${template === "repair" ? "只修复这一行动作，不重做角色。" : "根据当前主像素图制作扩展动作。"}先提供主像素图，不只凭文字重画角色。\n\n${context}\n\n动作：${title}\n动作细节：${materialActionDetail(pet, actionId)}\n用户要求：${requirement.trim() || "温和、低幅度、适合桌面播放；按当前分类体态表现。"}\n精确输出：${count} 帧，单行横向动作条 ${count*192}×208 像素，每帧 192×208。使用自定义画布，不输出 1024×1024、海报或多张散图。\n${commonRules}${special}`;
}
export function materialGenerationIntent(pet: MaterialPet, template: MaterialTemplate, actionId: string, label: string, frames: number, requirement: string): GenerationIntent | undefined {
  if (template === "basic" || template === "guide") return undefined;
  const known = basicActionsFor(pet).find(a => a.id === actionId) ?? recommendedMaterialActions(pet).find(a => a.id === actionId) ?? extendedMaterialActions.find(a => a.id === actionId);
  return { prompt: buildMaterialPrompt(pet, template, actionId, label, frames, requirement), target: template === "identity" ? "identity" : "action", actionId: template === "identity" ? undefined : actionId, actionLabel: known?.label ?? label, frames: known?.frames ?? frames };
}
