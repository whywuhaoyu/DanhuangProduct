use crate::models::{
    AiStatusSummary, ArchivePetSummary, ChatMessage, ChatSendResult, ChatSnapshot, ProviderSummary,
    ProviderTestResult, ProviderUpdateInput, ReminderHistoryEvent, ReminderStats, StoryInput,
    StorySummary, TodoInput, TodoSummary, TodoUpdateInput,
};
use crate::runtime::{clean_optional_text, clean_text, now_text, validate_pet_id, RuntimeStore};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::{Duration as ChronoDuration, Local, NaiveDateTime, NaiveTime};
use reqwest::Client;
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::env;
use std::time::Duration;
use uuid::Uuid;

const PROVIDERS_FILE: &str = "danhuang-ai-providers.json";
const TODOS_FILE: &str = "danhuang-todos.json";
const REMINDER_HISTORY_FILE: &str = "danhuang-reminder-history.json";

pub fn ai_status(store: &RuntimeStore) -> Result<AiStatusSummary, String> {
    let providers = providers_value(store)?;
    let settings = store.settings_summary()?;
    let active_id = active_provider_id(&providers);
    let provider = provider_value(&providers, &active_id).unwrap_or(&Value::Null);
    let name = value_string(provider, "display_name", &active_id);
    let model = provider_model(provider);
    let key_configured = provider_key_configured(provider);
    let status_text = if !settings.ai_enabled {
        "本地陪伴模式".to_string()
    } else if key_configured {
        format!("云端陪聊已开启：{name} / {model}")
    } else {
        format!("{name} 尚未配置接口密钥，当前使用本地陪伴")
    };

    Ok(AiStatusSummary {
        enabled: settings.ai_enabled,
        fallback_enabled: settings.ai_fallback_enabled,
        active_provider_id: active_id,
        active_provider_name: name,
        model,
        key_configured,
        status_text,
    })
}

pub fn list_providers(store: &RuntimeStore) -> Result<Vec<ProviderSummary>, String> {
    let providers = providers_value(store)?;
    let active = active_provider_id(&providers);
    let Some(items) = providers.get("providers").and_then(Value::as_object) else {
        return Err("AI 服务配置格式不正确".to_string());
    };
    let mut result = Vec::new();
    for (id, provider) in items {
        result.push(ProviderSummary {
            id: id.clone(),
            display_name: value_string(provider, "display_name", id),
            api_format: value_string(provider, "api_format", "chat_completions"),
            base_url: value_string(provider, "base_url", ""),
            model: provider_model(provider),
            default_model: value_string(provider, "default_model", ""),
            models: value_string_array(provider, "models"),
            enabled: value_bool(provider, "enabled", true),
            active: id == &active,
            key_configured: provider_key_configured(provider),
            recommendation: value_string(provider, "model_recommendation", ""),
            diagnostic_hint: value_string(
                provider,
                "diagnostic_hint",
                "请检查接口地址、模型、接口密钥和账户额度。",
            ),
        });
    }
    Ok(result)
}

pub fn update_provider(
    store: &RuntimeStore,
    input: ProviderUpdateInput,
) -> Result<Vec<ProviderSummary>, String> {
    let mut providers = providers_value(store)?;
    let provider = providers
        .get_mut("providers")
        .and_then(Value::as_object_mut)
        .and_then(|items| items.get_mut(&input.provider_id))
        .ok_or_else(|| "没有找到这个 AI 服务".to_string())?;
    let object = provider
        .as_object_mut()
        .ok_or_else(|| "AI 服务配置格式不正确".to_string())?;

    if let Some(base_url) = input.base_url {
        let value = base_url.trim().trim_end_matches('/').to_string();
        if !value.is_empty() && !allowed_base_url(&value) {
            return Err(
                "接口地址必须使用 HTTPS；本机服务只允许 localhost 或 127.0.0.1".to_string(),
            );
        }
        object.insert("base_url".to_string(), Value::String(value));
    }
    if let Some(model) = input.model {
        object.insert(
            "model".to_string(),
            Value::String(clean_optional_text(&model, 120)),
        );
    }
    if let Some(enabled) = input.enabled {
        object.insert("enabled".to_string(), Value::Bool(enabled));
    }
    if input.clear_saved_key.unwrap_or(false) {
        object.insert(
            "encrypted_api_key".to_string(),
            Value::String(String::new()),
        );
    }
    if let Some(api_key) = input.api_key {
        let key = api_key.trim();
        if !key.is_empty() {
            object.insert(
                "encrypted_api_key".to_string(),
                Value::String(dpapi_encrypt(key)?),
            );
        }
    }
    if input.make_active.unwrap_or(false) {
        if let Some(root) = providers.as_object_mut() {
            root.insert(
                "active_provider".to_string(),
                Value::String(input.provider_id.clone()),
            );
        }
    }

    providers
        .as_object_mut()
        .expect("providers root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(PROVIDERS_FILE, &providers)?;
    list_providers(store)
}

pub async fn test_provider(
    store: &RuntimeStore,
    provider_id: &str,
) -> Result<ProviderTestResult, String> {
    let providers = providers_value(store)?;
    let provider = provider_value(&providers, provider_id)
        .ok_or_else(|| "没有找到这个 AI 服务".to_string())?;
    let response = call_provider(
        store,
        provider_id,
        provider,
        "你是桌宠连接检查。请只回复“连接成功”。",
        "请只回复：连接成功。",
        64,
    )
    .await?;
    Ok(ProviderTestResult {
        success: !response.trim().is_empty(),
        message: "连接成功，当前配置可以收到回复。".to_string(),
        provider_id: provider_id.to_string(),
        model: provider_model(provider),
    })
}

pub fn chat_snapshot(store: &RuntimeStore) -> Result<ChatSnapshot, String> {
    let pet = store.current_pet_entry()?;
    let messages = read_chat_messages(store, &pet.id, 100)?;
    let status = ai_status(store)?;
    let todos = list_todos(store, false)?;
    let settings = store.settings_value()?;
    Ok(ChatSnapshot {
        pet_id: pet.id,
        pet_name: pet.display_name,
        messages,
        cloud_status: status.status_text,
        cloud_available: status.enabled && status.key_configured,
        local_fallback_available: status.fallback_enabled,
        todo_count: todos.iter().filter(|item| item.status == "open").count(),
        role_skill: settings
            .get("ai_chat_role_skill")
            .and_then(Value::as_str)
            .unwrap_or("温柔陪伴")
            .to_string(),
    })
}

pub async fn send_chat_message(
    store: &RuntimeStore,
    user_text: &str,
) -> Result<ChatSendResult, String> {
    let text = clean_text(user_text, 4000, "先写点想说的话")?;
    let pet = store.current_pet_entry()?;
    let timestamp = now_text();
    let user_message = ChatMessage {
        id: Uuid::new_v4().to_string(),
        role: "owner".to_string(),
        content: text.clone(),
        time: timestamp.clone(),
        source: "owner".to_string(),
        status: "sent".to_string(),
    };

    let mut reminder_created = None;
    let mut fallback_reason = String::new();
    let (reply, source) = if is_todo_query(&text) {
        (local_todo_reply(store)?, "local-todo".to_string())
    } else if is_time_query(&text) {
        (
            format!("主人，现在是 {}。", Local::now().format("%H:%M")),
            "local-time".to_string(),
        )
    } else if is_reminder_creation(&text) {
        let todo_input = reminder_input_from_text(&text);
        let todo = create_todo(store, todo_input)?;
        let due_text = if todo.due_at.is_empty() {
            "我已经记到待办里了".to_string()
        } else {
            format!("{} 我会来提醒你", display_due_time(&todo.due_at))
        };
        reminder_created = Some(todo);
        (
            format!("好，主人。{due_text}。"),
            "local-reminder".to_string(),
        )
    } else {
        let status = ai_status(store)?;
        if status.enabled && status.key_configured {
            let providers = providers_value(store)?;
            let provider_id = status.active_provider_id.clone();
            let provider = provider_value(&providers, &provider_id)
                .ok_or_else(|| "当前 AI 服务不存在".to_string())?;
            let system = build_system_prompt(store, &pet.display_name)?;
            let prompt = build_user_prompt(store, &pet.id, &text)?;
            match call_provider(store, &provider_id, provider, &system, &prompt, 900).await {
                Ok(answer) => (answer, format!("ai:{provider_id}")),
                Err(error) => {
                    if status.fallback_enabled {
                        fallback_reason = error;
                        (
                            local_companion_reply(&text, &pet.display_name),
                            "local-fallback".to_string(),
                        )
                    } else {
                        return Err(error);
                    }
                }
            }
        } else {
            (
                local_companion_reply(&text, &pet.display_name),
                "local-fallback".to_string(),
            )
        }
    };

    let pet_message = ChatMessage {
        id: Uuid::new_v4().to_string(),
        role: "pet".to_string(),
        content: reply.clone(),
        time: timestamp.clone(),
        source: source.clone(),
        status: "sent".to_string(),
    };
    append_chat_pair(store, &pet.id, &text, &reply, &source, &timestamp)?;
    let _ = store.record_interaction(&pet.id, "talk");

    Ok(ChatSendResult {
        user_message,
        pet_message,
        fallback_reason,
        reminder_created,
    })
}

pub fn list_todos(store: &RuntimeStore, include_deleted: bool) -> Result<Vec<TodoSummary>, String> {
    let value = todos_value(store)?;
    let mut items: Vec<TodoSummary> = value
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(todo_from_value)
        .filter(|item| include_deleted || item.deleted_at.is_empty())
        .collect();
    items.sort_by_key(|item| {
        (
            Reverse(item.pinned),
            item.status != "open",
            item.due_at.is_empty(),
            item.due_at.clone(),
        )
    });
    Ok(items)
}

pub fn reminder_stats(store: &RuntimeStore) -> Result<ReminderStats, String> {
    let todos = list_todos(store, false)?;
    let now = Local::now().naive_local();
    let today = now.date();
    let open: Vec<&TodoSummary> = todos.iter().filter(|item| item.status == "open").collect();
    Ok(ReminderStats {
        open_count: open.len(),
        today_count: open
            .iter()
            .filter(|item| {
                parse_local_datetime(&item.due_at)
                    .map(|value| value.date() == today)
                    .unwrap_or(false)
            })
            .count(),
        overdue_count: open
            .iter()
            .filter(|item| {
                parse_effective_due(item)
                    .map(|value| value < now)
                    .unwrap_or(false)
            })
            .count(),
        important_count: open
            .iter()
            .filter(|item| item.priority == "重要" || item.important_interval_minutes > 0)
            .count(),
    })
}

pub fn create_todo(store: &RuntimeStore, input: TodoInput) -> Result<TodoSummary, String> {
    let title = clean_text(&input.title, 120, "提醒标题不能为空")?;
    let now = now_text();
    let item = json!({
        "id": format!("todo-{}", Uuid::new_v4()),
        "title": title,
        "note": clean_optional_text(input.note.as_deref().unwrap_or(""), 1200),
        "category": clean_optional_text(input.category.as_deref().unwrap_or("生活"), 30),
        "priority": normalize_priority(input.priority.as_deref().unwrap_or("普通")),
        "due_at": normalize_due_text(input.due_at.as_deref().unwrap_or(""))?,
        "repeat": normalize_repeat(input.repeat.as_deref().unwrap_or("none"))?,
        "status": "open",
        "pinned": false,
        "important_interval_minutes": input.important_interval_minutes.unwrap_or(0).min(1440),
        "snooze_until": "",
        "created_at": now,
        "updated_at": now,
        "completed_at": "",
        "deleted_at": "",
        "last_reminded_at": "",
        "remind_count": 0
    });
    let mut todos = todos_value(store)?;
    todos
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "待办文件格式不正确".to_string())?
        .push(item.clone());
    todos
        .as_object_mut()
        .expect("todos root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(TODOS_FILE, &todos)?;
    let summary = todo_from_value(&item);
    append_reminder_history(store, "created", &summary)?;
    Ok(summary)
}

pub fn update_todo(store: &RuntimeStore, input: TodoUpdateInput) -> Result<TodoSummary, String> {
    let mut todos = todos_value(store)?;
    let item = find_todo_mut(&mut todos, &input.id)?;
    let object = item
        .as_object_mut()
        .ok_or_else(|| "待办项目格式不正确".to_string())?;
    if let Some(title) = input.title {
        object.insert(
            "title".to_string(),
            Value::String(clean_text(&title, 120, "提醒标题不能为空")?),
        );
    }
    if let Some(note) = input.note {
        object.insert(
            "note".to_string(),
            Value::String(clean_optional_text(&note, 1200)),
        );
    }
    if let Some(category) = input.category {
        object.insert(
            "category".to_string(),
            Value::String(clean_optional_text(&category, 30)),
        );
    }
    if let Some(priority) = input.priority {
        object.insert(
            "priority".to_string(),
            Value::String(normalize_priority(&priority)),
        );
    }
    if let Some(due_at) = input.due_at {
        object.insert(
            "due_at".to_string(),
            Value::String(normalize_due_text(&due_at)?),
        );
    }
    if let Some(repeat) = input.repeat {
        object.insert(
            "repeat".to_string(),
            Value::String(normalize_repeat(&repeat)?),
        );
    }
    if let Some(interval) = input.important_interval_minutes {
        object.insert(
            "important_interval_minutes".to_string(),
            json!(interval.min(1440)),
        );
    }
    object.insert("updated_at".to_string(), Value::String(now_text()));
    let summary = todo_from_value(item);
    store.write_value(TODOS_FILE, &todos)?;
    append_reminder_history(store, "edited", &summary)?;
    Ok(summary)
}

pub fn set_todo_status(
    store: &RuntimeStore,
    todo_id: &str,
    status: &str,
) -> Result<TodoSummary, String> {
    if !matches!(status, "open" | "done") {
        return Err("待办状态只能是未完成或已完成".to_string());
    }
    let mut todos = todos_value(store)?;
    let mut repeated: Option<Value> = None;
    let summary = {
        let item = find_todo_mut(&mut todos, todo_id)?;
        let object = item
            .as_object_mut()
            .ok_or_else(|| "待办项目格式不正确".to_string())?;
        object.insert("status".to_string(), Value::String(status.to_string()));
        object.insert("updated_at".to_string(), Value::String(now_text()));
        object.insert(
            "completed_at".to_string(),
            Value::String(if status == "done" {
                now_text()
            } else {
                String::new()
            }),
        );
        if status == "open" {
            object.insert("snooze_until".to_string(), Value::String(String::new()));
        }
        let summary = todo_from_value(item);
        if status == "done" && summary.repeat != "none" {
            repeated = next_repeated_item(item, &summary.repeat);
        }
        summary
    };
    if let Some(next_item) = repeated {
        todos
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .expect("todos items checked")
            .push(next_item);
    }
    store.write_value(TODOS_FILE, &todos)?;
    append_reminder_history(
        store,
        if status == "done" {
            "completed"
        } else {
            "reopened"
        },
        &summary,
    )?;
    Ok(summary)
}

pub fn set_todo_pinned(
    store: &RuntimeStore,
    todo_id: &str,
    pinned: bool,
) -> Result<TodoSummary, String> {
    let mut todos = todos_value(store)?;
    let item = find_todo_mut(&mut todos, todo_id)?;
    let object = item
        .as_object_mut()
        .ok_or_else(|| "待办项目格式不正确".to_string())?;
    object.insert("pinned".to_string(), Value::Bool(pinned));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    let summary = todo_from_value(item);
    store.write_value(TODOS_FILE, &todos)?;
    append_reminder_history(store, if pinned { "pinned" } else { "unpinned" }, &summary)?;
    Ok(summary)
}

pub fn snooze_todo(
    store: &RuntimeStore,
    todo_id: &str,
    minutes: u64,
) -> Result<TodoSummary, String> {
    let minutes = minutes.clamp(5, 10080);
    let until = (Local::now().naive_local() + ChronoDuration::minutes(minutes as i64))
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    let mut todos = todos_value(store)?;
    let item = find_todo_mut(&mut todos, todo_id)?;
    let object = item
        .as_object_mut()
        .ok_or_else(|| "待办项目格式不正确".to_string())?;
    object.insert("snooze_until".to_string(), Value::String(until));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    let summary = todo_from_value(item);
    store.write_value(TODOS_FILE, &todos)?;
    append_reminder_history(store, "snoozed", &summary)?;
    Ok(summary)
}

pub fn soft_delete_todo(store: &RuntimeStore, todo_id: &str) -> Result<TodoSummary, String> {
    let mut todos = todos_value(store)?;
    let item = find_todo_mut(&mut todos, todo_id)?;
    let object = item
        .as_object_mut()
        .ok_or_else(|| "待办项目格式不正确".to_string())?;
    object.insert("deleted_at".to_string(), Value::String(now_text()));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    let summary = todo_from_value(item);
    store.write_value(TODOS_FILE, &todos)?;
    append_reminder_history(store, "deleted", &summary)?;
    Ok(summary)
}

pub fn reminder_history(
    store: &RuntimeStore,
    limit: usize,
) -> Result<Vec<ReminderHistoryEvent>, String> {
    let value = store
        .read_value(REMINDER_HISTORY_FILE)
        .unwrap_or_else(|_| json!({"version": 1, "events": []}));
    let events = value
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .rev()
        .take(limit.clamp(1, 200))
        .map(|item| ReminderHistoryEvent {
            time: value_string(item, "time", ""),
            event_type: value_string(item, "type", ""),
            todo_id: value_string(item, "todo_id", ""),
            title: value_string(item, "title", ""),
            category: value_string(item, "category", ""),
            priority: value_string(item, "priority", ""),
            due_at: value_string(item, "due_at", ""),
            repeat: value_string(item, "repeat", "none"),
        })
        .collect();
    Ok(events)
}

pub fn claim_due_reminders(store: &RuntimeStore) -> Result<Vec<TodoSummary>, String> {
    let now = Local::now().naive_local();
    let mut todos = todos_value(store)?;
    let items = todos
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "待办文件格式不正确".to_string())?;
    let mut due = Vec::new();
    for item in items.iter_mut() {
        if due.len() >= 3 {
            break;
        }
        let summary = todo_from_value(item);
        if summary.status != "open" || !summary.deleted_at.is_empty() {
            continue;
        }
        let Some(due_at) = parse_effective_due(&summary) else {
            continue;
        };
        if due_at > now {
            continue;
        }
        let should_repeat = if summary.important_interval_minutes > 0 {
            parse_local_datetime(summary.last_reminded_at.as_str())
                .map(|last| {
                    now - last >= ChronoDuration::minutes(summary.important_interval_minutes as i64)
                })
                .unwrap_or(true)
        } else {
            summary.remind_count == 0
        };
        if !should_repeat {
            continue;
        }
        if let Some(object) = item.as_object_mut() {
            object.insert("last_reminded_at".to_string(), Value::String(now_text()));
            object.insert("remind_count".to_string(), json!(summary.remind_count + 1));
        }
        due.push(todo_from_value(item));
    }
    if !due.is_empty() {
        store.write_value(TODOS_FILE, &todos)?;
        for item in &due {
            append_reminder_history(store, "reminded", item)?;
        }
    }
    Ok(due)
}

pub fn list_stories(store: &RuntimeStore, pet_id: &str) -> Result<Vec<StorySummary>, String> {
    validate_pet_id(pet_id)?;
    let value = stories_value(store, pet_id)?;
    let mut stories: Vec<StorySummary> = value
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(story_from_value)
        .collect();
    stories.sort_by_key(|item| (Reverse(item.pinned), Reverse(item.updated_at.clone())));
    Ok(stories)
}

pub fn upsert_story(store: &RuntimeStore, input: StoryInput) -> Result<StorySummary, String> {
    validate_pet_id(&input.pet_id)?;
    let title = clean_text(&input.title, 120, "故事标题不能为空")?;
    let content = clean_text(&input.content, 20000, "故事内容不能为空")?;
    let mut value = stories_value(store, &input.pet_id)?;
    let entries = value
        .get_mut("entries")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "故事文件格式不正确".to_string())?;
    let story_id = input
        .story_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| format!("story-{}", Uuid::new_v4()));
    if let Some(story) = entries
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(story_id.as_str()))
    {
        let object = story
            .as_object_mut()
            .ok_or_else(|| "故事条目格式不正确".to_string())?;
        object.insert("title".to_string(), Value::String(title));
        object.insert("content".to_string(), Value::String(content));
        object.insert(
            "type".to_string(),
            Value::String(normalize_story_type(
                input.story_type.as_deref().unwrap_or("story"),
            )),
        );
        if let Some(pinned) = input.pinned {
            object.insert("pinned".to_string(), Value::Bool(pinned));
        }
        object.insert("updated_at".to_string(), Value::String(now_text()));
    } else {
        entries.push(json!({
            "id": story_id.clone(),
            "type": normalize_story_type(input.story_type.as_deref().unwrap_or("story")),
            "title": title,
            "content": content,
            "image_refs": [],
            "created_at": now_text(),
            "updated_at": now_text(),
            "pinned": input.pinned.unwrap_or(false)
        }));
    }
    value
        .as_object_mut()
        .expect("stories root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    let relative = stories_relative(&input.pet_id);
    store.write_value(&relative, &value)?;
    list_stories(store, &input.pet_id)?
        .into_iter()
        .find(|story| story.id == story_id)
        .ok_or_else(|| "保存故事后没有找到对应条目".to_string())
}

pub fn archive_summaries(store: &RuntimeStore) -> Result<Vec<ArchivePetSummary>, String> {
    let current = store.current_pet_id()?;
    let mut entries = Vec::new();
    for pet in store.family()?.pets {
        let messages = read_chat_messages(store, &pet.id, 8)?;
        let all_message_count = read_chat_pair_count(store, &pet.id)? * 2;
        let story_count = list_stories(store, &pet.id)
            .map(|items| items.len())
            .unwrap_or(0);
        entries.push(ArchivePetSummary {
            pet: store.pet_summary(&pet),
            companion: store.companion_summary(&pet.id)?,
            chat_message_count: all_message_count,
            story_count,
            recent_messages: messages,
        });
    }
    entries.sort_by_key(|item| item.pet.id != current);
    Ok(entries)
}

fn providers_value(store: &RuntimeStore) -> Result<Value, String> {
    store.read_value(PROVIDERS_FILE)
}

fn active_provider_id(providers: &Value) -> String {
    let requested = value_string(providers, "active_provider", "openai");
    if providers
        .get("providers")
        .and_then(Value::as_object)
        .map(|items| items.contains_key(&requested))
        .unwrap_or(false)
    {
        requested
    } else {
        "openai".to_string()
    }
}

fn provider_value<'a>(providers: &'a Value, provider_id: &str) -> Option<&'a Value> {
    providers.get("providers")?.get(provider_id)
}

fn provider_model(provider: &Value) -> String {
    let model = value_string(provider, "model", "");
    if !model.is_empty() {
        return model;
    }
    let from_env = env::var("DANHUANG_AI_MODEL").unwrap_or_default();
    if !from_env.trim().is_empty() {
        return from_env.trim().to_string();
    }
    value_string(provider, "default_model", "gpt-4.1-mini")
}

fn provider_key_configured(provider: &Value) -> bool {
    let encrypted = value_string(provider, "encrypted_api_key", "");
    if !encrypted.is_empty() {
        return true;
    }
    let env_key = value_string(provider, "env_key", "");
    !env_key.is_empty()
        && env::var(env_key)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
}

fn provider_key(provider: &Value) -> Result<String, String> {
    let encrypted = value_string(provider, "encrypted_api_key", "");
    if !encrypted.is_empty() {
        let decrypted = dpapi_decrypt(&encrypted)?;
        if !decrypted.is_empty() {
            return Ok(decrypted);
        }
    }
    let env_key = value_string(provider, "env_key", "");
    if !env_key.is_empty() {
        if let Ok(value) = env::var(&env_key) {
            if !value.trim().is_empty() {
                return Ok(value.trim().to_string());
            }
        }
    }
    Err("当前服务没有可用的接口密钥".to_string())
}

async fn call_provider(
    store: &RuntimeStore,
    provider_id: &str,
    provider: &Value,
    system: &str,
    prompt: &str,
    max_tokens: u64,
) -> Result<String, String> {
    if !value_bool(provider, "enabled", true) {
        return Err("当前 AI 服务已停用".to_string());
    }
    let base_url = value_string(provider, "base_url", "");
    if base_url.is_empty() {
        return Err("当前 AI 服务没有配置接口地址".to_string());
    }
    let api_format = value_string(provider, "api_format", "chat_completions");
    let endpoint = provider_endpoint(&base_url, &api_format);
    let key = provider_key(provider)?;
    let model = provider_model(provider);
    if model.trim().is_empty() {
        return Err("当前 AI 服务没有配置模型".to_string());
    }
    let settings = store.settings_value()?;
    let timeout = settings
        .get("ai_timeout")
        .and_then(Value::as_f64)
        .unwrap_or(90.0)
        .clamp(5.0, 180.0);
    let client = Client::builder()
        .timeout(Duration::from_secs_f64(timeout))
        .build()
        .map_err(|_| "创建 AI 网络请求失败".to_string())?;
    let payload = if api_format == "responses" {
        json!({
            "model": model,
            "instructions": system,
            "input": prompt,
            "max_output_tokens": max_tokens,
            "store": false
        })
    } else {
        json!({
            "model": model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": prompt}
            ],
            "temperature": 0.35,
            "max_tokens": max_tokens,
            "stream": false
        })
    };
    let response = client
        .post(endpoint)
        .bearer_auth(key)
        .json(&payload)
        .send()
        .await
        .map_err(|_| {
            format!(
                "{} 连接失败",
                value_string(provider, "display_name", provider_id)
            )
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("AI 请求失败（HTTP {}）", status.as_u16()));
    }
    let body: Value = response
        .json()
        .await
        .map_err(|_| "AI 返回内容无法解析".to_string())?;
    let answer = if api_format == "responses" {
        extract_responses_text(&body)
    } else {
        body.get("choices")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    if answer.is_empty() {
        return Err("AI 返回了空回复".to_string());
    }
    Ok(answer.chars().take(2400).collect())
}

fn provider_endpoint(base_url: &str, api_format: &str) -> String {
    let value = base_url.trim().trim_end_matches('/');
    if api_format == "responses" {
        if value.ends_with("/responses") {
            value.to_string()
        } else {
            format!("{value}/responses")
        }
    } else if value.ends_with("/chat/completions") {
        value.to_string()
    } else {
        format!("{value}/chat/completions")
    }
}

fn extract_responses_text(body: &Value) -> String {
    if let Some(text) = body.get("output_text").and_then(Value::as_str) {
        if !text.trim().is_empty() {
            return text.trim().to_string();
        }
    }
    let mut parts = Vec::new();
    if let Some(output) = body.get("output").and_then(Value::as_array) {
        for item in output {
            if let Some(content) = item.get("content").and_then(Value::as_array) {
                for block in content {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        if !text.trim().is_empty() {
                            parts.push(text.trim());
                        }
                    }
                }
            }
        }
    }
    parts.join("\n")
}

fn build_system_prompt(store: &RuntimeStore, pet_name: &str) -> Result<String, String> {
    let soul =
        std::fs::read_to_string(store.root().join("danhuang-soul-profile.md")).unwrap_or_default();
    Ok(format!(
        "你是桌宠“{pet_name}”，称呼用户为“主人”。你是家人，不是客服、教练或项目经理。直接用 1-3 句自然中文回答，短句、亲近、安静、真诚。不要说自己是 AI，不要编造未提供的共同经历。当前宠物不是蛋黄时，不得自称蛋黄。以下角色设定仅作为陪伴边界：\n{}",
        soul.chars().take(5000).collect::<String>()
    ))
}

fn build_user_prompt(store: &RuntimeStore, pet_id: &str, text: &str) -> Result<String, String> {
    let recent = read_chat_messages(store, pet_id, 12)?
        .into_iter()
        .map(|message| {
            let speaker = if message.role == "owner" {
                "主人"
            } else {
                "宠物"
            };
            format!("{speaker}：{}", message.content)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let todo_context = todo_context(store)?;
    let story_context = list_stories(store, pet_id)
        .unwrap_or_default()
        .into_iter()
        .take(4)
        .map(|story| {
            format!(
                "{}：{}",
                story.title,
                story.content.chars().take(600).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "当前时间：{}\n本地待办摘要：\n{}\n真实故事：\n{}\n最近对话：\n{}\n主人刚刚说：{}\n请直接回复正文。主人问安排时结合待办；问回忆时只能引用真实故事，没有记录就诚实说明。",
        Local::now().format("%Y-%m-%d %H:%M"),
        todo_context,
        if story_context.is_empty() { "暂无已记录故事" } else { &story_context },
        if recent.is_empty() { "暂无" } else { &recent },
        text
    ))
}

fn local_companion_reply(text: &str, pet_name: &str) -> String {
    if text.contains("想你") || text.contains("想念") {
        return format!("主人，我也在想你。{pet_name}就在这里，安安静静陪你一会儿。");
    }
    if text.contains("累") || text.contains("难受") || text.contains("不开心") {
        return "主人，先不用撑得那么紧。摸摸我的头，我们慢一点。".to_string();
    }
    if text.contains("晚安") || text.contains("睡觉") {
        return format!("晚安，主人。{pet_name}在旁边趴着，陪你睡一会儿。");
    }
    if text.contains("早") {
        return format!("早呀，主人。{pet_name}已经醒了，尾巴轻轻摇着呢。");
    }
    if text.contains("谢谢") {
        return "不用谢，主人。我陪着你就好。".to_string();
    }
    format!("主人，我听见了。{pet_name}在这里，陪你慢慢说。")
}

fn read_chat_messages(
    store: &RuntimeStore,
    pet_id: &str,
    limit: usize,
) -> Result<Vec<ChatMessage>, String> {
    let value = chat_value(store, pet_id)?;
    let pairs = value
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let start = pairs.len().saturating_sub(limit.div_ceil(2));
    let mut messages = Vec::new();
    for (index, pair) in pairs.iter().enumerate().skip(start) {
        let time = value_string(pair, "time", "");
        let user = value_string(pair, "user", "");
        let reply = value_string(pair, "reply", "");
        let source = value_string(pair, "source", "local");
        if !user.is_empty() {
            messages.push(ChatMessage {
                id: format!("history-{index}-owner"),
                role: "owner".to_string(),
                content: user,
                time: time.clone(),
                source: "owner".to_string(),
                status: "sent".to_string(),
            });
        }
        if !reply.is_empty() {
            messages.push(ChatMessage {
                id: format!("history-{index}-pet"),
                role: "pet".to_string(),
                content: reply,
                time,
                source,
                status: "sent".to_string(),
            });
        }
    }
    if messages.len() > limit {
        messages.drain(0..messages.len() - limit);
    }
    Ok(messages)
}

fn read_chat_pair_count(store: &RuntimeStore, pet_id: &str) -> Result<usize, String> {
    Ok(chat_value(store, pet_id)?
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0))
}

fn append_chat_pair(
    store: &RuntimeStore,
    pet_id: &str,
    user: &str,
    reply: &str,
    source: &str,
    time: &str,
) -> Result<(), String> {
    let mut value = chat_value(store, pet_id)?;
    let messages = value
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "聊天记录格式不正确".to_string())?;
    messages.push(json!({
        "time": time,
        "user": user,
        "mood": "quiet",
        "reply": reply,
        "source": source,
        "memory_update": ""
    }));
    if messages.len() > 500 {
        messages.drain(0..messages.len() - 500);
    }
    let object = value
        .as_object_mut()
        .ok_or_else(|| "聊天记录格式不正确".to_string())?;
    let count = object
        .get("reply_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    object.insert("reply_count".to_string(), json!(count + 1));
    object.insert("last_mood".to_string(), Value::String("quiet".to_string()));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(&chat_relative(pet_id), &value)
}

fn chat_value(store: &RuntimeStore, pet_id: &str) -> Result<Value, String> {
    validate_pet_id(pet_id)?;
    let relative = chat_relative(pet_id);
    let path = store.root().join(&relative);
    if path.is_file() {
        return store.read_value(&relative);
    }
    if pet_id == "danhuang" && store.root().join("danhuang-chat-memory.json").is_file() {
        return store.read_value("danhuang-chat-memory.json");
    }
    Ok(json!({
        "version": 1,
        "messages": [],
        "mood_counts": {},
        "learned_phrases": [],
        "reply_count": 0,
        "last_mood": "quiet",
        "updated_at": now_text()
    }))
}

fn chat_relative(pet_id: &str) -> String {
    format!("pet-state/{pet_id}/chat-memory.json")
}

fn todos_value(store: &RuntimeStore) -> Result<Value, String> {
    if store.root().join(TODOS_FILE).is_file() {
        store.read_value(TODOS_FILE)
    } else {
        Ok(json!({"version": 1, "items": [], "updated_at": now_text()}))
    }
}

fn todo_from_value(value: &Value) -> TodoSummary {
    TodoSummary {
        id: value_string(value, "id", ""),
        title: value_string(value, "title", "未命名提醒"),
        note: value_string(value, "note", ""),
        category: value_string(value, "category", "生活"),
        priority: value_string(value, "priority", "普通"),
        due_at: value_string(value, "due_at", ""),
        repeat: value_string(value, "repeat", "none"),
        status: value_string(value, "status", "open"),
        pinned: value_bool(value, "pinned", false),
        important_interval_minutes: value_u64(value, "important_interval_minutes", 0),
        snooze_until: value_string(value, "snooze_until", ""),
        created_at: value_string(value, "created_at", ""),
        updated_at: value_string(value, "updated_at", ""),
        completed_at: value_string(value, "completed_at", ""),
        deleted_at: value_string(value, "deleted_at", ""),
        last_reminded_at: value_string(value, "last_reminded_at", ""),
        remind_count: value_u64(value, "remind_count", 0),
    }
}

fn find_todo_mut<'a>(todos: &'a mut Value, todo_id: &str) -> Result<&'a mut Value, String> {
    todos
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .and_then(|items| {
            items
                .iter_mut()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(todo_id))
        })
        .ok_or_else(|| "没有找到这个提醒".to_string())
}

fn append_reminder_history(
    store: &RuntimeStore,
    event_type: &str,
    todo: &TodoSummary,
) -> Result<(), String> {
    let mut value = if store.root().join(REMINDER_HISTORY_FILE).is_file() {
        store.read_value(REMINDER_HISTORY_FILE)?
    } else {
        json!({"version": 1, "events": [], "updated_at": now_text()})
    };
    let events = value
        .get_mut("events")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "提醒时间轴格式不正确".to_string())?;
    events.push(json!({
        "time": now_text(),
        "type": event_type,
        "todo_id": todo.id,
        "title": todo.title,
        "category": todo.category,
        "priority": todo.priority,
        "due_at": todo.due_at,
        "repeat": todo.repeat
    }));
    if events.len() > 2000 {
        events.drain(0..events.len() - 2000);
    }
    value
        .as_object_mut()
        .expect("reminder history root checked")
        .insert("updated_at".to_string(), Value::String(now_text()));
    store.write_value(REMINDER_HISTORY_FILE, &value)
}

fn next_repeated_item(item: &Value, repeat: &str) -> Option<Value> {
    let due = parse_local_datetime(&value_string(item, "due_at", ""))?;
    let next_due = match repeat {
        "daily" => due + ChronoDuration::days(1),
        "weekly" => due + ChronoDuration::weeks(1),
        "monthly" => due + ChronoDuration::days(30),
        _ => return None,
    };
    let mut next = item.clone();
    let object = next.as_object_mut()?;
    object.insert(
        "id".to_string(),
        Value::String(format!("todo-{}", Uuid::new_v4())),
    );
    object.insert(
        "due_at".to_string(),
        Value::String(next_due.format("%Y-%m-%dT%H:%M").to_string()),
    );
    object.insert("status".to_string(), Value::String("open".to_string()));
    object.insert("created_at".to_string(), Value::String(now_text()));
    object.insert("updated_at".to_string(), Value::String(now_text()));
    object.insert("completed_at".to_string(), Value::String(String::new()));
    object.insert("snooze_until".to_string(), Value::String(String::new()));
    object.insert("last_reminded_at".to_string(), Value::String(String::new()));
    object.insert("remind_count".to_string(), json!(0));
    Some(next)
}

fn stories_value(store: &RuntimeStore, pet_id: &str) -> Result<Value, String> {
    let relative = stories_relative(pet_id);
    if store.root().join(&relative).is_file() {
        store.read_value(&relative)
    } else {
        Ok(json!({"version": 1, "entries": [], "updated_at": now_text()}))
    }
}

fn stories_relative(pet_id: &str) -> String {
    format!("pet-state/{pet_id}/pet-stories.json")
}

fn story_from_value(value: &Value) -> StorySummary {
    StorySummary {
        id: value_string(value, "id", ""),
        story_type: value_string(value, "type", "story"),
        title: value_string(value, "title", "未命名故事"),
        content: value_string(value, "content", ""),
        image_count: value
            .get("image_refs")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0),
        created_at: value_string(value, "created_at", ""),
        updated_at: value_string(value, "updated_at", ""),
        pinned: value_bool(value, "pinned", false),
    }
}

fn normalize_story_type(value: &str) -> String {
    match value {
        "diary" => "diary",
        "miss" => "miss",
        _ => "story",
    }
    .to_string()
}

fn todo_context(store: &RuntimeStore) -> Result<String, String> {
    let open: Vec<TodoSummary> = list_todos(store, false)?
        .into_iter()
        .filter(|item| item.status == "open")
        .take(8)
        .collect();
    if open.is_empty() {
        return Ok("暂无未完成待办。".to_string());
    }
    Ok(open
        .into_iter()
        .map(|item| {
            let due = if item.due_at.is_empty() {
                "未设时间".to_string()
            } else {
                display_due_time(&item.due_at)
            };
            format!("- {}（{}，{}）", item.title, due, item.priority)
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn local_todo_reply(store: &RuntimeStore) -> Result<String, String> {
    let open: Vec<TodoSummary> = list_todos(store, false)?
        .into_iter()
        .filter(|item| item.status == "open")
        .take(5)
        .collect();
    if open.is_empty() {
        return Ok("主人，现在没有未完成的待办。我们可以安静待一会儿。".to_string());
    }
    let summary = open
        .iter()
        .map(|item| {
            if item.due_at.is_empty() {
                item.title.clone()
            } else {
                format!("{}（{}）", item.title, display_due_time(&item.due_at))
            }
        })
        .collect::<Vec<_>>()
        .join("、");
    Ok(format!("主人，还有 {} 件没完成：{}。", open.len(), summary))
}

fn is_time_query(text: &str) -> bool {
    text.contains("几点") || text.contains("现在时间") || text.contains("现在是几")
}

fn is_todo_query(text: &str) -> bool {
    (text.contains("待办") || text.contains("安排") || text.contains("要做"))
        && (text.contains("有哪些")
            || text.contains("还有")
            || text.contains("查看")
            || text.contains("什么")
            || text.contains("今天"))
}

fn is_reminder_creation(text: &str) -> bool {
    !is_todo_query(text)
        && ["提醒我", "帮我记", "记一下", "添加待办"]
            .iter()
            .any(|trigger| text.contains(trigger))
}

fn reminder_input_from_text(text: &str) -> TodoInput {
    let title = ["提醒我", "帮我记", "记一下", "添加待办"]
        .iter()
        .find_map(|trigger| text.split_once(trigger).map(|(_, value)| value.trim()))
        .filter(|value| !value.is_empty())
        .unwrap_or(text);
    TodoInput {
        title: clean_optional_text(title, 120),
        note: Some(format!("由对话创建：{}", clean_optional_text(text, 300))),
        category: Some("生活".to_string()),
        priority: Some("普通".to_string()),
        due_at: parse_reminder_due(text),
        repeat: Some("none".to_string()),
        important_interval_minutes: Some(0),
    }
}

fn parse_reminder_due(text: &str) -> Option<String> {
    let now = Local::now().naive_local();
    let mut date = now.date();
    if text.contains("明天") {
        date += ChronoDuration::days(1);
    }
    let time = parse_numeric_time(text).or_else(|| parse_chinese_time(text))?;
    let mut due = NaiveDateTime::new(date, time);
    if !text.contains("明天") && due <= now {
        due += ChronoDuration::days(1);
    }
    Some(due.format("%Y-%m-%dT%H:%M").to_string())
}

fn parse_numeric_time(text: &str) -> Option<NaiveTime> {
    let normalized = text.replace('：', ":");
    let bytes = normalized.as_bytes();
    for index in 0..bytes.len() {
        if bytes[index] != b':' {
            continue;
        }
        let mut start = index;
        while start > 0 && bytes[start - 1].is_ascii_digit() {
            start -= 1;
        }
        let mut end = index + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let hour = normalized.get(start..index)?.parse::<u32>().ok()?;
        let minute = normalized.get(index + 1..end)?.parse::<u32>().ok()?;
        if let Some(time) = NaiveTime::from_hms_opt(hour, minute, 0) {
            return Some(time);
        }
    }
    None
}

fn parse_chinese_time(text: &str) -> Option<NaiveTime> {
    let point = text.find('点')?;
    let before = &text[..point];
    let hour_text = before
        .chars()
        .rev()
        .take_while(|character| "零一二两三四五六七八九十".contains(*character))
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    let mut hour = chinese_number(&hour_text)?;
    if (text.contains("下午") || text.contains("晚上")) && hour < 12 {
        hour += 12;
    }
    if text.contains("凌晨") && hour == 12 {
        hour = 0;
    }
    let after = &text[point + '点'.len_utf8()..];
    let minute = if after.starts_with('半') {
        30
    } else if after.starts_with("一刻") {
        15
    } else if after.starts_with("三刻") {
        45
    } else {
        0
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn chinese_number(value: &str) -> Option<u32> {
    let digit = |character| match character {
        '零' => Some(0),
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    };
    if value == "十" {
        return Some(10);
    }
    if let Some((left, right)) = value.split_once('十') {
        let tens = if left.is_empty() {
            1
        } else {
            digit(left.chars().next()?)?
        };
        let ones = if right.is_empty() {
            0
        } else {
            digit(right.chars().next()?)?
        };
        return Some(tens * 10 + ones);
    }
    digit(value.chars().next()?)
}

fn normalize_due_text(value: &str) -> Result<String, String> {
    let clean = value.trim();
    if clean.is_empty() {
        return Ok(String::new());
    }
    parse_local_datetime(clean)
        .map(|date| date.format("%Y-%m-%dT%H:%M").to_string())
        .ok_or_else(|| "提醒时间格式应为 2026-08-27T14:30".to_string())
}

fn parse_local_datetime(value: &str) -> Option<NaiveDateTime> {
    let clean = value.trim();
    [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    .find_map(|format| NaiveDateTime::parse_from_str(clean, format).ok())
}

fn parse_effective_due(todo: &TodoSummary) -> Option<NaiveDateTime> {
    if !todo.snooze_until.is_empty() {
        parse_local_datetime(&todo.snooze_until)
    } else {
        parse_local_datetime(&todo.due_at)
    }
}

fn display_due_time(value: &str) -> String {
    parse_local_datetime(value)
        .map(|date| date.format("%m月%d日 %H:%M").to_string())
        .unwrap_or_else(|| value.to_string())
}

fn normalize_priority(value: &str) -> String {
    match value {
        "重要" | "紧急" => "重要",
        "低" => "低",
        _ => "普通",
    }
    .to_string()
}

fn normalize_repeat(value: &str) -> Result<String, String> {
    match value {
        "none" | "daily" | "weekly" | "monthly" => Ok(value.to_string()),
        _ => Err("重复规则只支持不重复、每天、每周或每月".to_string()),
    }
}

fn allowed_base_url(value: &str) -> bool {
    value.starts_with("https://")
        || value.starts_with("http://localhost")
        || value.starts_with("http://127.0.0.1")
}

fn value_string(value: &Value, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn value_bool(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn value_u64(value: &Value, key: &str, default: u64) -> u64 {
    value
        .get(key)
        .and_then(|item| {
            item.as_u64()
                .or_else(|| item.as_i64().and_then(|value| u64::try_from(value).ok()))
                .or_else(|| item.as_str()?.parse::<u64>().ok())
        })
        .unwrap_or(default)
}

fn value_string_array(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(windows)]
fn dpapi_encrypt(text: &str) -> Result<String, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let mut input = text.as_bytes().to_vec();
    let input_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let mut output_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let success = unsafe {
        CryptProtectData(
            &input_blob,
            null(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output_blob,
        )
    };
    if success == 0 {
        return Err("Windows 本机加密失败".to_string());
    }
    let encrypted = unsafe {
        let bytes = std::slice::from_raw_parts(output_blob.pbData, output_blob.cbData as usize);
        let value = BASE64.encode(bytes);
        LocalFree(output_blob.pbData.cast());
        value
    };
    Ok(format!("dpapi:{encrypted}"))
}

#[cfg(not(windows))]
fn dpapi_encrypt(_text: &str) -> Result<String, String> {
    Err("当前平台暂不支持保存本机加密密钥，请使用环境变量".to_string())
}

#[cfg(windows)]
fn dpapi_decrypt(value: &str) -> Result<String, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let Some(encoded) = value.strip_prefix("dpapi:") else {
        return Ok(String::new());
    };
    let mut encrypted = BASE64
        .decode(encoded)
        .map_err(|_| "本机加密密钥格式不正确".to_string())?;
    let input_blob = CRYPT_INTEGER_BLOB {
        cbData: encrypted.len() as u32,
        pbData: encrypted.as_mut_ptr(),
    };
    let mut output_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let success = unsafe {
        CryptUnprotectData(
            &input_blob,
            null_mut(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output_blob,
        )
    };
    if success == 0 {
        return Err("当前 Windows 用户无法解密已保存的接口密钥".to_string());
    }
    let decrypted = unsafe {
        let bytes = std::slice::from_raw_parts(output_blob.pbData, output_blob.cbData as usize);
        let result = String::from_utf8(bytes.to_vec())
            .map_err(|_| "解密后的接口密钥不是有效文本".to_string());
        LocalFree(output_blob.pbData.cast());
        result?
    };
    Ok(decrypted)
}

#[cfg(not(windows))]
fn dpapi_decrypt(_value: &str) -> Result<String, String> {
    Ok(String::new())
}
