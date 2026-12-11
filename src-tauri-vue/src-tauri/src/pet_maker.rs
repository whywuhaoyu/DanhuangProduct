//! 用户明确发起的制作任务：规划、真实生图、既有规范化及人工验收后的导入。
use crate::{ai_tools, commands::AppState, content, features, generation::{self, GenerationInput, GenerationPreferences, GenerationTarget}, models::CommandError, runtime::{action_label_for_pet, validate_pet_id, RuntimeStore}};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::PathBuf, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, OnceLock}, time::{SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

type ResultCommand<T> = Result<T, CommandError>;
const BASIC: &[(&str,u32)] = &[("idle",6),("running-right",8),("running-left",8),("waving",4),("jumping",5)];
const CONFIRM_SECONDS: u64 = 600;
static RUNNING: AtomicBool = AtomicBool::new(false);
static ACTIVE: OnceLock<Mutex<HashMap<String,Arc<AtomicBool>>>> = OnceLock::new();
static SESSION_ID: OnceLock<String> = OnceLock::new();
const IMPORT_PATH_MARKER: &str = "@maker-import-path";
#[cfg(test)]
thread_local! { static FAIL_NEXT_SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn default_true() -> bool { true }

#[derive(Clone, Deserialize)]
pub struct PetMakerInput {
    pub pet_id: String,
    pub goal: String,
    pub description: String,
    pub target: Option<GenerationTarget>,
    #[serde(default)]
    pub selected_actions: Option<Vec<String>>,
}
#[derive(Clone, Deserialize)]
pub struct PetMakerStepPatch {
    pub step_id: String,
    pub prompt: Option<String>,
    pub negative_prompt: Option<String>,
    pub enabled: Option<bool>,
}
#[derive(Clone, Serialize)]
pub struct PetMakerStepProgress {
    pub step_id: String,
    pub label: String,
    pub status: String,
    pub enabled: bool,
    pub error: String,
}
#[derive(Clone, Serialize)]
pub struct PetMakerProgressEvent {
    pub job_id: String,
    pub status: String,
    pub current_step: String,
    pub progress_percent: u8,
    pub message: String,
    pub error: String,
    pub error_code: String,
    pub planned: bool,
    pub steps: Vec<PetMakerStepProgress>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PetMakerStep {
    pub step_id:String, pub label:String, pub status:String, pub target:GenerationTarget,
    pub prompt:String,
    #[serde(default)] pub negative_prompt:String,
    #[serde(default = "default_true")] pub enabled:bool,
    pub preview_url:String, pub width:u32, pub height:u32, pub warnings:Vec<String>, pub error:String,
    #[serde(default)] pub quality_badges:Vec<String>,
    #[serde(default)] pub original_preview_url:String,
    #[serde(default)] pub durations:Vec<u64>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PetMakerJob {
    pub id:String, pub pet_id:String, pub goal:String, pub description:String, pub status:String,
    pub steps:Vec<PetMakerStep>, pub current_step:String, pub error:String,
    #[serde(default)] pub error_code:String,
    pub message:String,
    pub provider_id:String, pub model:String, pub image_provider:String, pub image_model:String,
    pub external:bool, pub reference_included:bool, pub required_confirmations:u32, pub completed_confirmations:u32,
    #[serde(default)] pub session_scope_authorized:bool,
    #[serde(default)] pub planned:bool,
    #[serde(default)] pub progress_percent:u8,
    pub expires_in_seconds:u64, pub created_at:String, pub updated_at:String,
    #[serde(default)] pub reference_preview_url:String,
    pub image_request_count:u32, pub text_destination:Option<String>, pub image_destination:Option<String>,
    pub retry_step_id:Option<String>, pub reference_kind:Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct StoredStep {
    view:PetMakerStep, candidate_id:Option<String>, processed_id:Option<String>,
    candidate_hash:Option<String>, processed_hash:Option<String>,
    #[serde(default)] retry_seed:Option<u32>,
}
#[derive(Clone, Serialize, Deserialize)]
struct ImportIntent {
    step_id:String, candidate_id:String, candidate_hash:String, pixels_hash:String,
    before_pet_hash:String, expected_pet_hash:String, target:GenerationTarget,
    asset_path:String, atlas_inputs:Vec<(String,String)>,
    #[serde(default)] intermediate_pet_hash:Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct StoredJob {
    id:String, pet_id:String, goal:String, description:String, status:String, steps:Vec<StoredStep>,
    current_step:String, error:String, message:String, provider_id:String, model:String,
    preferences:GenerationPreferences, reference_id:Option<String>, reference_asset:String, reference_asset_hash:String,
    pet_hash:String, configuration_hash:String, ai_revision:u64, confirmation_count:u32, expires:u64,
    #[serde(default)] session_id:String,
    #[serde(default)] import_intent:Option<ImportIntent>,
    #[serde(default)] accepted_identity_hash:Option<String>,
    #[serde(default)] retry_step_id:Option<String>,
    #[serde(default)] text_destination:Option<String>,
    #[serde(default)] reference_snapshot_hash:Option<String>,
    #[serde(default)] error_code:String,
    #[serde(default)] session_scope_authorized:bool,
    planned:bool, created_at:String, updated_at:String,
}

fn progress_percent_for(job: &StoredJob) -> u8 {
    let active_steps: Vec<&StoredStep> = job.steps.iter().filter(|s| s.view.enabled).collect();
    if active_steps.is_empty() {
        return 100;
    }
    let total_units = active_steps.len() * 2 + 1;
    let mut done_units: usize = if job.planned { 1 } else { 0 };
    for step in &active_steps {
        match step.view.status.as_str() {
            "completed" | "committed" => done_units += 2,
            "generated" => done_units += 1,
            _ => {}
        }
    }
    ((done_units * 100) / total_units).min(100) as u8
}

fn emit_progress(app: &AppHandle, job: &StoredJob) {
    let event = PetMakerProgressEvent {
        job_id: job.id.clone(),
        status: job.status.clone(),
        current_step: job.current_step.clone(),
        progress_percent: progress_percent_for(job),
        message: job.message.clone(),
        error: job.error.clone(),
        error_code: job.error_code.clone(),
        planned: job.planned,
        steps: job
            .steps
            .iter()
            .map(|s| PetMakerStepProgress {
                step_id: s.view.step_id.clone(),
                label: s.view.label.clone(),
                status: s.view.status.clone(),
                enabled: s.view.enabled,
                error: s.view.error.clone(),
            })
            .collect(),
    };
    let _ = app.emit("pet-maker-progress", &event);
    let _ = app.emit("pet-maker-changed", &job.id);
}

fn compute_quality_badges(step: &PetMakerStep, has_transparency: bool) -> Vec<String> {
    let mut badges = Vec::new();
    if has_transparency {
        badges.push("透明底通过".into());
    } else {
        badges.push("待核透明底".into());
    }
    if step.target.kind == "action" {
        let expected_w = crate::runtime::CELL_WIDTH as u32 * step.target.frame_count;
        let expected_h = crate::runtime::CELL_HEIGHT as u32;
        if step.width == expected_w && step.height == expected_h {
            badges.push(format!("{}帧 {}×{} 合规", step.target.frame_count, step.width, step.height));
        } else {
            badges.push(format!("尺寸 {}×{}", step.width, step.height));
        }
        let identical = step.warnings.iter().any(|w| w.contains("所有帧完全相同"));
        badges.push(if identical { "帧变化偏弱" } else { "帧序列有变化" }.into());
        let volume_warn = step.warnings.iter().any(|w| w.contains("体积差异") || w.contains("基线"));
        badges.push(if volume_warn { "体量/基线需复核" } else { "体量基线稳定" }.into());
    } else if step.width > 0 && step.height > 0 {
        badges.push(format!("主形象 {}×{}", step.width, step.height));
    }
    badges
}

fn stamp()->String { Utc::now().to_rfc3339() }
fn epoch()->u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn digest(bytes:impl AsRef<[u8]>)->String { format!("{:x}",Sha256::digest(bytes.as_ref())) }
fn session_id()->&'static str { SESSION_ID.get_or_init(||Uuid::new_v4().simple().to_string()) }
fn active()->&'static Mutex<HashMap<String,Arc<AtomicBool>>> { ACTIVE.get_or_init(||Mutex::new(HashMap::new())) }
fn active_key(store:&RuntimeStore,id:&str)->String { format!("{}:{id}",store.root().display()) }
fn valid_job_id(id:&str)->Result<(),String> {
    if id.len()!=32 || !id.bytes().all(|b|b.is_ascii_hexdigit()) { return Err("制作任务标识不正确".into()); } Ok(())
}
fn job_folder(store:&RuntimeStore)->Result<PathBuf,String> {
    let root=store.root().canonicalize().map_err(|_|"运行目录不可用".to_string())?;
    let mut current=root.clone();
    for segment in ["generation","maker"] {
        current.push(segment);
        if !current.exists() { fs::create_dir(&current).or_else(|e|if e.kind()==std::io::ErrorKind::AlreadyExists {Ok(())}else{Err(e)}).map_err(|_|"无法准备制作记录目录".to_string())?; }
        current=current.canonicalize().map_err(|_|"制作记录目录不可用".to_string())?;
        if !current.starts_with(&root) { return Err("制作记录目录越过运行边界".into()); }
    } Ok(current)
}
fn load(store:&RuntimeStore,id:&str)->Result<StoredJob,String> {
    valid_job_id(id)?;let folder=job_folder(store)?;let path=folder.join(format!("{id}.json")).canonicalize().map_err(|_|"制作记录不存在".to_string())?;
    if !path.starts_with(&folder) || fs::metadata(&path).map_err(|_|"制作记录不可用".to_string())?.len()>512*1024 { return Err("制作记录不正确".into()); }
    let job:StoredJob=serde_json::from_slice(&fs::read(path).map_err(|_|"无法读取制作记录".to_string())?).map_err(|_|"制作记录格式不正确".to_string())?;
    if job.id!=id || job.steps.len()>6 { return Err("制作记录不正确".into()); }
    validate_pet_id(&job.pet_id)?;Ok(job)
}
fn save(store:&RuntimeStore,job:&mut StoredJob)->Result<(),String> {
    #[cfg(test)]
    if FAIL_NEXT_SAVE.with(|flag|flag.replace(false)){return Err("测试注入：制作账本写入失败".into());}
    valid_job_id(&job.id)?;job_folder(store)?;job.updated_at=stamp();
    let mut disk=job.clone();for step in &mut disk.steps { step.view.preview_url.clear(); step.view.original_preview_url.clear(); }
    store.write_value(&format!("generation/maker/{}.json",job.id),&serde_json::to_value(disk).map_err(|_|"无法记录制作进度".to_string())?)
}
fn pet_value(store:&RuntimeStore,pet_id:&str)->Result<Value,String> {
    validate_pet_id(pet_id)?;
    let family=store.read_value("pet-family.json")?;
    let pet=family.get("pets").and_then(Value::as_array).and_then(|pets|pets.iter().find(|p|p.get("id").and_then(Value::as_str)==Some(pet_id))).ok_or_else(||"目标宠物已不存在".to_string())?;
    Ok(pet.clone())
}
fn value_hash(value:&Value)->Result<String,String> {Ok(digest(serde_json::to_vec(value).map_err(|_|"无法核对宠物资料".to_string())?))}
fn pet_hash(store:&RuntimeStore,pet_id:&str)->Result<String,String> {value_hash(&pet_value(store,pet_id)?)}
fn check_session(state:&AppState,job:&StoredJob)->Result<(),String> {
    if job.session_id!=session_id() || state.material_configuration_revision()!=job.ai_revision {return Err("模型配置或访问凭据已变化，旧制作确认已失效；请重新准备任务，已有候选保留。".into());}Ok(())
}
fn configuration_hash(store:&RuntimeStore)->Result<String,String> {
    // 仅哈希公开服务描述和非敏感偏好，记录中不复制密钥或DPAPI内容。
    let configuration=json!({"providers":features::list_providers(store)?,"generation":generation::generation_preferences_fingerprint(store)?,"timeout":store.settings_value()?.get("ai_timeout")});
    Ok(digest(serde_json::to_vec(&configuration).map_err(|_|"无法核对模型配置".to_string())?))
}
fn check_local_context(store:&RuntimeStore,job:&StoredJob)->Result<(),String> {
    if pet_hash(store,&job.pet_id)?!=job.pet_hash
        { return Err("目标资料已变化，已保留候选；请检查后重新准备制作任务".into()); }
    if !job.reference_asset.is_empty() {
        let relative=store.existing_asset_relative(&job.reference_asset).ok_or_else(||"主参考图已变化，制作已停止".to_string())?;
        let bytes=fs::read(store.root().join(relative)).map_err(|_|"主参考图不可用".to_string())?;
        if digest(bytes)!=job.reference_asset_hash {return Err("主参考图在确认后发生变化，制作已停止".into());}
    }
    if let Some(hash)=&job.reference_snapshot_hash {
        let reference=job.reference_id.as_deref().ok_or("已确认的动作参考图不可用")?;
        if &generation::maker_reference_hash(store,&job.pet_id,reference)?!=hash {
            return Err("已确认的动作参考在制作中发生改变，已停止提交。".into());
        }
    }
    Ok(())
}
fn check_context(store:&RuntimeStore,state:&AppState,job:&StoredJob,check_revision:bool)->Result<(),String> {
    check_local_context(store,job)?;
    if configuration_hash(store)?!=job.configuration_hash
        { return Err("模型配置已变化，已保留候选；请检查后重新准备制作任务".into()); }
    if check_revision {check_session(state,job)?;}
    Ok(())
}
fn in_run_scope(job:&StoredJob,step:&StoredStep)->bool {
    job.retry_step_id.as_ref().is_none_or(|id|id==&step.view.step_id)
}
fn requires_identity_review(job:&StoredJob)->bool {
    job.goal=="basic_pack" && job.steps.iter().any(|step|step.view.step_id=="identity" && step.processed_hash.as_ref()!=job.accepted_identity_hash.as_ref())
}
fn can_send_actions(job:&StoredJob)->bool {
    job.goal!="basic_pack" || !job.steps.iter().any(|step|step.view.step_id=="identity")
        || (job.accepted_identity_hash.is_some() && !requires_identity_review(job))
}
fn image_request_count(job:&StoredJob)->u32 {
    job.steps.iter().filter(|step|step.view.enabled && in_run_scope(job,step) && step.candidate_id.is_none()
        && !matches!(step.view.status.as_str(),"completed"|"committed")
        && (step.view.target.kind=="identity" || can_send_actions(job))).count() as u32
}
fn remote_text_destination(base_url:&str)->Option<String> {
    let url=url::Url::parse(base_url).ok()?;
    let local=match url.host()? {
        url::Host::Domain(host)=>host.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip)=>ip.is_loopback(),
        url::Host::Ipv6(ip)=>ip.is_loopback(),
    };
    if local {None} else {Some(url.origin().ascii_serialization())}
}
fn required(job:&StoredJob)->u32 {
    if (!job.planned && job.text_destination.is_some()) || (generation::is_external_provider(&job.preferences.provider) && image_request_count(job)>0) {2} else {0}
}
fn reset_confirmation(job:&mut StoredJob) {
    job.confirmation_count=0;
    job.session_scope_authorized=false;
    job.expires=epoch()+CONFIRM_SECONDS;
}
fn confirmation_expired(job:&StoredJob)->bool {
    required(job)>0 && matches!(job.status.as_str(),"prepared"|"planned"|"failed"|"stopped"|"interrupted") && job.expires<=epoch()
}
fn view(store:&RuntimeStore,job:&StoredJob,with_previews:bool)->Result<PetMakerJob,String> {
    let mut steps=Vec::new();
    for stored in &job.steps {
        let mut step=stored.view.clone();
        step.durations=if with_previews {generation::expected_target_durations(store,&job.pet_id,&step.target)?} else {Vec::new()};
        if !with_previews {step.preview_url.clear();step.original_preview_url.clear();step.prompt.clear();}
        if let Some(id)=stored.candidate_id.as_deref().filter(|_|with_previews) {
            let candidate=generation::maker_read_candidate(store,&job.pet_id,id)?;
            if candidate.target.as_ref()!=Some(&step.target) {return Err("候选用途在制作后发生变化，请保留文件并重新检查".into());}
            if stored.candidate_hash.as_deref()!=Some(generation::maker_candidate_hash(store,&job.pet_id,id)?.as_str()) {return Err("候选原图在制作后发生变化，请保留文件并重新检查".into());}
            step.original_preview_url=candidate.preview_url.clone();
            if stored.processed_id.is_none(){step.preview_url=candidate.preview_url;step.width=candidate.width;step.height=candidate.height;}
        }
        if let Some(id)=stored.processed_id.as_deref().filter(|_|with_previews) {
            let candidate=generation::maker_read_candidate(store,&job.pet_id,id)?;
            if candidate.target.as_ref()!=Some(&step.target) {return Err("候选用途在制作后发生变化，请保留文件并重新检查".into());}
            if stored.processed_hash.as_deref()!=Some(generation::maker_candidate_hash(store,&job.pet_id,id)?.as_str()) {return Err("候选图片在制作后发生变化，请保留文件并重新检查".into());}
            step.preview_url=candidate.preview_url;step.width=candidate.width;step.height=candidate.height;
        } steps.push(step);
    }
    let reference_preview_url=if with_previews {job.reference_id.as_deref().map(|id|generation::maker_reference_preview(store,&job.pet_id,id)).transpose()?.unwrap_or_default()} else {String::new()};
    Ok(PetMakerJob {
        id:job.id.clone(), pet_id:job.pet_id.clone(), goal:job.goal.clone(), description:job.description.clone(), status:job.status.clone(), steps,
        current_step:job.current_step.clone(), error:job.error.clone(), error_code:job.error_code.clone(), message:job.message.clone(),
        provider_id:job.provider_id.clone(), model:job.model.clone(),
        image_provider:job.preferences.provider.clone(),
        image_model:if job.preferences.provider=="local"{job.preferences.local_model.clone()}else if job.preferences.cloud_reference_model.is_empty(){job.preferences.cloud_model.clone()}else{format!("{} / {}",job.preferences.cloud_model,job.preferences.cloud_reference_model)},
        external:required(job)>0, reference_included:job.reference_id.is_some(),
        required_confirmations:required(job),
        completed_confirmations:if confirmation_expired(job){0}else{job.confirmation_count},
        session_scope_authorized:job.session_scope_authorized && !confirmation_expired(job),
        planned:job.planned,
        progress_percent:progress_percent_for(job),
        expires_in_seconds:job.expires.saturating_sub(epoch()), created_at:job.created_at.clone(), updated_at:job.updated_at.clone(), reference_preview_url,
        image_request_count:image_request_count(job), text_destination:if job.planned{None}else{job.text_destination.clone()},
        image_destination:(generation::is_external_provider(&job.preferences.provider) && image_request_count(job)>0).then(||generation::provider_destination_label(&job.preferences.provider, &job.preferences.cloud_base_url)),
        retry_step_id:job.retry_step_id.clone(),
        reference_kind:job.reference_id.as_ref().map(|_| {
            if job.accepted_identity_hash.is_some() {"identity"}
            else if job.steps.iter().any(|step|step.view.step_id=="identity") {"photo"}
            else {"existing"}
        }.to_string()),
    })
}
fn recover_interrupted(store:&RuntimeStore,job:&mut StoredJob)->Result<(),String> {
    let orphan=matches!(job.status.as_str(),"running"|"stopping") && !active().lock().map_err(|_|"制作任务暂时不可用".to_string())?.contains_key(&active_key(store,&job.id));
    if !job.planned && job.text_destination.is_none() {
        let values=features::providers_value(store)?;
        if let Some(provider)=features::provider_value(&values,&job.provider_id) {
            job.text_destination=provider.get("base_url").and_then(Value::as_str).and_then(remote_text_destination);
        }
    }
    let old_session=job.session_id!=session_id() && !matches!(job.status.as_str(),"identity_review"|"review"|"committed")
        && (job.status!="interrupted" || job.confirmation_count!=0 || job.expires!=0);
    if orphan || old_session {
        job.status="interrupted".into();job.confirmation_count=0;job.message="上次制作已中断，成功候选已保留；未返回的远端请求可能仍在运行，继续可能再次使用额度。".into();
        job.expires=0;
        for step in &mut job.steps {if step.view.status=="running" {step.view.status="interrupted".into();}}
        save(store,job)?;
    } Ok(())
}
struct RunGuard {key:String}
impl Drop for RunGuard { fn drop(&mut self){if let Ok(mut jobs)=active().lock(){jobs.remove(&self.key);}RUNNING.store(false,Ordering::SeqCst);} }
fn acquire(store:&RuntimeStore,id:&str)->Result<(RunGuard,Arc<AtomicBool>),String> {
    RUNNING.compare_exchange(false,true,Ordering::SeqCst,Ordering::SeqCst).map_err(|_|"已有一个制作任务在处理，请等待完成".to_string())?;
    let key=active_key(store,id);let flag=Arc::new(AtomicBool::new(false));
    match active().lock(){Ok(mut jobs)=>{jobs.insert(key.clone(),flag.clone());},Err(_)=>{RUNNING.store(false,Ordering::SeqCst);return Err("制作任务暂时不可用".into());}}
    Ok((RunGuard{key},flag))
}
fn step(id:&str,label:String,target:GenerationTarget)->StoredStep {
    StoredStep {
        view:PetMakerStep{
            step_id:id.into(), label, status:"pending".into(), target,
            prompt:String::new(), negative_prompt:ai_tools::DEFAULT_NEGATIVE_PROMPT.into(), enabled:true,
            preview_url:String::new(), width:0, height:0, warnings:vec![], error:String::new(),
            quality_badges:vec![], original_preview_url:String::new(), durations:vec![]
        },
        candidate_id:None, processed_id:None, candidate_hash:None, processed_hash:None, retry_seed:None
    }
}
fn identity_target()->GenerationTarget {GenerationTarget{kind:"identity".into(),action_id:None,action_label:None,frame_count:1}}
fn validate_description(input:&PetMakerInput)->Result<(),String> {
    if !matches!(input.goal.as_str(),"identity"|"basic_pack"|"single_action") {return Err("请选择主形象、基础动作包或单个动作".into());}
    if input.description.trim().is_empty()||input.description.chars().count()>1600||input.description.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t')) {return Err("请用1到1600字描述本次制作需求".into());}
    if input.goal=="single_action" { let target=input.target.as_ref().ok_or_else(||"请先选择动作和帧数".to_string())?;generation::validate_target(target)?;if target.kind!="action" {return Err("单动作制作需要动作条目标".into());} }
    else if input.target.is_some(){return Err("主形象和基础包由程序确定目标，不需要另传动作参数".into());}Ok(())
}

fn pixels_hash(image:&image::RgbaImage)->String {
    let mut hash=Sha256::new();hash.update(image.width().to_le_bytes());hash.update(image.height().to_le_bytes());hash.update(image.as_raw());format!("{:x}",hash.finalize())
}
fn append_action(pet:&mut serde_json::Map<String,Value>,action_id:&str)->Result<(),String> {
    let actions=pet.entry("supported_actions").or_insert_with(||json!([])).as_array_mut().ok_or_else(||"动作数据格式不正确".to_string())?;
    if !actions.iter().any(|v|v.as_str()==Some(action_id)){actions.push(json!(action_id));}Ok(())
}
// 只预测现有content导入所改变的字段，其他字段整体哈希保持完全一致。
// 随机生成的资产路径使用固定标记哈希，恢复时另核对本宠路径、目标和实际像素。
fn import_intent(store:&RuntimeStore,job:&StoredJob,index:usize)->Result<ImportIntent,String> {
    let step=&job.steps[index];let candidate_id=step.processed_id.clone().ok_or_else(||"整理后的候选不可用".to_string())?;
    let candidate_hash=generation::maker_candidate_hash(store,&job.pet_id,&candidate_id)?;
    if step.processed_hash.as_deref()!=Some(candidate_hash.as_str()){return Err("验收候选已变化，未保存".into());}
    let pixels_hash=pixels_hash(&generation::maker_candidate_pixels(store,&job.pet_id,&candidate_id)?);
    let mut expected=pet_value(store,&job.pet_id)?;let before_pet_hash=value_hash(&expected)?;
    if before_pet_hash!=job.pet_hash{return Err("宠物资料在保存前发生变化，已保留候选".into());}
    let pet=expected.as_object_mut().ok_or_else(||"宠物资料格式不正确".to_string())?;
    let mut atlas_inputs=vec![];let mut intermediate_pet_hash=None;let target=&step.view.target;
    let asset_path=if target.kind=="identity" {
        pet.insert("identity_image".into(),json!(IMPORT_PATH_MARKER));format!("family/{}/identity-",job.pet_id)
    }else{
        let id=target.action_id.as_deref().ok_or_else(||"动作目标丢失".to_string())?;
        append_action(pet,id)?;
        if BASIC.iter().any(|(basic,_)|*basic==id)&&pet.get("status").and_then(Value::as_str)!=Some("ready") {
            if let Some(exclusions)=pet.get_mut("draft_action_exclusions").and_then(Value::as_array_mut){exclusions.retain(|value|value.as_str()!=Some(id));}
            pet.insert("action_pack_level".into(),json!("basic"));
            let all_basic=BASIC.iter().all(|(basic,_)|{
                !(pet.get("status").and_then(Value::as_str)==Some("draft")&&pet.get("draft_action_exclusions").and_then(Value::as_array).is_some_and(|values|values.iter().any(|v|v.as_str()==Some(*basic))))
                && (*basic==id||store.root().join(content::basic_action_path(&job.pet_id,basic).expect("fixed basic action")).is_file())
            });
            if all_basic {
                intermediate_pet_hash=Some(value_hash(&Value::Object(pet.clone()))?);
                for (basic,_) in BASIC {
                    let path=content::basic_action_path(&job.pet_id,basic).expect("fixed basic action");
                    let hash=if *basic==id{pixels_hash.clone()}else{pixels_hash_for_asset(store,&path)?};atlas_inputs.push((path,hash));
                }
                pet.insert("spritesheet".into(),json!(format!("family/{}/spritesheet.png",job.pet_id)));pet.insert("status".into(),json!("ready"));
            }
            content::basic_action_path(&job.pet_id,id).expect("checked basic action")
        }else{
            let assets=pet.entry("extension_assets").or_insert_with(||json!([])).as_array_mut().ok_or_else(||"扩展动作数据格式不正确".to_string())?;
            let frames=target.frame_count as usize;
            let durations=assets.iter().find(|a|a.get("id").and_then(Value::as_str)==Some(id)).and_then(|a|a.get("durations").and_then(Value::as_array))
                .filter(|values|values.len()==frames&&values.iter().all(|v|v.as_u64().is_some_and(|d|d>0))).cloned().unwrap_or_else(||{
                    let standard=crate::runtime::atlas_action(id).map(|(_,d)|d).unwrap_or_default();(0..frames).map(|i|json!(standard.get(i).copied().unwrap_or(180))).collect()
                });
            let raw_label=target.action_label.as_deref().unwrap_or(id);let trimmed=crate::runtime::clean_optional_text(raw_label,40);
            let label=if trimmed.is_empty(){action_label_for_pet(&store.pet_entry(&job.pet_id)?,id)}else{trimmed};
            let entry=json!({"id":id,"label":label,"strip":IMPORT_PATH_MARKER,"frames":frames,"durations":durations});
            if let Some(existing)=assets.iter_mut().find(|a|a.get("id").and_then(Value::as_str)==Some(id)){*existing=entry;}else{assets.push(entry);}
            let component:String=id.chars().filter(|c|c.is_ascii_alphanumeric()||matches!(*c,'-'|'_'|'.')).take(96).collect();
            format!("family/{}/extensions/{}-",job.pet_id,if component.is_empty(){"asset"}else{&component})
        }
    };
    Ok(ImportIntent{step_id:step.view.step_id.clone(),candidate_id,candidate_hash,pixels_hash,before_pet_hash,expected_pet_hash:value_hash(&expected)?,target:target.clone(),asset_path,atlas_inputs,intermediate_pet_hash})
}
fn pixels_hash_for_asset(store:&RuntimeStore,path:&str)->Result<String,String>{Ok(pixels_hash(&generation::maker_asset_pixels(store,path)?))}
fn valid_import_path(intent:&ImportIntent,path:&str)->bool {
    if intent.asset_path.ends_with(".png"){return path==intent.asset_path;}
    path.strip_prefix(&intent.asset_path).and_then(|suffix|suffix.strip_suffix(".png")).is_some_and(|id|valid_job_id(id).is_ok())
}
fn verify_basic_inputs(store:&RuntimeStore,pet_id:&str,intent:&ImportIntent,include_target:bool)->Result<Vec<image::RgbaImage>,String> {
    if intent.atlas_inputs.len()!=BASIC.len(){return Err("待恢复图集输入数量不正确".into());}
    let mut images=Vec::new();
    for ((path,expected),(action_id,frames)) in intent.atlas_inputs.iter().zip(BASIC){
        if Some(path.as_str())!=content::basic_action_path(pet_id,action_id).as_deref(){return Err("待恢复图集输入不属于本宠基础动作".into());}
        if !include_target && intent.target.action_id.as_deref()==Some(*action_id){continue;}
        let strip=generation::maker_asset_pixels(store,path)?;
        if pixels_hash(&strip)!=*expected||strip.dimensions()!=(192 * *frames,208){return Err("组图输入在保存后变化，不能认领为本次导入".into());}
        images.push(strip);
    }Ok(images)
}
fn verify_imported_atlas(store:&RuntimeStore,pet_id:&str,intent:&ImportIntent)->Result<(),String> {
    if intent.atlas_inputs.is_empty(){return Ok(());}
    let inputs=verify_basic_inputs(store,pet_id,intent,true)?;
    let atlas=generation::maker_asset_pixels(store,&format!("family/{pet_id}/spritesheet.png"))?;
    if atlas.dimensions()!=(192*8,208*5){return Err("已保存图集的尺寸与本步骤预期不一致".into());}
    for (row,strip) in inputs.iter().enumerate(){
        for y in 0..208 {for x in 0..192*8 {
            let mut expected=image::Rgba([0,0,0,0]);
            if x<strip.width(){image::Pixel::blend(&mut expected,strip.get_pixel(x,y));}
            if *atlas.get_pixel(x,y+row as u32*208)!=expected{return Err("已保存图集与本次已验收动作不一致".into());}
        }}
    }Ok(())
}
fn imported_pet_hash(store:&RuntimeStore,job:&StoredJob,intent:&ImportIntent,actual:&Value)->Result<String,String> {
    let mut normalized=actual.clone();
    let path=if intent.target.kind=="identity" {
        let path=actual.get("identity_image").and_then(Value::as_str).ok_or_else(||"主形象尚未登记".to_string())?.to_string();normalized["identity_image"]=json!(IMPORT_PATH_MARKER);path
    }else if intent.asset_path.ends_with(".png"){intent.asset_path.clone()}else{
        let id=intent.target.action_id.as_deref();let assets=normalized.get_mut("extension_assets").and_then(Value::as_array_mut).ok_or_else(||"扩展动作尚未登记".to_string())?;
        let entry=assets.iter_mut().find(|a|a.get("id").and_then(Value::as_str)==id).ok_or_else(||"动作尚未登记".to_string())?;
        let path=entry.get("strip").and_then(Value::as_str).ok_or_else(||"动作尚未登记".to_string())?.to_string();entry["strip"]=json!(IMPORT_PATH_MARKER);path
    };
    if !valid_import_path(intent,&path)||value_hash(&normalized)?!=intent.expected_pet_hash||pixels_hash_for_asset(store,&path)?!=intent.pixels_hash {
        return Err("目标登记、素材像素或其他宠物资料与本次导入不一致".into());
    }
    verify_imported_atlas(store,&job.pet_id,intent)?;value_hash(actual)
}
// intent先于实际导入持久化：只有目标登记、像素和其他资料完全符合预期才补账并跳过重导入。
fn reconcile_import(store:&RuntimeStore,job:&mut StoredJob)->Result<bool,String> {
    let Some(intent)=job.import_intent.clone()else{return Ok(false);};
    let index=job.steps.iter().position(|s|s.view.step_id==intent.step_id&&s.view.target==intent.target&&s.processed_id.as_deref()==Some(intent.candidate_id.as_str())&&s.processed_hash.as_deref()==Some(intent.candidate_hash.as_str()))
        .ok_or_else(||"待恢复导入与任务目标不一致，已保留素材".to_string())?;
    if job.pet_hash!=intent.before_pet_hash{return Err("待恢复导入的资料版本不一致".into());}
    let actual=pet_value(store,&job.pet_id)?;
    let actual_hash=value_hash(&actual)?;
    match imported_pet_hash(store,job,&intent,&actual){
        Ok(hash)=>{job.steps[index].view.status="committed".into();job.pet_hash=hash;job.import_intent=None;job.message="已核对上次成功保存的素材，继续时会跳过该项。".into();save(store,job)?;Ok(true)},
        Err(_) if intent.intermediate_pet_hash.as_deref()==Some(actual_hash.as_str())
            && pixels_hash_for_asset(store,&intent.asset_path).ok().as_deref()==Some(intent.pixels_hash.as_str())=>{
            // 仅允许本末行已登记、图集尚未写完的精确状态。仍不标committed，下次只重做本项导入/组图。
            verify_basic_inputs(store,&job.pet_id,&intent,true)?;
            if job.pet_hash!=actual_hash {
                job.pet_hash=actual_hash.clone();job.import_intent.as_mut().expect("intent已读取").before_pet_hash=actual_hash;
                job.message="本条基础动作已登记，图集尚未完成；可继续保存，只重做这一项导入和组图，已有生成候选保留。".into();save(store,job)?;
            }Ok(false)
        },
        Err(_) if actual_hash==intent.before_pet_hash=>Ok(false),
        Err(error)=>Err(format!("上次保存尚未完成对账：{error}；已有候选和素材保留，请检查资料。")),
    }
}

#[tauri::command]
pub fn prepare_pet_maker(app:AppHandle,state:State<'_,AppState>,input:PetMakerInput)->ResultCommand<PetMakerJob> {
    validate_description(&input)?;
    let image_key_configured=generation::get_generation_preferences(app.clone(),state.clone())?.has_key;
    let _guard=state.lock_io("制作准备暂时不可用")?;let store=RuntimeStore::locate(&app)?;let pet=store.pet_entry(&input.pet_id)?;
    let ai=features::ai_status(&store)?;let provider_values=features::providers_value(&store)?;
    let provider=features::provider_value(&provider_values,&ai.active_provider_id).ok_or_else(||"请先配置用于提示词规划的文本服务".to_string())?;
    let configured=features::freeze_provider(&ai.active_provider_id,provider)?;
    let prefs=generation::read_generation_preferences(&store)?;
    if generation::is_external_provider(&prefs.provider) && !image_key_configured {return Err("请先在AI配置中保存云端图像服务访问令牌".into());}
    if prefs.provider=="local"&&prefs.local_model.is_empty()&&prefs.custom_workflow_json.trim().is_empty(){return Err("请先选择并保存本机生图模型或导入自定义 ComfyUI 工作流".into());}
    let identity=if !pet.identity_image.is_empty() {store.existing_asset_relative(&pet.identity_image)}else{None};
    let mut steps=Vec::new();let mut reference_asset=String::new();let mut reference_id=None;
    if input.goal=="identity" || (input.goal=="basic_pack"&&identity.is_none()) {steps.push(step("identity","主形象".into(),identity_target()));}
    if input.goal!="identity" {
        if let Some(relative)=identity.clone() {reference_asset=relative;reference_id=Some(generation::maker_stage_reference(&store,&input.pet_id,&reference_asset,false)?.id);}
        else if input.goal=="single_action"&&pet.status=="ready"&&!pet.spritesheet.is_empty(){reference_asset=store.existing_asset_relative(&pet.spritesheet).ok_or_else(||"请先准备有效的主形象或原图集".to_string())?;reference_id=Some(generation::maker_stage_reference(&store,&input.pet_id,&reference_asset,true)?.id);}
        else if input.goal=="single_action" {return Err("请先准备主形象，再制作单个动作；新宠物可选择完整基础包".into());}
    }
    if reference_id.is_none() && steps.iter().any(|s|s.view.step_id=="identity") {
        if let Some(relative)=pet.reference_images.first().and_then(|p|store.existing_asset_relative(p)) {reference_asset=relative;reference_id=Some(generation::maker_stage_reference(&store,&input.pet_id,&reference_asset,false)?.id);}
    }
    if input.goal=="basic_pack" {
        let complete=content::pet_setup_status(&store,&input.pet_id)?.completed_basic_actions;
        let selected_filter = input.selected_actions.as_ref();
        for (id,frames) in BASIC {
            if !complete.iter().any(|done|done.as_str()==*id) {
                let label=action_label_for_pet(&pet,id);
                let mut item = step(id,label.clone(),GenerationTarget{kind:"action".into(),action_id:Some((*id).into()),action_label:Some(label),frame_count:*frames});
                if let Some(chosen) = selected_filter {
                    item.view.enabled = chosen.iter().any(|c| c == id);
                }
                steps.push(item);
            }
        }
    } else if input.goal=="single_action" {let target=input.target.clone().expect("目标已校验");let id=target.action_id.clone().expect("动作标识已校验");steps.push(step(&id,target.action_label.clone().unwrap_or_default(),target));}
    if steps.is_empty(){return Err("该宠物的基础动作已齐全，无需重复生成；可选择制作单个新动作".into());}
    if generation::is_external_provider(&prefs.provider) {
        let needs_text=steps.iter().any(|s|s.view.target.kind=="identity")&&reference_id.is_none();
        let needs_reference=reference_id.is_some()||steps.iter().any(|s|s.view.target.kind=="action");
        if needs_text&&prefs.cloud_model.is_empty(){return Err("请在AI配置中填写文生图模型名称".into());}
        if needs_reference&&prefs.cloud_reference_model.is_empty()&&prefs.cloud_model.is_empty(){return Err("动作制作请先配置参考图编辑模型".into());}
    }
    let reference_asset_hash=if reference_asset.is_empty(){String::new()}else{digest(fs::read(store.root().join(&reference_asset)).map_err(|_|"参考图不可用".to_string())?)};
    let reference_snapshot_hash=reference_id.as_deref().map(|id|generation::maker_reference_hash(&store,&input.pet_id,id)).transpose()?;
    let now=stamp();let mut job=StoredJob{id:Uuid::new_v4().simple().to_string(),pet_id:input.pet_id.clone(),goal:input.goal,description:input.description.trim().into(),status:"prepared".into(),steps,current_step:String::new(),error:String::new(),error_code:String::new(),message:"可先一键规划提示词并自由编辑，满意后再开始生成。".into(),provider_id:ai.active_provider_id,model:ai.model,preferences:prefs,reference_id,reference_asset,reference_asset_hash,pet_hash:pet_hash(&store,&input.pet_id)?,configuration_hash:configuration_hash(&store)?,ai_revision:state.material_configuration_revision(),session_id:session_id().into(),import_intent:None,accepted_identity_hash:None,retry_step_id:None,text_destination:remote_text_destination(&configured.base_url),reference_snapshot_hash,confirmation_count:0,session_scope_authorized:false,expires:epoch()+CONFIRM_SECONDS,planned:false,created_at:now.clone(),updated_at:now};
    save(&store,&mut job)?;Ok(view(&store,&job,true)?)
}

#[tauri::command]
pub fn get_pet_maker(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let _guard=state.lock_io("制作记录暂时不可用")?;let store=RuntimeStore::locate(&app)?;let mut job=load(&store,&job_id)?;recover_interrupted(&store,&mut job)?;reconcile_import(&store,&mut job)?;Ok(view(&store,&job,true)?)
}
#[tauri::command]
pub fn list_pet_makers(app:AppHandle,state:State<'_,AppState>,pet_id:String)->ResultCommand<Vec<PetMakerJob>> {
    let _guard=state.lock_io("制作记录暂时不可用")?;let store=RuntimeStore::locate(&app)?;store.pet_entry(&pet_id)?;
    let mut jobs=Vec::new();for entry in fs::read_dir(job_folder(&store)?).map_err(|_|"无法读取制作记录".to_string())? {
        let entry=entry.map_err(|_|"无法读取制作记录".to_string())?;let Some(id)=entry.path().file_stem().and_then(|s|s.to_str()).map(str::to_owned)else{continue;};if valid_job_id(&id).is_err(){continue;}
        let mut job=load(&store,&id)?;if job.pet_id==pet_id{recover_interrupted(&store,&mut job)?;jobs.push(job);}
    }jobs.sort_by(|a,b|b.updated_at.cmp(&a.updated_at));jobs.truncate(20);jobs.iter().map(|job|view(&store,job,false).map_err(CommandError::from)).collect()
}

#[tauri::command]
pub fn accept_pet_maker_identity(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let store=RuntimeStore::locate(&app)?;let (_run,_)=acquire(&store,&job_id)?;
    let _guard=state.lock_io("主形象确认暂时不可用")?;
    let mut job=load(&store,&job_id)?;
    if job.status!="identity_review" || !requires_identity_review(&job) {return Err("当前任务没有待确认的主形象".into());}
    check_context(&store,&state,&job,job.session_id==session_id())?;
    let identity=job.steps.iter().find(|step|step.view.step_id=="identity" && step.view.status=="completed")
        .ok_or_else(||"主形象尚未整理完成".to_string())?;
    let id=identity.processed_id.as_deref().ok_or("主形象候选不存在")?;
    let hash=generation::maker_candidate_hash(&store,&job.pet_id,id)?;
    if identity.processed_hash.as_ref()!=Some(&hash) ||
        generation::maker_read_candidate(&store,&job.pet_id,id)?.target.as_ref()!=Some(&identity_target()) {
        return Err("主形象候选已变化，未用作动作参考".into());
    }
    let reference=generation::maker_reference_from_generated(&store,&job.pet_id,id)?;
    job.reference_snapshot_hash=Some(generation::maker_reference_hash(&store,&job.pet_id,&reference.id)?);
    job.reference_id=Some(reference.id);
    job.accepted_identity_hash=Some(hash);
    if job.retry_step_id.as_deref()==Some("identity") {job.retry_step_id=None;}
    let keep_scope = job.session_scope_authorized && job.session_id == session_id() && job.ai_revision == state.material_configuration_revision() && job.expires > epoch();
    job.status = if job.planned { "planned".into() } else { "prepared".into() };
    job.current_step.clear();
    job.error.clear();
    job.error_code.clear();
    job.message = if keep_scope {
        "主形象已确认，已沿用本会话范围授权，可直接继续生成勾选的动作。".into()
    } else {
        "后续动作共用这张已确认的主形象。请核对本轮请求后继续。".into()
    };
    if !keep_scope {
        reset_confirmation(&mut job);
    } else {
        job.confirmation_count = required(&job);
        job.expires = epoch() + CONFIRM_SECONDS;
    }
    save(&store,&mut job)?;
    emit_progress(&app, &job);
    Ok(view(&store,&job,true)?)
}

fn reopen_step(job:&mut StoredJob,step_id:&str)->Result<(),String> {
    if !matches!(job.status.as_str(),"review"|"identity_review"|"failed"|"stopped"|"interrupted")
        || job.import_intent.is_some() || job.steps.iter().any(|step|step.view.status=="committed") {
        return Err("当前制作已进入保存或尚未暂停，不能重做候选".into());
    }
    let action_candidates_exist=job.steps.iter().any(|step|step.view.target.kind=="action" && step.candidate_id.is_some());
    let selected=job.steps.iter_mut().find(|step|step.view.step_id==step_id)
        .ok_or_else(||"找不到要重做的素材".to_string())?;
    if selected.candidate_id.is_none() || (selected.view.target.kind=="identity" && (job.status!="identity_review" || action_candidates_exist)) {
        return Err("当前素材没有可重做的候选".into());
    }
    if selected.view.target.kind=="action" && job.reference_id.is_none() {
        return Err("动作重做需要有效的主参考图".into());
    }
    // 只解除本步骤在账本中的候选引用，原图和整理结果保留在本地。
    selected.candidate_id=None;selected.candidate_hash=None;selected.processed_id=None;selected.processed_hash=None;
    selected.retry_seed=Some((Uuid::new_v4().as_u128() as u32) & (i32::MAX as u32));
    selected.view.status="pending".into();selected.view.error.clear();selected.view.warnings.clear();
    selected.view.width=0;selected.view.height=0;
    job.retry_step_id=Some(step_id.into());
    job.status="prepared".into();job.current_step.clear();job.error.clear();
    job.message=format!("只重做{}。其余步骤和此前生成的文件已保留。",selected.view.label);
    reset_confirmation(job);Ok(())
}

#[tauri::command]
pub fn retry_pet_maker_step(app:AppHandle,state:State<'_,AppState>,job_id:String,step_id:String)->ResultCommand<PetMakerJob> {
    let store=RuntimeStore::locate(&app)?;let (_run,_)=acquire(&store,&job_id)?;
    let _guard=state.lock_io("素材重做暂时不可用")?;
    let mut job=load(&store,&job_id)?;recover_interrupted(&store,&mut job)?;
    check_context(&store,&state,&job,job.session_id==session_id())?;
    let keep_scope = job.session_scope_authorized && job.session_id == session_id() && job.ai_revision == state.material_configuration_revision() && job.expires > epoch();
    reopen_step(&mut job,&step_id)?;
    if keep_scope {
        job.session_scope_authorized = true;
        job.confirmation_count = required(&job);
        job.expires = epoch() + CONFIRM_SECONDS;
    }
    save(&store,&mut job)?;
    emit_progress(&app, &job);
    Ok(view(&store,&job,true)?)
}

/// 独立规划步骤：2~3 秒内调用任意已配置文本模型生成可编辑提示词与负向词，不发起任何生图请求。
#[tauri::command]
pub async fn plan_pet_maker_job(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let store = RuntimeStore::locate(&app)?;
    let (_run, _flag) = acquire(&store, &job_id)?;
    let mut job = {
        let _guard = state.lock_io("规划准备暂时不可用")?;
        let mut job = load(&store, &job_id)?;
        recover_interrupted(&store, &mut job)?;
        if !matches!(job.status.as_str(), "prepared" | "planned" | "failed" | "stopped" | "interrupted") {
            return Err("当前任务状态不能重新规划提示词".into());
        }
        check_context(&store, &state, &job, job.session_id == session_id())?;
        if job.session_id != session_id() {
            job.session_id = session_id().into();
            job.ai_revision = state.material_configuration_revision();
        }
        job.current_step = "planning".into();
        job.status = "running".into();
        job.error.clear();
        job.error_code.clear();
        job.message = "正在整理每步可编辑提示词与负向词…".into();
        save(&store, &mut job)?;
        emit_progress(&app, &job);
        job
    };
    let target = if job.goal == "single_action" { job.steps.first().map(|s| s.view.target.clone()) } else { None };
    let plan = match ai_tools::plan_pet_materials(
        app.clone(),
        state.clone(),
        ai_tools::PetPromptPlanInput {
            pet_id: job.pet_id.clone(),
            goal: job.goal.clone(),
            description: job.description.clone(),
            target,
        },
    ).await {
        Ok(plan) => plan,
        Err(error) => {
            let _guard = state.lock_io("规划失败记录暂时不可用")?;
            failed(&store, &mut job, &error)?;
            emit_progress(&app, &job);
            return Err(error);
        }
    };
    let _guard = state.lock_io("规划结果保存暂时不可用")?;
    check_context(&store, &state, &job, true)?;
    for step in &mut job.steps {
        if let Some(planned) = plan.steps.iter().find(|p| p.step_id == step.view.step_id && p.target == step.view.target) {
            step.view.prompt = planned.prompt.clone();
            if !planned.negative_prompt.trim().is_empty() {
                step.view.negative_prompt = planned.negative_prompt.clone();
            }
        }
    }
    job.planned = true;
    job.status = "planned".into();
    job.current_step.clear();
    job.message = "提示词已规划完成。你可以自由编辑每步提示词、负向词与勾选动作后再生成。".into();
    save(&store, &mut job)?;
    emit_progress(&app, &job);
    Ok(view(&store, &job, true)?)
}

/// 在生成前（或单步重做前）直接编辑每步提示词、负向词或勾选启用哪些动作。
#[tauri::command]
pub fn update_pet_maker_steps(app:AppHandle,state:State<'_,AppState>,job_id:String,patches:Vec<PetMakerStepPatch>)->ResultCommand<PetMakerJob> {
    let _guard = state.lock_io("更新制作步骤暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let mut job = load(&store, &job_id)?;
    recover_interrupted(&store, &mut job)?;
    if matches!(job.status.as_str(), "running" | "stopping" | "committed") {
        return Err("当前任务正在运行或已保存，不能修改提示词".into());
    }
    for patch in patches {
        if let Some(step) = job.steps.iter_mut().find(|s| s.view.step_id == patch.step_id) {
            if let Some(prompt) = patch.prompt {
                let trimmed = prompt.trim();
                if trimmed.chars().count() > 6000 || trimmed.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
                    return Err("提示词过长或包含非法控制字符".into());
                }
                step.view.prompt = trimmed.to_string();
            }
            if let Some(neg) = patch.negative_prompt {
                let trimmed = neg.trim();
                if trimmed.chars().count() > 3000 || trimmed.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
                    return Err("负向提示词过长或包含非法控制字符".into());
                }
                step.view.negative_prompt = trimmed.to_string();
            }
            if let Some(enabled) = patch.enabled {
                // 主形象若缺失且作为动作前置依赖，保持可切换但至少须有一项启用
                step.view.enabled = enabled;
            }
        }
    }
    if !job.steps.iter().any(|s| s.view.enabled) {
        return Err("请至少保留一个要制作的步骤".into());
    }
    if job.steps.iter().filter(|s| s.view.enabled).all(|s| !s.view.prompt.trim().is_empty()) {
        job.planned = true;
    }
    save(&store, &mut job)?;
    emit_progress(&app, &job);
    Ok(view(&store, &job, true)?)
}

/// 单次范围授权：一次明确确认覆盖本制作会话的当前模型与勾选范围，免除多次重复弹窗。
#[tauri::command]
pub fn confirm_pet_maker_scope(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let _guard = state.lock_io("制作范围确认暂时不可用")?;
    let store = RuntimeStore::locate(&app)?;
    let mut job = load(&store, &job_id)?;
    recover_interrupted(&store, &mut job)?;
    if !matches!(job.status.as_str(), "prepared" | "planned" | "failed" | "stopped" | "interrupted") {
        return Err("当前任务状态无需范围确认".into());
    }
    check_context(&store, &state, &job, job.session_id == session_id())?;
    job.session_id = session_id().into();
    job.ai_revision = state.material_configuration_revision();
    job.session_scope_authorized = true;
    job.confirmation_count = required(&job);
    job.expires = epoch() + CONFIRM_SECONDS;
    save(&store, &mut job)?;
    emit_progress(&app, &job);
    Ok(view(&store, &job, true)?)
}

#[tauri::command]
pub fn confirm_pet_maker(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let _guard=state.lock_io("制作确认暂时不可用")?;let store=RuntimeStore::locate(&app)?;let mut job=load(&store,&job_id)?;recover_interrupted(&store,&mut job)?;
    confirm_external(&store,&state,&mut job)?;Ok(view(&store,&job,true)?)
}
fn confirm_external(store:&RuntimeStore,state:&AppState,job:&mut StoredJob)->Result<(),String>{
    if !matches!(job.status.as_str(),"prepared"|"planned"|"failed"|"stopped"|"interrupted")||required(job)==0 {return Err("此任务不需要外发确认或已完成确认".into());}
    check_context(store,state,job,job.session_id==session_id())?;
    if job.session_id!=session_id(){job.session_id=session_id().into();job.ai_revision=state.material_configuration_revision();job.confirmation_count=0;job.expires=epoch()+CONFIRM_SECONDS;}
    if confirmation_expired(job){job.confirmation_count=0;job.expires=epoch()+CONFIRM_SECONDS;}
    if job.confirmation_count>=2{return Err("此任务不需要外发确认或已完成确认".into());}
    job.confirmation_count+=1;
    if job.confirmation_count>=2 { job.session_scope_authorized = true; }
    save(store,job)
}
#[tauri::command]
pub fn stop_pet_maker(app:AppHandle,state:State<'_,AppState>,job_id:String)->ResultCommand<PetMakerJob> {
    let _guard=state.lock_io("停止制作暂时不可用")?;let store=RuntimeStore::locate(&app)?;let mut job=load(&store,&job_id)?;
    if let Some(flag)=active().lock().map_err(|_|"制作任务暂时不可用".to_string())?.get(&active_key(&store,&job.id)){flag.store(true,Ordering::SeqCst);job.status="stopping".into();job.message="正在等待已发出的请求结束，随后停止；不会继续下一步。".into();}
    else if !matches!(job.status.as_str(),"committed"|"review"|"identity_review"){job.status="stopped".into();job.confirmation_count=0;job.message="制作已停止，已有候选保留。".into();}
    save(&store,&mut job)?;Ok(view(&store,&job,true)?)
}

fn stopped(store:&RuntimeStore,job:&mut StoredJob,flag:&AtomicBool)->Result<bool,String>{
    if !flag.load(Ordering::SeqCst){return Ok(false);}job.status="stopped".into();job.confirmation_count=0;job.message="制作已停止；成功候选保留，继续只处理尚未完成的步骤。".into();save(store,job)?;Ok(true)
}
fn failed(store:&RuntimeStore,job:&mut StoredJob,error:&CommandError)->Result<(),String>{
    job.status="failed".into();job.error=error.message.clone();job.error_code=error.code.clone();job.message="已保留完成步骤。检查服务后可手工继续；未返回的远端请求可能仍在运行，再次提交可能使用另一份额度。".into();job.confirmation_count=0;
    if let Some(step)=job.steps.iter_mut().find(|s|s.view.step_id==job.current_step){if !matches!(step.view.status.as_str(),"completed"|"committed"){step.view.status="failed".into();step.view.error=error.message.clone();}}save(store,job)
}

#[tauri::command]
pub async fn run_pet_maker(app:AppHandle,state:State<'_,AppState>,job_id:String,retry_unconfirmed:Option<bool>)->ResultCommand<PetMakerJob> {
    let store=RuntimeStore::locate(&app)?;let (_run,flag)=acquire(&store,&job_id)?;
    let mut job={let _guard=state.lock_io("开始制作暂时不可用")?;let mut job=load(&store,&job_id)?;recover_interrupted(&store,&mut job)?;
        if !matches!(job.status.as_str(),"prepared"|"planned"|"failed"|"stopped"|"interrupted"){return Err("此制作任务不能重复开始".into());}
        check_context(&store,&state,&job,job.session_id==session_id())?;
        if retry_unconfirmed==Some(true) && (required(&job)!=2 || (job.error_code != "cloud_submit_unconfirmed" && !job.error.contains("上次魔搭提交结果不明确"))) {
            return Err("当前任务没有需要确认后重发的云端请求".into());
        }
        if required(&job)>0&&((job.confirmation_count!=2 && !job.session_scope_authorized)||confirmation_expired(&job)){
            if confirmation_expired(&job){job.confirmation_count=0;job.session_scope_authorized=false;job.expires=0;save(&store,&mut job)?;}
            return Err("外发制作需要先确认本次发送范围，尚未发送图片".into());
        }
        if job.session_id!=session_id(){job.session_id=session_id().into();job.ai_revision=state.material_configuration_revision();}
        check_session(&state,&job)?;job.status="running".into();job.error.clear();job.error_code.clear();job.message="正在准备制作步骤。".into();save(&store,&mut job)?;emit_progress(&app, &job);job};
    let result=execute(&app,state.clone(),&store,&mut job,&flag,retry_unconfirmed.filter(|allowed|*allowed)).await;
    match result {
        Ok(())=>{let _guard=state.lock_io("制作结果暂时不可用")?;emit_progress(&app, &job);Ok(view(&store,&job,true)?)},
        Err(error)=>{let _guard=state.lock_io("制作失败记录暂时不可用")?;failed(&store,&mut job,&error)?;emit_progress(&app, &job);Err(error)}
    }
}

async fn execute(app:&AppHandle,state:State<'_,AppState>,store:&RuntimeStore,job:&mut StoredJob,flag:&AtomicBool,mut retry_unconfirmed:Option<bool>)->ResultCommand<()> {
    if !job.planned {
        {let _guard=state.lock_io("规划准备暂时不可用")?;check_context(store,&state,job,true)?;if stopped(store,job,flag)?{return Ok(());}job.current_step="planning".into();job.message="正在让文本AI整理完整制作提示词。".into();save(store,job)?;emit_progress(app, job);}
        let target=if job.goal=="single_action"{job.steps.first().map(|s|s.view.target.clone())}else{None};
        let plan=ai_tools::plan_pet_materials(app.clone(),state.clone(),ai_tools::PetPromptPlanInput{pet_id:job.pet_id.clone(),goal:job.goal.clone(),description:job.description.clone(),target}).await?;
        let _guard=state.lock_io("规划结果暂时不可用")?;check_context(store,&state,job,true)?;
        if plan.provider_id!=job.provider_id||plan.model!=job.model{return Err("文本服务已变化，本次规划未使用".into());}
        for step in &mut job.steps {
            let planned=plan.steps.iter().find(|p|p.step_id==step.view.step_id&&p.target==step.view.target).ok_or_else(||"AI规划缺少所需动作，未开始生图".to_string())?;
            if planned.prompt.trim().is_empty()||planned.prompt.chars().count()>8000{return Err("AI提示词为空或过长，未开始生图".into());}
            if step.view.prompt.trim().is_empty() {
                step.view.prompt=planned.prompt.clone();
            }
            if step.view.negative_prompt.trim().is_empty() && !planned.negative_prompt.trim().is_empty() {
                step.view.negative_prompt=planned.negative_prompt.clone();
            }
        }job.planned=true;save(store,job)?;emit_progress(app, job);
    }
    for index in 0..job.steps.len() {
        if !job.steps[index].view.enabled { continue; }
        if !in_run_scope(job,&job.steps[index]){continue;}
        if matches!(job.steps[index].view.status.as_str(),"completed"|"committed"){continue;}
        if job.steps[index].view.target.kind=="action" && pause_for_identity(app,&state,store,job,flag)?{return Ok(());}
        {let _guard=state.lock_io("制作步骤暂时不可用")?;check_context(store,&state,job,true)?;if stopped(store,job,flag)?{return Ok(());}job.current_step=job.steps[index].view.step_id.clone();save(store,job)?;emit_progress(app, job);}
        if job.steps[index].candidate_id.is_none() {
            let target=job.steps[index].view.target.clone();let reference=job.reference_id.clone();
            if target.kind=="action"&&reference.is_none(){return Err("动作缺少唯一主参考图，已停止，未改为无参考图生成".into());}
            let model=if job.preferences.provider=="local"{
                job.preferences.local_model.clone()
            } else if reference.is_some() && !job.preferences.cloud_reference_model.is_empty() {
                job.preferences.cloud_reference_model.clone()
            } else {
                job.preferences.cloud_model.clone()
            };
            let (cols, rows, width, height) = if target.kind == "action" {
                generation::recommended_action_layout(target.frame_count)
            } else {
                (1, 1, 512, 512)
            };
            let neg = if job.steps[index].view.negative_prompt.trim().is_empty() {
                ai_tools::DEFAULT_NEGATIVE_PROMPT.to_string()
            } else {
                job.steps[index].view.negative_prompt.clone()
            };
            let input=GenerationInput{
                pet_id:job.pet_id.clone(),
                target:target.clone(),
                provider:job.preferences.provider.clone(),
                model,
                prompt:job.steps[index].view.prompt.clone(),
                negative_prompt:Some(neg),
                reference_id:reference,
                width,
                height,
                steps:job.preferences.default_steps.or(Some(24)),
                seed:job.steps[index].retry_seed,
                denoise:job.preferences.default_denoise.or(Some(if target.kind=="action"{0.55}else{0.65})),
                local_url:Some(job.preferences.local_url.clone()),
                cfg:job.preferences.default_cfg.or(Some(7.0)),
                cloud_base_url:(!job.preferences.cloud_base_url.trim().is_empty()).then_some(job.preferences.cloud_base_url.clone()),
                custom_workflow_json:(!job.preferences.custom_workflow_json.trim().is_empty()).then_some(job.preferences.custom_workflow_json.clone()),
                grid_cols:Some(cols),
                grid_rows:Some(rows),
            };
            {let _guard=state.lock_io("制作进度暂时不可用")?;job.steps[index].view.status="running".into();job.message=format!("正在生成{}（{}×{}），请稍候…",job.steps[index].view.label, width, height);save(store,job)?;emit_progress(app, job);}
            let prepared=generation::prepare_material_generation(app.clone(),input).await?;
            {let _guard=state.lock_io("发送前检查暂时不可用")?;check_context(store,&state,job,true)?;if stopped(store,job,flag)?{return Ok(());}}
            let token=if prepared.external{Some(generation::confirm_material_generation(app.clone(),prepared.request_id.clone())?.confirmation_token)}else{None};
            let (candidate,fingerprint)=generation::generate_material_tracked(app.clone(),prepared.request_id,token,retry_unconfirmed.take()).await?;
            {
                let _guard=state.lock_io("生成结果保存暂时不可用")?;
                job.steps[index].candidate_hash=Some(generation::maker_candidate_hash(store,&job.pet_id,&candidate.id)?);
                job.steps[index].candidate_id=Some(candidate.id);job.steps[index].view.status="generated".into();save(store,job)?;
                emit_progress(app, job);
                check_context(store,&state,job,true)?;
            }
            generation::complete_cloud_submission(store,&state,fingerprint.as_deref())?;
        }
        {let _guard=state.lock_io("整理准备暂时不可用")?;check_context(store,&state,job,true)?;if stopped(store,job,flag)?{return Ok(());}job.message=format!("正在智能抠图并对齐{}的体量与脚底基线…",job.steps[index].view.label);save(store,job)?;emit_progress(app, job);}
        let id=job.steps[index].candidate_id.clone().ok_or_else(||"生成候选丢失，已停止".to_string())?;
        if generation::maker_read_candidate(store,&job.pet_id,&id)?.target.as_ref()!=Some(&job.steps[index].view.target){return Err("候选用途在整理前发生变化，已停止".into());}
        if Some(generation::maker_candidate_hash(store,&job.pet_id,&id)?)!=job.steps[index].candidate_hash {return Err("生成候选在整理前发生变化，已停止".into());}
        let normalize=job.steps[index].view.target.kind=="action";
        let preview=generation::preview_generated_material(app.clone(),state.clone(),id.clone(),job.pet_id.clone(),normalize,true)?;
        if !preview.can_import{let _=generation::discard_generation_preview(app.clone(),preview.preview_id);return Err("候选无法整理为目标尺寸，已保留原图，请检查后继续".into());}
        let processed={let _guard=state.lock_io("整理结果保存暂时不可用")?;
            generation::maker_save_processed(store,&job.pet_id,&id,&preview.preview_url)?};
        generation::discard_generation_preview(app.clone(),preview.preview_id)?;
        {let _guard=state.lock_io("制作结果记录暂时不可用")?;check_context(store,&state,job,true)?;
            job.steps[index].processed_hash=Some(generation::maker_candidate_hash(store,&job.pet_id,&processed.id)?);job.steps[index].processed_id=Some(processed.id.clone());
            job.steps[index].view.warnings=preview.warnings;job.steps[index].view.width=processed.width;job.steps[index].view.height=processed.height;job.steps[index].view.status="completed".into();job.steps[index].view.error.clear();
            job.steps[index].view.quality_badges=compute_quality_badges(&job.steps[index].view, processed.has_transparency);
            save(store,job)?;
        }
        emit_progress(app, job);
    }
    if pause_for_identity(app,&state,store,job,flag)? {return Ok(());}
    let _guard=state.lock_io("候选汇总暂时不可用")?;if stopped(store,job,flag)?{return Ok(());}
    job.retry_step_id=None;job.current_step.clear();
    if job.steps.iter().filter(|s| s.view.enabled).all(|step|matches!(step.view.status.as_str(),"completed"|"committed")) {
        job.status="review".into();job.message="候选已制作完成。请通过质检台核对透明底、洋葱皮和基线后一键保存陪伴。".into();
    } else {
        job.status="stopped".into();job.message="本条候选已重做。其他未完成步骤还没有发送，可检查后继续。".into();
    }
    save(store,job)?;emit_progress(app, job);Ok(())
}

fn pause_for_identity(app:&AppHandle,state:&AppState,store:&RuntimeStore,job:&mut StoredJob,flag:&AtomicBool)->Result<bool,String> {
    if !requires_identity_review(job){return Ok(false);}
    let _guard=state.lock_io("主形象审核暂时不可用")?;
    check_context(store,state,job,true)?;
    if stopped(store,job,flag)?{return Ok(true);}
    job.status="identity_review".into();job.current_step.clear();
    job.message="请先确认主形象，满意后再继续生成勾选的动作。".into();
    save(store,job)?;
    emit_progress(app, job);
    Ok(true)
}

#[tauri::command]
pub fn commit_pet_maker(app:AppHandle,state:State<'_,AppState>,job_id:String,reviewed:bool)->ResultCommand<PetMakerJob> {
    if !reviewed{return Err("请先检查所有候选并明确确认保存".into());}
    let store=RuntimeStore::locate(&app)?;let (_run,flag)=acquire(&store,&job_id)?;
    let mut job={let _guard=state.lock_io("候选保存暂时不可用")?;let mut job=load(&store,&job_id)?;reconcile_import(&store,&mut job)?;
        if job.status=="committed"{return Ok(view(&store,&job,true)?);}
        if !job.steps.iter().filter(|s| s.view.enabled).all(|s|matches!(s.view.status.as_str(),"completed"|"committed")){return Err("还有未完成的候选，尚未保存".into());}check_local_context(&store,&job)?;job};
    for index in 0..job.steps.len(){
        if !job.steps[index].view.enabled || job.steps[index].view.status=="committed"{continue;}
        {let _guard=state.lock_io("候选检查暂时不可用")?;check_local_context(&store,&job)?;if stopped(&store,&mut job,&flag)?{return Ok(view(&store,&job,true)?);}}
        let id=job.steps[index].processed_id.clone().ok_or_else(||"整理后的候选不可用".to_string())?;
        if generation::maker_read_candidate(&store,&job.pet_id,&id)?.target.as_ref()!=Some(&job.steps[index].view.target){return Err("候选用途在验收后变化，未覆盖素材".into());}
        if Some(generation::maker_candidate_hash(&store,&job.pet_id,&id)?)!=job.steps[index].processed_hash{return Err("候选在验收后变化，未覆盖素材".into());}
        {let _guard=state.lock_io("导入意图记录暂时不可用")?;check_local_context(&store,&job)?;
            if job.import_intent.is_none(){job.import_intent=Some(import_intent(&store,&job,index)?);save(&store,&mut job)?;}
            if let Some(intent)=job.import_intent.as_ref().filter(|intent|!intent.atlas_inputs.is_empty()){verify_basic_inputs(&store,&job.pet_id,intent,false)?;}}
        // 每一项保存前重新获取现有材料预览，避免上一项导入改变family版本后旧票据失效。
        let preview=generation::preview_generated_material(app.clone(),state.clone(),id.clone(),job.pet_id.clone(),false,false)?;
        if let Err(error)=generation::import_generated_material(app.clone(),state.clone(),id,job.pet_id.clone(),preview.preview_id,true){
            let _guard=state.lock_io("保存失败记录暂时不可用")?;
            // 导入只写本机，保留意图供下次对账；重试保存不应重新进入模型制作。
            job.status="review".into();job.error=error.message.clone();job.message="素材未全部保存，候选已保留；检查原因后可继续保存。".into();save(&store,&mut job)?;return Err(error);
        }
        let _guard=state.lock_io("保存结果记录暂时不可用")?;
        if !reconcile_import(&store,&mut job)?{return Err("保存返回成功但目标登记尚未符合预期，已保留候选和导入意图，请检查后继续。".into());}
    }
    let _guard=state.lock_io("保存完成记录暂时不可用")?;job.status="committed".into();job.message="素材已保存到这只宠物；陪伴状态保持原样，可在准备完成后选择让它陪伴。".into();job.error.clear();save(&store,&mut job)?;let _=app.emit("runtime-changed",());Ok(view(&store,&job,true)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_job()->(RuntimeStore,StoredJob){
        let store=RuntimeStore::temp_test("maker");let now=stamp();
        let job=StoredJob{id:Uuid::new_v4().simple().to_string(),pet_id:"qa-maker".into(),goal:"basic_pack".into(),description:"虚构人物轻轻招手".into(),status:"running".into(),steps:vec![step("identity","主形象".into(),identity_target())],current_step:"identity".into(),error:String::new(),error_code:String::new(),message:String::new(),provider_id:"qa".into(),model:"qa-model".into(),preferences:GenerationPreferences::default(),reference_id:None,reference_asset:String::new(),reference_asset_hash:String::new(),pet_hash:"qa-pet-hash".into(),configuration_hash:"qa-config-hash".into(),ai_revision:0,session_id:session_id().into(),import_intent:None,accepted_identity_hash:None,retry_step_id:None,text_destination:None,reference_snapshot_hash:None,confirmation_count:2,session_scope_authorized:false,expires:epoch()+600,planned:true,created_at:now.clone(),updated_at:now};(store,job)
    }
    #[test]
    fn maker_input_rejects_missing_action_and_unbounded_instructions(){
        let input=PetMakerInput{pet_id:"qa".into(),goal:"single_action".into(),description:"点头".into(),target:None,selected_actions:None};assert!(validate_description(&input).is_err());
        let input=PetMakerInput{goal:"basic_pack".into(),description:"a".repeat(1601),..input};assert!(validate_description(&input).is_err());
    }
    #[test]
    fn maker_progress_and_quality_badges_reflect_enabled_steps_only() {
        let (_, mut job) = fixture_job();
        let mut s2 = step("waving", "招手".into(), action_target("waving", 4));
        s2.view.enabled = false;
        job.steps.push(s2);
        job.steps[0].view.status = "completed".into();
        job.steps[0].view.width = 512;
        job.steps[0].view.height = 512;
        assert_eq!(progress_percent_for(&job), 100);
        let badges = compute_quality_badges(&job.steps[0].view, true);
        assert!(badges.iter().any(|b| b.contains("透明底通过")));
        assert!(badges.iter().any(|b| b.contains("512×512")));
    }
    #[test]
    fn maker_preserves_five_slot_protocol_and_reference_confirmation(){
        assert_eq!(BASIC.iter().map(|x|x.1).collect::<Vec<_>>(),vec![6,8,8,4,5]);assert!(valid_job_id("../outside").is_err());
        assert!(generation::validate_target(&identity_target()).is_ok());
    }
    #[test]
    fn maker_ledger_retains_completed_candidate_without_serializing_preview_or_auto_retry(){
        let (store,mut job)=fixture_job();
        job.steps[0].view.status="completed".into();job.steps[0].view.preview_url="data:image/png;base64,qa-preview-not-persisted".into();job.steps[0].view.original_preview_url="data:image/png;base64,qa-original-not-persisted".into();job.steps[0].candidate_id=Some("b".repeat(32));
        let mut pending=step("waving","招手".into(),GenerationTarget{kind:"action".into(),action_id:Some("waving".into()),action_label:Some("招手".into()),frame_count:4});pending.view.status="running".into();job.steps.push(pending);
        save(&store,&mut job).unwrap();let raw=fs::read_to_string(job_folder(&store).unwrap().join(format!("{}.json",job.id))).unwrap();
        assert!(!raw.contains("qa-preview-not-persisted"));
        assert!(!raw.contains("qa-original-not-persisted"));
        let mut reopened=load(&store,&job.id).unwrap();recover_interrupted(&store,&mut reopened).unwrap();
        assert_eq!(reopened.status,"interrupted");assert_eq!(reopened.confirmation_count,0);
        assert_eq!(reopened.steps[0].view.status,"completed");assert_eq!(reopened.steps[0].candidate_id,Some("b".repeat(32)));
        assert_eq!(reopened.steps[1].view.status,"interrupted");assert!(reopened.message.contains("可能再次使用额度"));
        // 历史列表只返回状态；即使旧候选已不可读，也不在列表中读取120张图片。
        let lightweight=view(&store,&reopened,false).unwrap();assert!(lightweight.reference_preview_url.is_empty());assert!(lightweight.steps.iter().all(|s|s.preview_url.is_empty()&&s.original_preview_url.is_empty()&&s.prompt.is_empty()&&s.durations.is_empty()));
    }
    #[test]
    fn maker_stop_keeps_finished_work_and_revokes_cloud_confirmation(){
        let (store,mut job)=fixture_job();job.preferences.provider="modelscope".into();assert_eq!(required(&job),2);
        job.steps[0].view.status="completed".into();job.steps[0].candidate_id=Some("c".repeat(32));
        assert!(stopped(&store,&mut job,&AtomicBool::new(true)).unwrap());
        let stored=load(&store,&job.id).unwrap();assert_eq!(stored.status,"stopped");assert_eq!(stored.confirmation_count,0);assert_eq!(stored.steps[0].candidate_id,Some("c".repeat(32)));
    }
    fn marker_image(frames:u32)->image::RgbaImage {
        // 协议哨兵像素，仅用于隔离单测，不是宠物或验收美术素材。
        let mut image=image::RgbaImage::new(192*frames,208);
        for frame in 0..frames{image.put_pixel(192*frame+96,180,image::Rgba([230,180,90,255]));image.put_pixel(192*frame+97,180,image::Rgba([22,33,44,120]));}
        image.put_pixel(0,0,image::Rgba([10,20,30,0]));image
    }
    fn fixture_material(target:GenerationTarget,status:&str)->(RuntimeStore,StoredJob,PathBuf){
        let (store,mut job)=fixture_job();
        store.write_value("pet-family.json",&json!({"current_pet_id":"another-pet","pets":[{"id":job.pet_id,"display_name":"隔离制作哨兵","status":status,"species":"虚构角色","supported_actions":[],"extension_assets":[],"unknown_marker":"必须保留"}]})).unwrap();
        store.write_value("desktop-pet-settings.json",&json!({"ai_timeout":60})).unwrap();
        let id=Uuid::new_v4().simple().to_string();let folder=store.root().join("generation/candidates");fs::create_dir_all(&folder).unwrap();
        let source=folder.join(format!("{id}.png"));marker_image(target.frame_count).save(&source).unwrap();
        store.write_value(&format!("generation/candidates/{id}.json"),&json!({"pet_id":job.pet_id,"provider":"qa-marker","kind":"generated","target":target})).unwrap();
        let mut item=step(target.action_id.as_deref().unwrap_or("identity"),"隔离哨兵".into(),target.clone());item.view.status="completed".into();item.processed_id=Some(id.clone());item.processed_hash=Some(generation::maker_candidate_hash(&store,&job.pet_id,&id).unwrap());
        job.steps=vec![item];job.status="review".into();job.pet_hash=pet_hash(&store,&job.pet_id).unwrap();job.configuration_hash=configuration_hash(&store).unwrap();(store,job,source)
    }
    fn import_fixture(store:&RuntimeStore,job:&StoredJob,index:usize,source:&std::path::Path)->Vec<crate::models::ImportedAsset>{
        let target=&job.steps[index].view.target;
        content::import_asset_files(store,&crate::models::AssetImportRequest{pet_id:job.pet_id.clone(),kind:target.kind.clone(),action_id:target.action_id.clone(),action_label:target.action_label.clone(),story_id:None},vec![source.to_path_buf()]).unwrap()
    }
    fn action_target(id:&str,frames:u32)->GenerationTarget{GenerationTarget{kind:"action".into(),action_id:Some(id.into()),action_label:Some("测试动作".into()),frame_count:frames}}
    fn prepare_cloud_confirmation_fixture(job:&mut StoredJob) {
        job.status="prepared".into();
        job.preferences.provider="modelscope".into();
        job.confirmation_count=0;
        job.accepted_identity_hash=job.steps[0].processed_hash.clone();
        job.steps.push(step("waving","招手".into(),action_target("waving",4)));
    }
    #[test]
    fn maker_cloud_scope_excludes_actions_until_the_same_identity_is_accepted() {
        let (_,mut job)=fixture_job();
        job.preferences.provider="modelscope".into();
        job.steps.push(step("waving","招手".into(),action_target("waving",4)));
        assert_eq!(image_request_count(&job),1);
        job.steps[0].view.status="completed".into();
        job.steps[0].processed_hash=Some("accepted-image-hash".into());
        assert!(requires_identity_review(&job));
        assert_eq!(image_request_count(&job),0);
        job.accepted_identity_hash=job.steps[0].processed_hash.clone();
        assert!(!requires_identity_review(&job));
        assert_eq!(image_request_count(&job),1);
        job.steps[0].processed_hash=Some("different-image-hash".into());
        assert_eq!(image_request_count(&job),0);
    }
    #[test]
    fn maker_reopens_only_selected_action_and_requires_fresh_cloud_confirmation() {
        let (_,mut job)=fixture_job();
        job.steps.clear();
        job.status="review".into();
        job.preferences.provider="modelscope".into();
        job.reference_id=Some("retained-reference".into());
        let mut waving=step("waving","招手".into(),action_target("waving",4));
        waving.view.status="completed".into();waving.candidate_id=Some("first-original".into());
        let mut jumping=step("jumping","跳跃".into(),action_target("jumping",5));
        jumping.view.status="completed".into();jumping.candidate_id=Some("retained-original".into());
        job.steps.extend([waving,jumping,step("idle","待机".into(),action_target("idle",6))]);
        reopen_step(&mut job,"waving").unwrap();
        assert_eq!(job.retry_step_id.as_deref(),Some("waving"));
        assert_eq!(job.steps[0].candidate_id,None);
        assert!(job.steps[0].retry_seed.is_some());
        assert_eq!(job.steps[1].candidate_id.as_deref(),Some("retained-original"));
        assert_eq!(job.reference_id.as_deref(),Some("retained-reference"));
        assert!(!in_run_scope(&job,&job.steps[2]));
        assert_eq!(image_request_count(&job),1);
        assert_eq!(required(&job),2);
        assert_eq!(job.confirmation_count,0);
    }
    #[test]
    fn maker_cloud_text_requires_confirmation_even_when_images_stay_local() {
        let (_,mut job)=fixture_job();
        job.planned=false;
        job.text_destination=remote_text_destination("https://example.test/compat?secret=redacted");
        assert_eq!(job.text_destination.as_deref(),Some("https://example.test"));
        assert_eq!(required(&job),2);
        job.text_destination=remote_text_destination("http://[::1]:11434/v1");
        assert_eq!(job.text_destination,None);
        assert_eq!(required(&job),0);
    }
    #[test]
    fn maker_same_session_key_rotation_cannot_rebind_old_confirmation(){
        let (store,mut job,_)=fixture_material(identity_target(),"draft");let state=AppState::default();prepare_cloud_confirmation_fixture(&mut job);
        confirm_external(&store,&state,&mut job).unwrap();let public_hash=configuration_hash(&store).unwrap();
        // 文本/图片换Key和同值配置保存都走同一invalidate入口；公开摘要仍相同。
        state.invalidate_material_configuration();assert_eq!(configuration_hash(&store).unwrap(),public_hash);
        assert!(confirm_external(&store,&state,&mut job).is_err());assert_eq!(job.confirmation_count,1);
        job.confirmation_count=2;assert!(check_context(&store,&state,&job,true).is_err());assert_eq!(job.ai_revision,0);
    }
    #[test]
    fn maker_companion_switch_epoch_does_not_invalidate_material_confirmation(){
        let (store,mut job,_)=fixture_material(identity_target(),"draft");let state=AppState::default();prepare_cloud_confirmation_fixture(&mut job);
        confirm_external(&store,&state,&mut job).unwrap();state.invalidate_ai_configuration();
        assert_eq!(state.ai_configuration_revision(),1);assert_eq!(state.material_configuration_revision(),0);assert!(check_context(&store,&state,&job,true).is_ok());
        confirm_external(&store,&state,&mut job).unwrap();assert_eq!(job.confirmation_count,2);
        state.invalidate_material_configuration();assert!(check_context(&store,&state,&job,true).is_err());
    }
    #[test]
    fn maker_cross_session_revokes_old_scope_until_two_explicit_confirmations(){
        let (store,mut job,_)=fixture_material(identity_target(),"draft");let state=AppState::default();state.invalidate_material_configuration();
        prepare_cloud_confirmation_fixture(&mut job);job.session_id="previous-process".into();job.confirmation_count=2;save(&store,&mut job).unwrap();
        let mut reopened=load(&store,&job.id).unwrap();recover_interrupted(&store,&mut reopened).unwrap();
        assert_eq!(reopened.status,"interrupted");assert_eq!(reopened.confirmation_count,0);assert_eq!(reopened.expires,0);assert_ne!(reopened.session_id,session_id());assert!(check_session(&state,&reopened).is_err());
        confirm_external(&store,&state,&mut reopened).unwrap();assert_eq!(reopened.confirmation_count,1);assert_eq!(reopened.session_id,session_id());assert_eq!(reopened.ai_revision,1);
        confirm_external(&store,&state,&mut reopened).unwrap();assert_eq!(reopened.confirmation_count,2);assert!(check_context(&store,&state,&reopened,true).is_ok());assert_eq!(reopened.steps[0].view.status,"completed");
    }
    #[test]
    fn maker_import_success_then_ledger_write_failure_recovers_and_continues_next_step(){
        let (store,mut job,source)=fixture_material(identity_target(),"draft");
        let mut next=job.steps[0].clone();next.view.step_id="idle".into();next.view.target=action_target("idle",6);
        let next_id=Uuid::new_v4().simple().to_string();let next_source=store.root().join(format!("generation/candidates/{next_id}.png"));marker_image(6).save(&next_source).unwrap();
        store.write_value(&format!("generation/candidates/{next_id}.json"),&json!({"pet_id":job.pet_id,"provider":"qa-marker","kind":"generated","target":next.view.target})).unwrap();
        next.processed_id=Some(next_id.clone());next.processed_hash=Some(generation::maker_candidate_hash(&store,&job.pet_id,&next_id).unwrap());job.steps.push(next);
        job.import_intent=Some(import_intent(&store,&job,0).unwrap());save(&store,&mut job).unwrap();
        let original=import_fixture(&store,&job,0,&source).remove(0).asset_path;
        FAIL_NEXT_SAVE.with(|flag|flag.set(true));let failure=reconcile_import(&store,&mut job);FAIL_NEXT_SAVE.with(|flag|flag.set(false));assert!(failure.unwrap_err().contains("账本写入失败"));
        let mut reopened=load(&store,&job.id).unwrap();assert_eq!(reopened.steps[0].view.status,"completed");assert!(reopened.import_intent.is_some());
        assert!(reconcile_import(&store,&mut reopened).unwrap());assert_eq!(reopened.steps[0].view.status,"committed");assert!(!reconcile_import(&store,&mut reopened).unwrap());
        assert_eq!(pet_value(&store,&job.pet_id).unwrap()["identity_image"],original);assert_eq!(reopened.steps[1].view.status,"completed");
        reopened.import_intent=Some(import_intent(&store,&reopened,1).unwrap());save(&store,&mut reopened).unwrap();import_fixture(&store,&reopened,1,&next_source);assert!(reconcile_import(&store,&mut reopened).unwrap());
        assert!(reopened.steps.iter().all(|s|s.view.status=="committed"));assert_eq!(pet_value(&store,&job.pet_id).unwrap()["identity_image"],original);assert_eq!(store.read_value("pet-family.json").unwrap()["current_pet_id"],"another-pet");
    }
    #[test]
    fn maker_import_intent_does_not_claim_unrelated_pet_changes_or_wrong_pixels(){
        let (store,mut job,source)=fixture_material(identity_target(),"draft");job.import_intent=Some(import_intent(&store,&job,0).unwrap());save(&store,&mut job).unwrap();assert!(!reconcile_import(&store,&mut job).unwrap());
        let imported=import_fixture(&store,&job,0,&source).remove(0);let mut changed=store.read_value("pet-family.json").unwrap();changed["pets"][0]["display_name"]=json!("另一次修改");store.write_value("pet-family.json",&changed).unwrap();assert!(reconcile_import(&store,&mut job).is_err());
        changed["pets"][0]["display_name"]=json!("隔离制作哨兵");store.write_value("pet-family.json",&changed).unwrap();
        let mut wrong=marker_image(1);wrong.put_pixel(0,0,image::Rgba([255,0,0,255]));wrong.save(store.root().join(imported.asset_path)).unwrap();assert!(reconcile_import(&store,&mut job).is_err());assert!(job.import_intent.is_some());
    }
    #[test]
    fn maker_preview_durations_match_runtime_bounds_without_changing_registration(){
        let (store,job,_)=fixture_material(action_target("custom:duration-bounds",3),"ready");
        let mut family=store.read_value("pet-family.json").unwrap();
        family["pets"][0]["extension_assets"]=json!([{"id":"custom:duration-bounds","strip":"old.png","durations":[1,1200,5000],"frames":3}]);
        store.write_value("pet-family.json",&family).unwrap();let before=fs::read(store.root().join("pet-family.json")).unwrap();
        assert_eq!(generation::expected_target_durations(&store,&job.pet_id,&job.steps[0].view.target).unwrap(),vec![40,1200,1200]);
        assert_eq!(fs::read(store.root().join("pet-family.json")).unwrap(),before);
    }
    #[test]
    fn maker_original_and_processed_previews_preserve_eight_frame_dimensions(){
        use base64::Engine;
        let (store,mut job,source)=fixture_material(action_target("custom:full-preview",8),"ready");
        job.steps[0].candidate_id=job.steps[0].processed_id.clone();job.steps[0].candidate_hash=job.steps[0].processed_hash.clone();
        let original=image::open(source).unwrap().to_rgba8();let result=view(&store,&job,true).unwrap();
        for url in [&result.steps[0].original_preview_url,&result.steps[0].preview_url] {
            let bytes=base64::engine::general_purpose::STANDARD.decode(url.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
            let preview=image::load_from_memory(&bytes).unwrap().to_rgba8();
            assert_eq!((preview.width(),preview.height()),(1536,208));assert_eq!(preview,original);
        }
    }
    #[test]
    fn maker_ready_extension_receipt_preserves_durations_and_other_actions(){
        let (store,mut job,source)=fixture_material(action_target("idle",6),"ready");let mut family=store.read_value("pet-family.json").unwrap();
        family["pets"][0]["supported_actions"]=json!(["idle","custom:keep"]);family["pets"][0]["extension_assets"]=json!([{"id":"idle","strip":"old.png","durations":[101,102,103,104,105,106],"frames":6},{"id":"custom:keep","strip":"keep.png","unknown_marker":"保留"}]);store.write_value("pet-family.json",&family).unwrap();job.pet_hash=pet_hash(&store,&job.pet_id).unwrap();
        assert_eq!(generation::expected_target_durations(&store,&job.pet_id,&job.steps[0].view.target).unwrap(),vec![101,102,103,104,105,106]);
        job.import_intent=Some(import_intent(&store,&job,0).unwrap());save(&store,&mut job).unwrap();import_fixture(&store,&job,0,&source);
        let mut reopened=load(&store,&job.id).unwrap();assert!(reconcile_import(&store,&mut reopened).unwrap());let pet=pet_value(&store,&job.pet_id).unwrap();assert_eq!(pet["extension_assets"][0]["durations"],json!([101,102,103,104,105,106]));assert_eq!(pet["extension_assets"][1],family["pets"][0]["extension_assets"][1]);
    }
    #[test]
    fn maker_last_basic_action_receipt_checks_real_atlas_and_recovers_after_restart(){
        let (store,mut job,source)=fixture_material(action_target("jumping",5),"draft");
        assert_eq!(generation::expected_target_durations(&store,&job.pet_id,&job.steps[0].view.target).unwrap(),vec![80,75,90,95,140]);
        for (id,frames) in BASIC.iter().take(4){let path=store.root().join(format!("qa-{id}.png"));marker_image(*frames).save(&path).unwrap();let mut prior=job.clone();prior.steps[0].view.target=action_target(id,*frames);import_fixture(&store,&prior,0,&path);}
        job.pet_hash=pet_hash(&store,&job.pet_id).unwrap();job.import_intent=Some(import_intent(&store,&job,0).unwrap());assert_eq!(job.import_intent.as_ref().unwrap().atlas_inputs.len(),5);save(&store,&mut job).unwrap();import_fixture(&store,&job,0,&source);
        let mut reopened=load(&store,&job.id).unwrap();let atlas_path=store.root().join(format!("family/{}/spritesheet.png",job.pet_id));let original=fs::read(&atlas_path).unwrap();let mut wrong=image::open(&atlas_path).unwrap().to_rgba8();wrong.put_pixel(1535,1039,image::Rgba([255,0,0,255]));wrong.save(&atlas_path).unwrap();assert!(reconcile_import(&store,&mut reopened).is_err());fs::write(&atlas_path,original).unwrap();
        assert!(reconcile_import(&store,&mut reopened).unwrap());assert_eq!(reopened.steps[0].view.status,"committed");assert_eq!(pet_value(&store,&job.pet_id).unwrap()["status"],"ready");
    }
    #[test]
    fn maker_last_basic_atlas_failure_recovers_exact_intermediate_and_only_reimports_that_step(){
        let (store,mut job,source)=fixture_material(action_target("jumping",5),"draft");
        for (id,frames) in BASIC.iter().take(4){let path=store.root().join(format!("qa-{id}.png"));marker_image(*frames).save(&path).unwrap();let mut prior=job.clone();prior.steps[0].view.target=action_target(id,*frames);import_fixture(&store,&prior,0,&path);}
        // 令末行登记确实改变family，随后用隔离目录阻挡spritesheet文件替换，触发真实content的后半段错误。
        let mut family=store.read_value("pet-family.json").unwrap();family["pets"][0]["draft_action_exclusions"]=json!(["jumping"]);store.write_value("pet-family.json",&family).unwrap();
        job.pet_hash=pet_hash(&store,&job.pet_id).unwrap();job.import_intent=Some(import_intent(&store,&job,0).unwrap());save(&store,&mut job).unwrap();
        let atlas_path=store.root().join(format!("family/{}/spritesheet.png",job.pet_id));fs::create_dir(&atlas_path).unwrap();
        let target=&job.steps[0].view.target;
        let result=content::import_asset_files(&store,&crate::models::AssetImportRequest{pet_id:job.pet_id.clone(),kind:"action".into(),action_id:target.action_id.clone(),action_label:target.action_label.clone(),story_id:None},vec![source.clone()]);
        assert!(result.is_err());let partial=pet_value(&store,&job.pet_id).unwrap();assert_eq!(partial["status"],"draft");assert!(partial["supported_actions"].as_array().unwrap().contains(&json!("jumping")));assert_eq!(partial["draft_action_exclusions"],json!([]));
        assert_eq!(job.import_intent.as_ref().unwrap().intermediate_pet_hash.as_deref(),Some(value_hash(&partial).unwrap().as_str()));
        let mut reopened=load(&store,&job.id).unwrap();assert!(!reconcile_import(&store,&mut reopened).unwrap());assert_eq!(reopened.steps[0].view.status,"completed");assert!(reopened.import_intent.is_some());assert_eq!(reopened.pet_hash,value_hash(&partial).unwrap());
        // 不能把在此期间的其他资料变化当成允许的中间状态。
        let mut unrelated=store.read_value("pet-family.json").unwrap();unrelated["pets"][0]["unknown_marker"]=json!("另一次编辑");store.write_value("pet-family.json",&unrelated).unwrap();assert!(reconcile_import(&store,&mut reopened).is_err());unrelated["pets"][0]["unknown_marker"]=json!("必须保留");store.write_value("pet-family.json",&unrelated).unwrap();
        // 保存测试障碍，不删除任何目录；两条绝对路径均限定在本次隔离fixture。
        let fixture_root=store.root().canonicalize().unwrap();assert!(atlas_path.canonicalize().unwrap().starts_with(&fixture_root));let preserved=fixture_root.join("qa-atlas-obstacle-preserved");assert!(preserved.starts_with(&fixture_root));fs::rename(&atlas_path,&preserved).unwrap();
        let before_inputs=reopened.import_intent.as_ref().unwrap().atlas_inputs.clone();verify_basic_inputs(&store,&job.pet_id,reopened.import_intent.as_ref().unwrap(),false).unwrap();
        import_fixture(&store,&reopened,0,&source);assert!(reconcile_import(&store,&mut reopened).unwrap());assert_eq!(reopened.steps[0].view.status,"committed");assert_eq!(pet_value(&store,&job.pet_id).unwrap()["status"],"ready");
        for (path,expected) in before_inputs{assert_eq!(pixels_hash_for_asset(&store,&path).unwrap(),expected);}assert_eq!(generation::maker_candidate_hash(&store,&job.pet_id,reopened.steps[0].processed_id.as_deref().unwrap()).unwrap(),reopened.steps[0].processed_hash.clone().unwrap());
    }
}
