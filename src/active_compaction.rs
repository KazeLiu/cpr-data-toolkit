//! 针对指定上游的主动上下文压缩触发器；在接近步数上限前借由 usage 信号触发客户端原生压缩

use crate::{
    accounts,
    api::{ApiError, Result},
    host, state,
};
use gateway_plugin_sdk::{
    PluginFault,
    call::{
        host::{STATE_DELETE, StateDeleteRequest, StateDeleteResult},
        middleware::{MiddlewareBodyFrame, MiddlewareBodyFraming, MiddlewareTransport},
    },
    client::{HostClient, MiddlewareResponse, RequestCall},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
};

const NAMESPACE: &str = "active_compaction";
const KEY: &str = "config";
const MAX_ACCOUNTS: usize = 1000;
/// 为客户端紧随其后的摘要请求预留约 20 步
const STEP_THRESHOLD: usize = 80;
/// 并行工具调用较密集时的兜底阈值，避免按调用次数计数的上游提前触顶
const CALL_UNIT_THRESHOLD: usize = 90;
/// 只用于客户端的上下文用量信号，是否压缩仍由客户端决定
const SYNTHETIC_TOTAL_TOKENS: i64 = 2_000_000;
const TRACKER_CAPACITY: usize = 2048;
const CODEX_COMPACTION_MARKER: &str = "CONTEXT CHECKPOINT COMPACTION";

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configuration {
    pub enabled: bool,
    pub account_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Save {
    expected_version: Option<u64>,
    value: Configuration,
}

#[derive(Default, Clone, Copy)]
struct Progress {
    steps: usize,
    calls: usize,
    triggered: bool,
}

#[derive(Default)]
struct Tracker {
    responses: HashMap<String, Progress>,
    response_order: VecDeque<String>,
    session_triggered: HashMap<String, usize>,
    session_order: VecDeque<String>,
}

impl Tracker {
    fn steps_for_response(&self, response_id: &str) -> Option<usize> {
        self.responses.get(response_id).map(|entry| entry.steps)
    }

    fn record_response_steps(&mut self, response_id: String, steps: usize) -> &mut Progress {
        if self.steps_for_response(&response_id).is_none() {
            self.response_order.push_back(response_id.clone());
        }
        if self.response_order.len() > TRACKER_CAPACITY
            && let Some(oldest) = self.response_order.pop_front()
        {
            self.responses.remove(&oldest);
        }
        let entry = self.responses.entry(response_id).or_default();
        entry.steps = steps;
        entry
    }

    fn last_triggered_step(&self, session_key: &str) -> Option<usize> {
        self.session_triggered.get(session_key).copied()
    }

    fn mark_triggered(&mut self, session_key: String, step: usize) {
        if !self.session_triggered.contains_key(&session_key) {
            self.session_order.push_back(session_key.clone());
        }
        self.session_triggered.insert(session_key, step);
        while self.session_order.len() > TRACKER_CAPACITY {
            if let Some(oldest) = self.session_order.pop_front() {
                self.session_triggered.remove(&oldest);
            }
        }
    }

    fn clear_triggered(&mut self, session_key: &str) {
        if self.session_triggered.remove(session_key).is_some() {
            self.session_order.retain(|key| key != session_key);
        }
    }
}

#[derive(Default)]
pub struct Runtime {
    config: tokio::sync::Mutex<Option<Arc<Configuration>>>,
    tracker: Mutex<Tracker>,
}

impl Runtime {
    async fn configuration(
        &self,
        host: &HostClient,
    ) -> std::result::Result<Arc<Configuration>, PluginFault> {
        let mut cached = self.config.lock().await;
        if let Some(config) = cached.as_ref() {
            return Ok(Arc::clone(config));
        }
        let (_, config) = load(host).await?;
        let config = Arc::new(config);
        *cached = Some(Arc::clone(&config));
        Ok(config)
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

async fn load(host: &HostClient) -> std::result::Result<(Option<u64>, Configuration), PluginFault> {
    let (version, value) = state::get(host, NAMESPACE, KEY).await?;
    Ok((version, value.unwrap_or_default()))
}

pub async fn get(host: &HostClient, runtime: &Runtime) -> Result<Value> {
    let accounts = accounts::directory(host, None).await?;
    let mut cached = runtime.config.lock().await;
    let (version, value) = load(host).await?;
    *cached = Some(Arc::new(value.clone()));
    drop(cached);
    Ok(json!({"version": version, "value": value, "accounts": accounts}))
}

pub async fn save(host: &HostClient, runtime: &Runtime, input: Save) -> Result<Value> {
    let ids = &input.value.account_ids;
    if input.value.enabled && ids.is_empty() {
        return Err(ApiError::invalid("开启主动压缩前请至少选择一个上游"));
    }
    if ids.len() > MAX_ACCOUNTS
        || ids.iter().any(|id| !valid_id(id))
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(ApiError::invalid(
            "上游账号列表无效或包含重复项，最多选择 1000 个",
        ));
    }
    if serde_json::to_vec(&input.value)?.len() > 60 * 1024 {
        return Err(ApiError::invalid("主动压缩配置超过保存容量"));
    }
    let mut cached = runtime.config.lock().await;
    *cached = None;
    let (current_version, _) = load(host).await?;
    if current_version != input.expected_version {
        return Err(ApiError::conflict("主动压缩配置已更新，请重新读取后修改"));
    }
    // 回到默认设置时移除本项记录，否则旧版因未声明此命名空间而无法回退
    let version = if input.value == Configuration::default() {
        if let Some(expected_version) = current_version {
            let result: StateDeleteResult = host::metadata(
                host,
                STATE_DELETE,
                &StateDeleteRequest {
                    namespace: NAMESPACE.into(),
                    key: KEY.into(),
                    expected_version,
                },
            )
            .await?;
            if !result.deleted {
                return Err(ApiError::conflict("主动压缩配置已更新，请重新读取后修改"));
            }
        }
        None
    } else {
        Some(state::put(host, NAMESPACE, KEY, current_version, &input.value).await?)
    };
    let response = json!({
        "version": version,
        "value": input.value,
    });
    *cached = Some(Arc::new(input.value));
    Ok(response)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct RequestMetrics {
    previous_response_id: Option<String>,
    session_key: Option<String>,
    prior_steps: usize,
    prior_call_units: usize,
    is_compaction_request: bool,
    looks_like_custom_compaction: bool,
}

fn is_call_unit_item(item: &Value) -> bool {
    item.get("role").and_then(Value::as_str) == Some("assistant")
        || item
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.ends_with("_call"))
}

fn item_text_contains(item: &Value, needle: &str) -> bool {
    match item.get("content") {
        Some(Value::String(text)) => text.contains(needle),
        Some(Value::Array(parts)) => parts.iter().any(|part| {
            part.get("text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.contains(needle))
        }),
        _ => false,
    }
}

fn tracking_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 1024 && !id.contains('\0')
}

fn tools_absent_or_empty(body: &Value) -> bool {
    match body.get("tools") {
        None | Some(Value::Null) => true,
        Some(Value::Array(tools)) => tools.is_empty(),
        _ => false,
    }
}

fn inspect_request(
    operation: &str,
    endpoint: &str,
    header_session_id: Option<&str>,
    body: &Value,
) -> RequestMetrics {
    let mut previous_response_id = body
        .get("previous_response_id")
        .and_then(Value::as_str)
        .filter(|id| tracking_id(id))
        .map(str::to_owned);
    let session_key = body
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .filter(|key| tracking_id(key))
        .or(header_session_id.filter(|key| tracking_id(key)))
        .map(str::to_owned);

    let mut is_compaction_request = operation.contains("compact") || endpoint.contains("/compact");
    let mut prior_steps = 0usize;
    let mut prior_call_units = 0usize;
    let mut last = None;

    if let Some(input) = body.get("input").and_then(Value::as_array) {
        // 压缩前的历史和旧触发标记都不属于当前续接
        let input = if let Some(index) = input.iter().rposition(|item| item["type"] == "compaction")
        {
            previous_response_id = None;
            &input[index + 1..]
        } else {
            input.as_slice()
        };
        last = input.last();
        let mut in_model_burst = false;
        for item in input {
            let item_type = item.get("type").and_then(Value::as_str);
            if item_type == Some("compaction_trigger") {
                is_compaction_request = true;
            }
            let call = is_call_unit_item(item);
            if call || item_type == Some("reasoning") {
                if !in_model_burst {
                    prior_steps += 1;
                    in_model_burst = true;
                }
                if call {
                    prior_call_units += 1;
                }
            } else {
                in_model_burst = false;
            }
        }
    } else if let Some(messages) = body.get("messages").and_then(Value::as_array) {
        last = messages.last();
        for message in messages {
            if message.get("role").and_then(Value::as_str) == Some("assistant") {
                prior_steps += 1;
                let tool_calls = message
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                prior_call_units += tool_calls.max(1);
            }
        }
    }
    let last_user = last.filter(|item| item["role"] == "user");
    is_compaction_request |=
        last_user.is_some_and(|item| item_text_contains(item, CODEX_COMPACTION_MARKER));
    let text_input = body.get("input").and_then(Value::as_str);
    is_compaction_request |= text_input.is_some_and(|text| text.contains(CODEX_COMPACTION_MARKER));

    RequestMetrics {
        previous_response_id,
        session_key,
        prior_steps,
        prior_call_units,
        is_compaction_request,
        looks_like_custom_compaction: (last_user.is_some() || text_input.is_some())
            && tools_absent_or_empty(body),
    }
}

#[derive(Default)]
struct Chain {
    session: Option<String>,
    scope: String,
    prior_calls: usize,
}

impl From<&str> for Chain {
    fn from(session: &str) -> Self {
        Self {
            session: Some(session.to_owned()),
            ..Self::default()
        }
    }
}

struct CompactionPlan {
    completed_steps: usize,
    should_trigger: bool,
    session_key: Option<Chain>,
    runtime: Arc<Runtime>,
}

impl CompactionPlan {
    fn prepare(runtime: &Arc<Runtime>, call: &RequestCall, config: &Configuration) -> Option<Self> {
        let head = &call.request.head;
        if !config.enabled
            || head.operation != "generate"
            || head.transport == MiddlewareTransport::Internal
        {
            return None;
        }
        let account_id = head.account_id.as_deref()?;
        if !config.account_ids.iter().any(|id| id == account_id) {
            return None;
        }
        let body: Value = serde_json::from_slice(&call.request.body).ok()?;
        // 锁定宿主的 attempt 请求不包含入站头
        let metrics = inspect_request(&head.operation, &head.endpoint, None, &body);
        if metrics.is_compaction_request {
            return None;
        }

        let scope = format!("{}\0{account_id}\0", head.client_key_id);
        let mut tracker = runtime.tracker.lock().expect("compaction tracker lock");
        let previous = metrics
            .previous_response_id
            .as_ref()
            .and_then(|id| tracker.responses.get(&format!("{scope}{id}")))
            .copied()
            .unwrap_or_default();
        let base_steps = previous.steps.saturating_add(metrics.prior_steps);
        let chain = Chain {
            session: metrics.session_key.map(|key| format!("{scope}{key}")),
            scope,
            prior_calls: previous.calls.saturating_add(metrics.prior_call_units),
        };
        let completed_steps = base_steps.saturating_add(1);
        let reached =
            completed_steps >= STEP_THRESHOLD || chain.prior_calls >= CALL_UNIT_THRESHOLD - 1;
        let last = chain
            .session
            .as_deref()
            .and_then(|key| tracker.last_triggered_step(key));
        // 无工具追问也可能是自定义摘要，只跳过紧随触发的一次，仍记录它的续接 ID
        let followup = metrics.looks_like_custom_compaction
            && (previous.triggered || last == Some(base_steps));
        let should_trigger = reached && !followup && last != Some(completed_steps);
        if !reached && let Some(key) = &chain.session {
            tracker.clear_triggered(key);
        }
        // 仅可能续接的 Responses 请求需要在阈值前逐帧读取响应 ID
        let track_response = body.get("messages").is_none()
            && (head.transport == MiddlewareTransport::WebSocket
                || metrics.previous_response_id.is_some()
                || body["store"] != false);
        if !should_trigger && !track_response {
            return None;
        }

        Some(Self {
            completed_steps,
            should_trigger,
            session_key: Some(chain),
            runtime: Arc::clone(runtime),
        })
    }

    fn record_completion(&self, response: &Value, injected: bool) -> bool {
        let Some(chain) = &self.session_key else {
            return injected;
        };
        let calls = response
            .get("output")
            .and_then(Value::as_array)
            .map_or(1, |items| {
                items
                    .iter()
                    .filter(|item| is_call_unit_item(item))
                    .count()
                    .max(1)
            });
        let mut tracker = self
            .runtime
            .tracker
            .lock()
            .expect("compaction tracker lock");
        // 并发 attempt 可能同时越过阈值，交付终态时在同一把锁下确认并登记
        let mut deliver = injected;
        if injected && let Some(key) = &chain.session {
            if tracker.last_triggered_step(key) == Some(self.completed_steps) {
                deliver = false;
            } else {
                tracker.mark_triggered(key.clone(), self.completed_steps);
            }
        }
        if let Some(id) = response
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| tracking_id(id))
        {
            let entry =
                tracker.record_response_steps(format!("{}{id}", chain.scope), self.completed_steps);
            entry.calls = chain.prior_calls.saturating_add(calls);
            entry.triggered = deliver;
        }
        deliver
    }

    fn process_frame(
        &self,
        framing: Option<MiddlewareBodyFraming>,
        frame: &mut MiddlewareBodyFrame,
    ) {
        match framing {
            Some(MiddlewareBodyFraming::SseEvent) => {
                if let Some(rewritten) = self.process_sse_payload(&frame.payload) {
                    frame.payload = rewritten;
                }
            }
            Some(MiddlewareBodyFraming::JsonDocument) => {
                if let Some(rewritten) = self.process_json_payload(&frame.payload) {
                    frame.payload = rewritten;
                }
            }
            _ => {}
        }
    }

    fn process_sse_payload(&self, payload: &[u8]) -> Option<Vec<u8>> {
        let text = std::str::from_utf8(payload).ok()?;
        // 绝大多数增量 delta 帧不包含终态事件或 usage，快速跳过避免无谓反序列化
        if !text.contains("response.completed") && !text.contains("\"usage\"") {
            return None;
        }
        let data = extract_sse_data(text);
        if data.is_empty() || data.trim() == "[DONE]" {
            return None;
        }
        let mut value: Value = serde_json::from_str(&data).ok()?;
        let event = text
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("event:").map(str::trim));
        let changed = self.apply_to_event(&mut value, Some(event.unwrap_or_default()));
        if !changed {
            return None;
        }
        let serialized = serde_json::to_string(&value).ok()?;
        Some(rebuild_sse_frame(text, &serialized))
    }

    fn process_json_payload(&self, payload: &[u8]) -> Option<Vec<u8>> {
        let mut value: Value = serde_json::from_slice(payload).ok()?;
        let changed = self.apply_to_event(&mut value, None);
        if !changed {
            return None;
        }
        serde_json::to_vec(&value).ok()
    }

    fn apply_to_event(&self, value: &mut Value, sse_event: Option<&str>) -> bool {
        let event = value.get("type").and_then(Value::as_str).or(sse_event);
        let response = if event == Some("response.completed") {
            let Some(response) = value.get_mut("response") else {
                return false;
            };
            response
        } else if sse_event.is_none() && value["object"] == "response" {
            value
        } else {
            // 部分兼容上游在每个 delta 帧都发送累计 usage，只处理结束帧
            let Some(choices) = value.get("choices").and_then(Value::as_array) else {
                return false;
            };
            if !self.should_trigger
                || !value["error"].is_null()
                || ((sse_event.is_some() || value["object"] == "chat.completion.chunk")
                    && choices
                        .iter()
                        .any(|choice| choice["finish_reason"].is_null()))
            {
                return false;
            }
            return value
                .get_mut("usage")
                .is_some_and(|usage| inflate_chat_usage(usage, SYNTHETIC_TOTAL_TOKENS))
                && self.record_completion(value, true);
        };
        if !response.is_object()
            || !response["error"].is_null()
            || response
                .get("status")
                .is_some_and(|status| status != "completed")
        {
            return false;
        }
        let injected =
            self.should_trigger && ensure_responses_usage(response, SYNTHETIC_TOTAL_TOKENS);
        self.record_completion(response, injected)
    }
}

fn ensure_responses_usage(response: &mut Value, synthetic_total: i64) -> bool {
    let Some(map) = response.as_object_mut() else {
        return false;
    };
    match map.get_mut("usage") {
        Some(usage) if usage.is_object() => inflate_responses_usage(usage, synthetic_total),
        _ => {
            map.insert(
                "usage".into(),
                json!({
                    "input_tokens": synthetic_total,
                    "output_tokens": 0,
                    "total_tokens": synthetic_total,
                }),
            );
            true
        }
    }
}

fn inflate_responses_usage(usage: &mut Value, synthetic_total: i64) -> bool {
    let Some(map) = usage.as_object_mut() else {
        return false;
    };
    let output_tokens = map
        .get("output_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let real_total = map.get("total_tokens").and_then(Value::as_i64).unwrap_or(0);
    if real_total >= synthetic_total {
        return false;
    }
    let new_input = (synthetic_total - output_tokens).max(1);
    map.insert("input_tokens".into(), Value::from(new_input));
    map.insert("output_tokens".into(), Value::from(output_tokens));
    map.insert(
        "total_tokens".into(),
        Value::from(new_input.saturating_add(output_tokens)),
    );
    if let Some(details) = map
        .get_mut("input_tokens_details")
        .and_then(Value::as_object_mut)
        && let Some(cached) = details.get("cached_tokens").and_then(Value::as_i64)
        && cached > new_input
    {
        details.insert("cached_tokens".into(), Value::from(new_input));
    }
    true
}

fn inflate_chat_usage(usage: &mut Value, synthetic_total: i64) -> bool {
    let Some(map) = usage.as_object_mut() else {
        return false;
    };
    if map.contains_key("input_tokens") {
        return inflate_responses_usage(usage, synthetic_total);
    }
    let completion_tokens = map
        .get("completion_tokens")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let real_total = map.get("total_tokens").and_then(Value::as_i64).unwrap_or(0);
    if real_total >= synthetic_total {
        return false;
    }
    let new_prompt = (synthetic_total - completion_tokens).max(1);
    map.insert("prompt_tokens".into(), Value::from(new_prompt));
    map.insert(
        "total_tokens".into(),
        Value::from(new_prompt.saturating_add(completion_tokens)),
    );
    if let Some(details) = map
        .get_mut("prompt_tokens_details")
        .and_then(Value::as_object_mut)
        && let Some(cached) = details.get("cached_tokens").and_then(Value::as_i64)
        && cached > new_prompt
    {
        details.insert("cached_tokens".into(), Value::from(new_prompt));
    }
    true
}

fn extract_sse_data(text: &str) -> String {
    text.lines()
        .filter_map(|line| {
            line.strip_prefix("data:")
                .map(|rest| rest.strip_prefix(' ').unwrap_or(rest))
                .or_else(|| (line == "data").then_some(""))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn rebuild_sse_frame(original: &str, json_data: &str) -> Vec<u8> {
    let eol = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(json_data.len() + 64);
    let mut written = false;
    for line in original.lines() {
        if line == "data" || line.starts_with("data:") {
            if !written {
                out.push_str("data: ");
                out.push_str(json_data);
                out.push_str(eol);
                written = true;
            }
        } else if line.is_empty() {
            continue;
        } else {
            out.push_str(line);
            out.push_str(eol);
        }
    }
    out.push_str(eol);
    out.into_bytes()
}

/// 承接 `Stage::Attempt` 中间件，对勾选的上游在接近步数上限时改写终态 usage 触发客户端自动压缩
pub async fn middleware(
    runtime: Arc<Runtime>,
    call: RequestCall,
) -> std::result::Result<MiddlewareResponse, PluginFault> {
    // 主动压缩读取配置失败时降级放行，不中断正常上游请求
    let plan = match runtime.configuration(&call.host).await {
        Ok(config) => CompactionPlan::prepare(&runtime, &call, &config),
        Err(_) => None,
    };

    let mut response = call.next.run(call.request).await?;
    let Some(plan) = plan else {
        return Ok(response);
    };
    if !(200..300).contains(&response.status) {
        return Ok(response);
    }
    let framing = response.body.framing();
    if !matches!(
        framing,
        Some(MiddlewareBodyFraming::JsonDocument | MiddlewareBodyFraming::SseEvent)
    ) {
        return Ok(response);
    }

    // attempt 返回 Provider 事件，HTTP 响应头由宿主在后续编码阶段生成
    response.body = response.body.map_frames(move |mut frame| {
        plan.process_frame(framing, &mut frame);
        Ok(vec![frame])
    })?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn responses_body_with_steps(steps: usize) -> Value {
        let mut input = vec![
            json!({"type": "message", "role": "developer", "content": "sys"}),
            json!({"type": "message", "role": "user", "content": "fix bug"}),
        ];
        for index in 0..steps {
            input.push(json!({"type": "reasoning", "summary": []}));
            input.push(json!({
                "type": "function_call",
                "call_id": format!("call_{index}"),
                "name": "shell",
                "arguments": "{}"
            }));
            input.push(json!({
                "type": "function_call_output",
                "call_id": format!("call_{index}"),
                "output": "ok"
            }));
        }
        json!({
            "model": "gpt-5.4",
            "prompt_cache_key": "sess_1",
            "tools": [{"type": "function", "name": "shell"}],
            "input": input
        })
    }

    #[test]
    fn counts_responses_steps_and_resets_after_compaction_item() {
        let mut body = responses_body_with_steps(79);
        let metrics = inspect_request("responses", "/v1/responses", None, &body);
        assert_eq!(metrics.prior_steps, 79);
        assert_eq!(metrics.prior_call_units, 79);
        assert!(!metrics.is_compaction_request);

        let input = body["input"].as_array_mut().unwrap();
        input.push(json!({"type": "compaction", "encrypted_content": "abc"}));
        input.push(json!({"type": "function_call", "call_id": "after", "name": "shell"}));
        input.push(json!({"type": "function_call_output", "call_id": "after", "output": "ok"}));
        let metrics_after = inspect_request("responses", "/v1/responses", None, &body);
        assert_eq!(metrics_after.prior_steps, 1);
        assert_eq!(metrics_after.prior_call_units, 1);
    }

    #[test]
    fn detects_codex_local_compaction_request() {
        let mut body = responses_body_with_steps(80);
        body["input"].as_array_mut().unwrap().push(json!({
            "type": "message",
            "role": "user",
            "content": [{"type": "input_text", "text": "You are performing a CONTEXT CHECKPOINT COMPACTION. Create a handoff summary."}]
        }));
        let metrics = inspect_request("responses", "/v1/responses", None, &body);
        assert!(metrics.is_compaction_request);
    }

    #[test]
    fn rewrites_sse_completed_frame_preserving_sse_boundaries() {
        let runtime = Arc::new(Runtime::default());
        let plan = CompactionPlan {
            completed_steps: STEP_THRESHOLD,
            should_trigger: true,
            session_key: Some("sess_1".into()),
            runtime: Arc::clone(&runtime),
        };
        let original = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_80\",\"usage\":{\"input_tokens\":12000,\"input_tokens_details\":{\"cached_tokens\":4000},\"output_tokens\":500,\"total_tokens\":12500}}}\n\n";
        let mut frame = MiddlewareBodyFrame::new(original.as_bytes().to_vec(), true);
        plan.process_frame(Some(MiddlewareBodyFraming::SseEvent), &mut frame);

        let text = std::str::from_utf8(&frame.payload).unwrap();
        assert!(text.starts_with("event: response.completed\ndata: "));
        assert!(text.ends_with("\n\n"));
        assert_eq!(text.matches("\n\n").count(), 1);

        let data = extract_sse_data(text);
        let parsed: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(
            parsed["response"]["usage"]["total_tokens"],
            SYNTHETIC_TOTAL_TOKENS
        );
        assert_eq!(
            parsed["response"]["usage"]["input_tokens"],
            SYNTHETIC_TOTAL_TOKENS - 500
        );
        assert_eq!(parsed["response"]["usage"]["output_tokens"], 500);

        let tracker = runtime.tracker.lock().unwrap();
        assert_eq!(tracker.steps_for_response("resp_80"), Some(STEP_THRESHOLD));
        assert_eq!(tracker.last_triggered_step("sess_1"), Some(STEP_THRESHOLD));
    }

    #[test]
    fn leaves_non_completed_sse_frames_untouched() {
        let runtime = Arc::new(Runtime::default());
        let plan = CompactionPlan {
            completed_steps: STEP_THRESHOLD,
            should_trigger: true,
            session_key: Some("sess_1".into()),
            runtime,
        };
        let original = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n";
        let mut frame = MiddlewareBodyFrame::new(original.as_bytes().to_vec(), false);
        plan.process_frame(Some(MiddlewareBodyFraming::SseEvent), &mut frame);
        assert_eq!(frame.payload, original.as_bytes());
    }

    #[test]
    fn skips_inflating_when_below_threshold_but_still_tracks_chain() {
        let runtime = Arc::new(Runtime::default());
        let plan = CompactionPlan {
            completed_steps: 10,
            should_trigger: false,
            session_key: Some("sess_1".into()),
            runtime: Arc::clone(&runtime),
        };
        let original = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_10\",\"usage\":{\"input_tokens\":500,\"output_tokens\":100,\"total_tokens\":600}}}\n\n";
        let mut frame = MiddlewareBodyFrame::new(original.as_bytes().to_vec(), true);
        plan.process_frame(Some(MiddlewareBodyFraming::SseEvent), &mut frame);

        assert_eq!(frame.payload, original.as_bytes());
        let tracker = runtime.tracker.lock().unwrap();
        assert_eq!(tracker.steps_for_response("resp_10"), Some(10));
        assert_eq!(tracker.last_triggered_step("sess_1"), None);
    }

    #[test]
    fn inflates_chat_completion_usage() {
        let mut usage = json!({
            "prompt_tokens": 1000,
            "completion_tokens": 200,
            "total_tokens": 1200,
            "prompt_tokens_details": {"cached_tokens": 300}
        });
        assert!(inflate_chat_usage(&mut usage, SYNTHETIC_TOTAL_TOKENS));
        assert_eq!(usage["total_tokens"], SYNTHETIC_TOTAL_TOKENS);
        assert_eq!(usage["prompt_tokens"], SYNTHETIC_TOTAL_TOKENS - 200);
        assert_eq!(usage["completion_tokens"], 200);
    }

    #[test]
    fn injects_usage_when_completed_response_omits_it() {
        let runtime = Arc::new(Runtime::default());
        let plan = CompactionPlan {
            completed_steps: STEP_THRESHOLD,
            should_trigger: true,
            session_key: Some("sess_missing".into()),
            runtime,
        };
        let original = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_missing\"}}\n\n";
        let mut frame = MiddlewareBodyFrame::new(original.as_bytes().to_vec(), true);
        plan.process_frame(Some(MiddlewareBodyFraming::SseEvent), &mut frame);

        let text = std::str::from_utf8(&frame.payload).unwrap();
        let parsed: Value = serde_json::from_str(&extract_sse_data(text)).unwrap();
        assert_eq!(
            parsed["response"]["usage"]["total_tokens"],
            SYNTHETIC_TOTAL_TOKENS
        );
        assert_eq!(
            parsed["response"]["usage"]["input_tokens"],
            SYNTHETIC_TOTAL_TOKENS
        );
        assert_eq!(parsed["response"]["usage"]["output_tokens"], 0);
    }

    #[test]
    fn tracks_incremental_chain_and_skips_custom_compaction_followup() {
        let runtime = Arc::new(Runtime::default());
        {
            let mut tracker = runtime.tracker.lock().unwrap();
            tracker.record_response_steps("resp_79".into(), STEP_THRESHOLD - 1);
            tracker.mark_triggered("sess_custom".into(), STEP_THRESHOLD);
        }

        let followup = json!({
            "model": "gpt-5.4",
            "prompt_cache_key": "sess_custom",
            "previous_response_id": "resp_79",
            "input": [{"type": "function_call_output", "call_id": "c1", "output": "ok"}]
        });
        let metrics = inspect_request("responses", "/v1/responses", None, &followup);
        assert_eq!(metrics.previous_response_id.as_deref(), Some("resp_79"));
        assert!(!metrics.is_compaction_request);

        let custom_compact = json!({
            "model": "gpt-5.4",
            "prompt_cache_key": "sess_custom",
            "tools": [],
            "input": [
                {"type": "message", "role": "user", "content": "summarize our work so far"}
            ]
        });
        let compact_metrics = inspect_request("responses", "/v1/responses", None, &custom_compact);
        assert!(compact_metrics.looks_like_custom_compaction);
    }

    #[test]
    fn manifest_declares_valid_active_compaction_state_schema() {
        let builder =
            gateway_plugin_sdk::client::PluginBuilder::from_json(include_bytes!("../plugin.json"));
        assert!(builder.is_ok(), "plugin.json 须通过官方 SDK 清单校验");
    }
}
