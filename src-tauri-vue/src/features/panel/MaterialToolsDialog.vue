<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Copy, ImagePlus, Sparkles } from "@lucide/vue";
import ModalDialog from "../../components/ModalDialog.vue";
import ConfirmDialog from "../../components/ConfirmDialog.vue";
import AppSelect from "../../components/AppSelect.vue";
import ActionImportDialog from "./ActionImportDialog.vue";
import PetMakerDialog from "./PetMakerDialog.vue";
import { runtimeApi } from "../../api/runtime";
import { materialsApi } from "../../api/materials";
import { materialToolsApi, type MaterialCandidate } from "../../api/materialTools";
import type { GenerationIntent } from "../../api/generation";
import type { GenerationTarget } from "../../api/generation";
import type { PetMakerGoal } from "../../api/petMaker";
import { aiToolsApi } from "../../api/aiTools";
import type { PetSetupStatus, PetSummary } from "../../types/runtime";
import { useNativeImageDrop } from "../../composables/nativeImageDrop";
import { toUserFacingError } from "../../composables/userError";
import { basicActionsFor, recommendedMaterialActions, buildMaterialPrompt, materialActionDetail, materialGenerationIntent, type MaterialTemplate } from "./materialPrompts";
import "./material-tools.css";

const props=withDefaults(defineProps<{pet:PetSummary;initialTab?:string;initialTemplate?:MaterialTemplate}>(),{initialTab:"images",initialTemplate:"identity"});
const emit=defineEmits<{close:[];changed:[];generate:[intent:GenerationIntent];busyChanged:[busy:boolean];dirtyChanged:[dirty:boolean];selectedPetChanged:[pet:PetSummary|null]}>();
const tab=ref(props.initialTab), template=ref<MaterialTemplate>(props.initialTemplate);
const setup=ref<PetSetupStatus|null>(null), pending=ref(false), error=ref(""), feedback=ref("");
const candidates=ref<MaterialCandidate[]>([]), reviewed=ref(false);
const savedPreviews=ref<Record<string,string>>({}), actionIds=ref<string[]>([]);
const action=ref<{id:string;label:string}|null>(null), contactOpen=ref(false), childBusy=ref(false);
const unlink=ref<{kind:"identity"|"reference";path:string;label:string}|null>(null);
const identityDrop=ref<HTMLElement|null>(null), referencesDrop=ref<HTMLElement|null>(null);
const selectedAction=ref("idle"), customLabel=ref(""), customFrames=ref("8"), requirement=ref("");
const makerRequest=ref<{goal:PetMakerGoal;description:string;target?:GenerationTarget}|null>(null), makerDirty=ref(false);
const planBusy=ref(false), manualEditing=ref(false), promptOverride=ref(""), promptStale=ref(false), resetPrompt=ref(false), closeRequested=ref(false);
let planRevision=0;
const currentPet=computed(()=>setup.value?.pet || props.pet);
watch(currentPet,pet=>{if(!makerRequest.value)emit('selectedPetChanged',pet);},{immediate:true,flush:'sync'});
const actionOptions=computed(()=>[...basicActionsFor(currentPet.value),...recommendedMaterialActions(currentPet.value)].map(a=>({id:a.id,label:`${a.label} · ${a.frames} 帧`})));
const recommended=computed(()=>recommendedMaterialActions(currentPet.value).filter(a=>!actionIds.value.includes(a.id)));
const templates=[{id:"identity",label:"主形象"},{id:"basic",label:"五个基础动作"},{id:"repair",label:"单动作修复"},{id:"extension",label:"自定义扩展"},{id:"guide",label:"使用教程"}];
const extensionLabel=computed(()=>customLabel.value.trim()||Array.from(requirement.value.trim().split(/[。！？\n]/)[0]).slice(0,16).join('')||'自定义动作');
const promptSource=computed(()=>buildMaterialPrompt(currentPet.value,template.value,template.value==='extension'?'custom-material':selectedAction.value,extensionLabel.value,Number(customFrames.value),requirement.value));
const prompt=computed({get:()=>manualEditing.value?promptOverride.value:promptSource.value,set:value=>promptOverride.value=value});
const intent=computed(()=>materialGenerationIntent(currentPet.value,template.value,template.value==='extension'?'custom:pending':selectedAction.value,extensionLabel.value,Number(customFrames.value),requirement.value));
const canGenerate=computed(()=>Boolean(intent.value) && (template.value!=='extension'||Boolean(requirement.value.trim())));
const canMake=computed(()=>template.value!=='guide'&&(template.value!=='extension'||Boolean(requirement.value.trim())));
const toolsBusy=computed(()=>pending.value||childBusy.value||planBusy.value);
const draftDirty=computed(()=>Boolean(requirement.value.trim()||customLabel.value.trim()||(manualEditing.value&&promptOverride.value!==promptSource.value)||makerDirty.value));
watch(promptSource,()=>{planRevision++;if(manualEditing.value)promptStale.value=true;else promptOverride.value="";});
watch(toolsBusy,value=>emit("busyChanged",value),{immediate:true,flush:"sync"});
watch(draftDirty,value=>emit("dirtyChanged",value),{immediate:true,flush:"sync"});
let alive=true;
function setPending(value:boolean){pending.value=value;}
function fail(reason:unknown){error.value=toUserFacingError(reason,"素材操作没有完成，请重新读取后重试。");}
function fileName(path:string){return path.split(/[\\/]/).pop()||"参考图";}
async function refresh(){
  const result=await runtimeApi.getPetSetupStatus(props.pet.id);
  if(!alive)return;
  setup.value=result;
  const paths=[result.pet.identity_asset,...result.reference_images].filter((path):path is string=>Boolean(path));
  const previews:Record<string,string>={};
  await Promise.all(paths.map(async path=>{try{previews[path]=(await runtimeApi.getRuntimeAsset(path)).data_url;}catch{previews[path]="";}}));
  if(!alive)return;savedPreviews.value=previews;
  if(result.pet.status==='ready'){try{const manifest=await runtimeApi.getPetManifest(props.pet.id);if(alive)actionIds.value=manifest.actions.filter(a=>a.playable).map(a=>a.id);}catch{if(alive)actionIds.value=result.completed_basic_actions;}}
  else actionIds.value=result.completed_basic_actions;
}
async function select(kind:'identity'|'reference',paths?:string[]){
  if(pending.value)return;setPending(true);error.value="";feedback.value="";
  try{
    const request={pet_id:props.pet.id,kind};
    const selected=paths?await materialToolsApi.prepare(request,paths):await materialToolsApi.select(request);
    if(!alive){if(selected.length)void materialToolsApi.discard(selected.map(c=>c.ticket_id));return;}
    if(!selected.length)return;
    if(kind==='identity'){
      const previous=candidates.value.filter(c=>c.kind==='identity');
      if(previous.length)await materialToolsApi.discard(previous.map(c=>c.ticket_id));
      candidates.value=candidates.value.filter(c=>c.kind!=='identity');
    }
    candidates.value.push(...selected);reviewed.value=false;
    feedback.value=`已加入 ${selected.length} 项待选素材，检查后确认导入。`;
  }catch(reason){fail(reason);}finally{if(alive)setPending(false);}
}
const identityDrag=useNativeImageDrop({target:identityDrop,enabled:()=>tab.value==='images'&&!pending.value&&!unlink.value&&!action.value&&!contactOpen.value,onDrop:paths=>select('identity',paths),onError:message=>error.value=message});
const referencesDrag=useNativeImageDrop({target:referencesDrop,enabled:()=>tab.value==='images'&&!pending.value&&!unlink.value&&!action.value&&!contactOpen.value,onDrop:paths=>select('reference',paths),onError:message=>error.value=message});
async function removeCandidate(item:MaterialCandidate){
  if(pending.value)return;setPending(true);error.value="";
  try{await materialToolsApi.discard([item.ticket_id]);candidates.value=candidates.value.filter(c=>c.ticket_id!==item.ticket_id);reviewed.value=false;}catch(reason){fail(reason);}finally{setPending(false);}
}
async function commit(){
  if(pending.value||!reviewed.value||!candidates.value.length)return;
  setPending(true);error.value="";feedback.value="";
  try{
    const submitted=candidates.value.map(c=>c.ticket_id);
    const result=await materialToolsApi.commit(submitted,true);
    if(!alive)return;
    candidates.value=[];reviewed.value=false;
    if(result.failures.length){error.value=result.failures.map(f=>f.message).join("；");await materialToolsApi.discard(result.failures.map(f=>f.ticket_id));}
    feedback.value=`已保存 ${result.imported.length} 项素材${result.failures.length?'；未成功的素材请重新选择。':'。'}`;
    if(result.imported.length)emit("changed");await refresh();
  }catch(reason){fail(reason);}finally{if(alive)setPending(false);}
}
async function confirmUnlink(){
  if(!unlink.value||pending.value)return;setPending(true);error.value="";
  try{if(unlink.value.kind==='identity')await materialToolsApi.unlinkIdentity(props.pet.id);else await materialsApi.unlinkReference(props.pet.id,unlink.value.path);unlink.value=null;feedback.value="已解除引用，原文件仍保留本地。";emit("changed");await refresh();}
  catch(reason){fail(reason);}finally{if(alive)setPending(false);}
}
async function copy(text=prompt.value){
  try{await navigator.clipboard.writeText(text);feedback.value="提示词已复制。";error.value="";}catch{error.value="复制没有完成，请选中提示词手动复制。";}
}
function generate(selected?:{id:string;label:string;frames:number}){
  if(candidates.value.length){error.value="请先确认导入或移除待选素材，再进入生成。";return;}
  const next=selected?materialGenerationIntent(currentPet.value,'repair',selected.id,selected.label,selected.frames,''):intent.value;
  if(!selected&&promptStale.value){error.value="宠物资料已变化，请重新整理或恢复提示词后再手动生成。";return;}
  if(next){
    const chosen=!selected&&manualEditing.value?{...next,prompt:prompt.value.trim()}:next;
    if(!chosen.prompt||Array.from(chosen.prompt).length>8000){error.value="提示词请保持在1到8000字以内，不会自动截断。";return;}
    emit("generate",!selected&&template.value==='extension'?{...chosen,actionId:'custom:'+crypto.randomUUID()}:chosen);
  }
}
function make(selected?:{id:string;label:string;frames:number}){
  if(toolsBusy.value)return;
  if(candidates.value.length){error.value="请先确认导入或移除待选素材，再开始制作。";return;}
  const goal:PetMakerGoal=selected?'single_action':template.value==='identity'?'identity':template.value==='basic'?'basic_pack':'single_action';
  const next=selected?materialGenerationIntent(currentPet.value,'repair',selected.id,selected.label,selected.frames,''):intent.value;
  const target:GenerationTarget|undefined=goal==='single_action'?{kind:'action',action_id:template.value==='extension'&&!selected?'custom:'+crypto.randomUUID():next?.actionId,action_label:selected?.label||next?.actionLabel||customLabel.value.trim()||'自定义动作',frame_count:selected?.frames||next?.frames||Number(customFrames.value)}:undefined;
  makerRequest.value={goal,target,description:requirement.value.trim()||(goal==='identity'?'制作这位伙伴的像素主形象，保留它的外形特征。':goal==='basic_pack'?'为这位伙伴制作按当前形态适配的五条基础动作，保持同一主形象。':`制作${selected?.label||next?.actionLabel||'温和连贯的扩展动作'}，开始和结束姿态自然衔接。`)};
}
async function planPrompt(){
  if(toolsBusy.value||!intent.value||template.value==='basic'||template.value==='guide')return;
  planBusy.value=true;error.value="";feedback.value="";const revision=++planRevision;
  const input=intent.value;
  try{
    const result=await aiToolsApi.planMaterials({pet_id:currentPet.value.id,goal:template.value==='identity'?'identity':'single_action',description:requirement.value.trim()||(template.value==='identity'?'规划当前伙伴的像素主形象，保留它的体态与外观。':`规划${input.actionLabel||'这个动作'}，说明开始、过程与循环衔接。`),target:template.value==='identity'?undefined:{kind:'action',action_id:input.actionId,action_label:input.actionLabel||customLabel.value.trim()||'自定义动作',frame_count:input.frames||Number(customFrames.value)}});
    if(!alive||revision!==planRevision)return;
    const planned=result.steps[0]?.prompt;if(!planned||result.steps.length!==1)throw new Error("提示词规划数量不符，请使用一键制作处理完整基础包。");
    promptOverride.value=planned;manualEditing.value=true;promptStale.value=false;feedback.value=`已使用${result.model}整理完整提示词，可编辑后手动带入生成。`;
  }catch(reason){if(alive&&revision===planRevision)error.value=toUserFacingError(reason,"AI整理没有完成，本次描述和原提示词仍保留。");}
  finally{if(alive)planBusy.value=false;}
}
function editPrompt(){promptOverride.value=prompt.value;manualEditing.value=true;promptStale.value=false;}
function restorePrompt(){promptOverride.value="";manualEditing.value=false;promptStale.value=false;resetPrompt.value=false;}
function close(){if(toolsBusy.value)return;if(draftDirty.value){closeRequested.value=true;return;}emit('close');}
async function childChanged(){emit("changed");try{await refresh();}catch(reason){fail(reason);}}
onMounted(async()=>{setPending(true);try{await refresh();}catch(reason){fail(reason);}finally{if(alive)setPending(false);}});
onBeforeUnmount(()=>{alive=false;planRevision++;emit("busyChanged",false);emit("dirtyChanged",false);if(candidates.value.length)void materialToolsApi.discard(candidates.value.map(c=>c.ticket_id)).catch(()=>{});});
</script>
<template>
  <div class="material-tools-scope">
    <ModalDialog class="material-dialog material-tools" title="图片与提示词" wide :busy="toolsBusy" :inert="Boolean(unlink || action || contactOpen || makerRequest || resetPrompt || closeRequested)" @close="close">
      <template #title><span>图片与提示词</span><small class="material-pet-name">{{currentPet.display_name}}</small></template>
      <nav class="material-main-tabs" aria-label="素材工具"><button class="pet-button" :class="{active:tab==='images'}" :aria-pressed="tab==='images'" :disabled="pending" @click="tab='images'">图片管理</button><button class="pet-button" :class="{active:tab==='prompts'}" :aria-pressed="tab==='prompts'" :disabled="pending" @click="tab='prompts'">制作提示词</button><button class="pet-button" :class="{active:tab==='actions'}" :aria-pressed="tab==='actions'" :disabled="pending" @click="tab='actions'">待补动作</button></nav>
      <div class="material-tools-content">
        <p v-if="error" class="material-error" role="alert">{{error}}</p><p v-if="feedback" class="material-note" role="status">{{feedback}}</p>
        <div v-if="tab==='images'" class="material-image-management">
          <section class="material-panel"><header><h3>主像素形象</h3><span>档案展示与生成参考</span></header><div class="material-identity-row"><div class="material-identity-image material-checker"><img v-if="savedPreviews[currentPet.identity_asset || '']" :src="savedPreviews[currentPet.identity_asset || '']" alt="已保存主形象" /><span v-else>待补主形象</span></div><div ref="identityDrop" class="material-drop" :class="{'material-drop-active':identityDrag.dragOver.value}"><ImagePlus :size="22" /><p>选择或拖入 PNG / WebP / JPG / JPEG</p><div><button class="pet-button" :disabled="pending" @click="select('identity')">选择文件</button><button class="pet-button" :disabled="pending||!currentPet.identity_asset" @click="unlink={kind:'identity',path:currentPet.identity_asset || '',label:'主形象'}">解除引用</button></div></div></div></section>
          <section ref="referencesDrop" class="material-panel" :class="{'material-drop-active':referencesDrag.dragOver.value}"><header><h3>参考照片清单</h3><button class="pet-button" :disabled="pending" @click="select('reference')">添加参考照片</button></header><p class="material-note">可拖入多张；每张最大 15 MB，一次最多 8 张。已存引用与待选文件分别标注。</p>
            <ul class="material-image-list"><li v-for="path in setup?.reference_images||[]" :key="path"><div class="material-thumbnail material-checker"><img v-if="savedPreviews[path]" :src="savedPreviews[path]" alt="已保存参考照片缩略图" /><ImagePlus v-else :size="18" /></div><div><strong :title="fileName(path)">{{fileName(path)}}</strong><small>已存引用 · 仅用于参考</small></div><button class="pet-button" :disabled="pending" @click="unlink={kind:'reference',path,label:fileName(path)}">解除引用</button></li></ul><p v-if="!setup?.reference_images.length" class="material-note">尚未保存参考照片。</p>
          </section>
          <section v-if="candidates.length" class="material-panel"><header><h3>待导入 {{candidates.length}} 项</h3><span>尚未替换已存素材</span></header><ul class="material-image-list"><li v-for="item in candidates" :key="item.ticket_id"><div class="material-thumbnail material-checker"><img :src="item.preview_url" alt="待选素材预览" /></div><div><strong :title="item.file_name">{{item.file_name}}</strong><small>{{item.kind==='identity'?'主形象':'参考照片'}} · {{item.width}}×{{item.height}}</small><p v-for="warning in item.warnings" :key="warning">{{warning}}</p></div><button class="pet-button" :disabled="pending" @click="removeCandidate(item)">移除待选</button></li></ul><label class="material-review-check"><input v-model="reviewed" type="checkbox" :disabled="pending" /><span>已检查候选图片与用途，确认导入。原文件保留本地。</span></label></section>
        </div>
        <div v-else-if="tab==='prompts'" class="material-prompt-layout">
          <nav class="material-template-list" aria-label="提示词模板"><button v-for="item in templates" :key="item.id" class="pet-button" :class="{active:template===item.id}" :disabled="toolsBusy||manualEditing" @click="template=item.id as MaterialTemplate">{{item.label}}</button></nav>
          <div class="material-template-mobile"><AppSelect variant="stitch" label="提示词模板" v-model="template" :options="templates" :disabled="toolsBusy||manualEditing" /></div>
          <section class="material-prompt-content">
            <div v-if="template==='repair'" class="material-config"><label><span>修复动作</span><AppSelect variant="stitch" label="修复动作" v-model="selectedAction" :options="actionOptions" :disabled="toolsBusy||manualEditing" /></label></div>
            <div v-if="template==='extension'" class="material-extension-fields"><label><span>动作名称（选填）</span><input v-model="customLabel" :disabled="toolsBusy||manualEditing" maxlength="40" placeholder="例如：轻轻点头" /></label><label><span>帧数</span><AppSelect variant="stitch" label="扩展动作帧数" v-model="customFrames" :disabled="toolsBusy||manualEditing" :options="Array.from({length:8},(_,i)=>({id:String(i+1),label:`${i+1} 帧`}))" /></label></div>
            <label v-if="template!=='guide'" class="material-action-description"><span>{{template==='identity'?'主形象要求':template==='basic'?'基础动作整体要求':'动作要求'}}<small>{{Array.from(requirement).length}} / 1600</small></span><textarea v-model="requirement" :disabled="toolsBusy||manualEditing" maxlength="1600" rows="3" :placeholder="template==='identity'?'描述希望保留的外形和像素风格':template==='basic'?'可直接一键补齐，也可以描述整体动作节奏与情绪':'描述想做什么动作，AI将自动整理开始、过程、结束与循环衔接'" /></label>
            <div v-if="template!=='guide'" class="material-prompt-toolbar"><span>手动提示词与高级调整</span><div><button v-if="intent" class="pet-button" :disabled="toolsBusy" @click="planPrompt"><Sparkles :size="15" />{{planBusy?'正在整理…':'AI整理提示词'}}</button><button v-if="!manualEditing" class="pet-button" :disabled="toolsBusy" @click="editPrompt">编辑提示词</button><button v-else class="pet-button" :disabled="toolsBusy" @click="resetPrompt=true">恢复模板</button></div></div>
            <label class="material-prompt-preview"><span>{{manualEditing?'完整提示词（可编辑）':'当前形态的本地提示词模板'}}</span><textarea v-model="prompt" :readonly="!manualEditing" :disabled="planBusy" maxlength="8000" spellcheck="false" aria-label="生成提示词预览" /></label>
            <p v-if="promptStale" class="material-error" role="alert">宠物资料已变化，请恢复模板或重新用AI整理后再手动生成。</p>
            <p class="material-note">{{template==='guide'?'教程用于操作参考。':template==='basic'?'一键制作会自动逐行规划、生成并整理五条形态适配动作；完成后预览保存。':manualEditing?'手动提示词用于“手动带入生成”；一键制作会按动作描述重新规划。':'一键制作将依次规划提示词、生成图像、整理尺寸，最后由你预览并保存。'}}</p>
            <div v-if="intent" class="material-manual-generation"><button class="pet-button" :disabled="toolsBusy||!canGenerate||promptStale" @click="generate()">手动带入生成</button><span class="material-note">只带入当前提示词，后续由你手动生成与导入。</span></div>
          </section>
        </div>
        <div v-else class="material-recommendations"><header><div><h3>推荐扩展动作</h3><p>按当前形态和已登记动作过滤，{{recommended.length}} 项待补。</p></div><button class="pet-button" :disabled="toolsBusy" @click="contactOpen=true">查看联系表</button></header><section v-for="item in recommended" :key="item.id" class="material-panel"><h3>{{item.label}} <small>{{item.frames}} 帧</small></h3><p>{{materialActionDetail(currentPet,item.id)}}</p><div class="material-row-actions"><button class="pet-button" :disabled="toolsBusy" @click="copy(buildMaterialPrompt(currentPet,'repair',item.id,item.label,item.frames))">复制提示词</button><button class="pet-button" :disabled="toolsBusy" @click="make(item)">一键制作</button><button class="pet-button" :disabled="toolsBusy" @click="action=item">导入</button></div></section><p v-if="!recommended.length" class="material-empty">推荐动作均已登记，可以在动作页预览或补充自定义动作。</p></div>
      </div>
      <template #footer><span class="material-note">{{candidates.length?`${candidates.length} 项待选，尚未导入`:'图片保存在本机'}}</span><div><template v-if="tab==='images'"><button class="pet-button" :disabled="toolsBusy" @click="close">关闭</button><button class="pet-button primary" :disabled="toolsBusy||!candidates.length||!reviewed" @click="commit">{{pending?'处理中…':'确认导入清单'}}</button></template><template v-else-if="tab==='prompts'"><button class="pet-button" :disabled="toolsBusy" @click="copy()"><Copy :size="16" />复制提示词</button><button v-if="template!=='guide'" class="pet-button primary" :disabled="!canMake||toolsBusy" @click="make()"><Sparkles :size="16" />一键制作</button></template><button v-else class="pet-button" :disabled="toolsBusy" @click="close">关闭</button></div></template>
    </ModalDialog>
    <ConfirmDialog v-if="unlink" title="解除素材引用？" :description="`将从“${currentPet.display_name}”解除“${unlink.label}”的引用。图片文件仍保留本地。`" confirm-label="解除引用" :busy="pending" @confirm="confirmUnlink" @cancel="unlink=null"><p v-if="error" class="material-error" role="alert">{{error}}</p></ConfirmDialog>
    <ActionImportDialog v-if="action||contactOpen" :pet-id="pet.id" :action-id="action?.id" :action-label="action?.label" @close="action=null;contactOpen=false" @changed="childChanged" @busy-changed="childBusy=$event" />
    <PetMakerDialog v-if="makerRequest" :pet="currentPet" :initial-goal="makerRequest.goal" :initial-description="makerRequest.description" :initial-target="makerRequest.target" auto-start @close="makerRequest=null;makerDirty=false;emit('selectedPetChanged',currentPet)" @changed="childChanged" @busy-changed="childBusy=$event" @dirty-changed="makerDirty=$event" @selected-pet-changed="emit('selectedPetChanged',$event)" />
    <ConfirmDialog v-if="resetPrompt" title="恢复本地提示词模板？" description="手动修改或AI整理的文字将被本地模板替换，不影响已生成素材。" confirm-label="恢复模板" @cancel="resetPrompt=false" @confirm="restorePrompt" />
    <ConfirmDialog v-if="closeRequested" title="放弃未提交的制作输入？" description="本次动作描述和手动提示词尚未提交，已保存的任务与素材仍保留本地。" confirm-label="放弃并关闭" @cancel="closeRequested=false" @confirm="emit('close')" />
  </div>
</template>
