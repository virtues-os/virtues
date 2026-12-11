//! The Responses API adapter: the door's chat/completions shape in, OpenAI's
//! Responses shape out, and back.
//!
//! A ChatGPT plan answers only `POST /v1/responses` (chat/completions came
//! back 401 `rejected_by_access_enforcement` in the 2026-11-18 spike), so a
//! call that reaches this route is translated here and nowhere else. Every
//! caller keeps building chat bodies and reading chat answers.
//!
//! What OpenAI's preview limits require, and what this file does about each
//! (`siwc/token-sharing-open-source/preview-limitations`):
//!
//! - `store: false` and `stream: true` on every request. A caller that did not
//!   ask for a stream gets the stream collapsed into one chat completion.
//! - No `{role: "system"}` items. Leading system messages become
//!   `instructions`; a system message later in the conversation (the agent
//!   loop's last-step note) becomes a `developer` message in its place.
//! - No `temperature`, `max_output_tokens`, `top_p`, `metadata`, `user` or
//!   `previous_response_id`. The whole history rides in `input`.
//!
//! Function tools are sent at the top level. OpenAI's docs ask for namespaces,
//! and the spike measured both shapes at 200, but the shape a namespaced call
//! comes back in was not measured, and the echo of a call has to match it.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

/// The `format` on a reasoning block this adapter wrote. The agent loop echoes
/// a step's `reasoning_details` on the next request, and only blocks carrying
/// this marker go back to the plan: a chat that started on another route holds
/// blocks no OpenAI model can read.
pub const REASONING_FORMAT: &str = "openai-responses-v1";

/// The page where the person sees and changes their plan's limits.
pub const USAGE_SETTINGS_URL: &str = "https://chatgpt.com/settings/usage";

// ─── Request ────────────────────────────────────────────────────────────────

/// Translate the door's chat/completions body into a Responses body for the
/// plan's model `model`.
pub fn to_responses_request(body: &Value, model: &str) -> Value {
    let mut out = Map::new();
    out.insert("model".into(), json!(model));

    let (instructions, input) = translate_messages(
        body.get("messages")
            .and_then(|m| m.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    if !instructions.is_empty() {
        out.insert("instructions".into(), json!(instructions.join("\n\n")));
    }
    out.insert("input".into(), Value::Array(input));

    let tools = translate_tools(
        body.get("tools")
            .and_then(|t| t.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    if !tools.is_empty() {
        out.insert("tools".into(), Value::Array(tools));
        if let Some(choice) = body.get("tool_choice").and_then(translate_tool_choice) {
            out.insert("tool_choice".into(), choice);
        }
        if let Some(parallel) = body.get("parallel_tool_calls").filter(|v| v.is_boolean()) {
            out.insert("parallel_tool_calls".into(), parallel.clone());
        }
    }

    if let Some(format) = body.get("response_format").and_then(translate_response_format) {
        out.insert("text".into(), json!({ "format": format }));
    }

    // The summary asks for thinking text the chat can show; the spike got an
    // empty one back, which costs nothing. The encrypted item is what a tool
    // loop sends back on the next step.
    let mut reasoning = json!({ "summary": "auto" });
    if let Some(effort) = reasoning_effort(body) {
        reasoning["effort"] = json!(effort);
    }
    out.insert("reasoning".into(), reasoning);
    out.insert("include".into(), json!(["reasoning.encrypted_content"]));

    out.insert("store".into(), json!(false));
    out.insert("stream".into(), json!(true));
    Value::Object(out)
}

/// The effort a body asks for, in the three words every reasoning model on
/// the plan takes. The gateway's facts can name `minimal`, `none` or `xhigh`
/// for some other model; sending one this model lacks is a 400, so the ends
/// fold onto `low` and `high`. Thinking off becomes `low`, the nearest
/// request that every model accepts.
fn reasoning_effort(body: &Value) -> Option<&'static str> {
    let reasoning = body.get("reasoning");
    if reasoning.and_then(|r| r.get("enabled")).and_then(|e| e.as_bool()) == Some(false) {
        return Some("low");
    }
    let named = reasoning
        .and_then(|r| r.get("effort"))
        .and_then(|e| e.as_str())
        .or_else(|| body.get("reasoning_effort").and_then(|e| e.as_str()))?;
    Some(match named {
        "none" | "minimal" | "low" => "low",
        "medium" => "medium",
        _ => "high",
    })
}

fn translate_messages(messages: &[Value]) -> (Vec<String>, Vec<Value>) {
    let mut instructions = Vec::new();
    let mut input = Vec::new();
    let mut conversation_started = false;
    for message in messages {
        let role = message.get("role").and_then(|r| r.as_str()).unwrap_or("user");
        match role {
            "system" | "developer" => {
                let text = text_of(message.get("content"));
                if text.trim().is_empty() {
                    continue;
                }
                if conversation_started {
                    input.push(json!({ "role": "developer", "content": text }));
                } else {
                    instructions.push(text);
                }
            }
            "user" => {
                conversation_started = true;
                input.push(json!({ "role": "user", "content": user_content(message.get("content")) }));
            }
            "assistant" => {
                conversation_started = true;
                for detail in message
                    .get("reasoning_details")
                    .and_then(|d| d.as_array())
                    .into_iter()
                    .flatten()
                {
                    let ours = detail.get("type").and_then(|t| t.as_str()) == Some("reasoning.encrypted")
                        && detail.get("format").and_then(|f| f.as_str()) == Some(REASONING_FORMAT);
                    if let (true, Some(data)) = (ours, detail.get("data").and_then(|d| d.as_str())) {
                        // No `id`: with `store: false` nothing on OpenAI's side
                        // holds the item, so the encrypted content is the item.
                        input.push(json!({ "type": "reasoning", "summary": [], "encrypted_content": data }));
                    }
                }
                let text = text_of(message.get("content"));
                if !text.is_empty() {
                    input.push(json!({ "role": "assistant", "content": text }));
                }
                for call in message
                    .get("tool_calls")
                    .and_then(|c| c.as_array())
                    .into_iter()
                    .flatten()
                {
                    let function = call.get("function").unwrap_or(&Value::Null);
                    let arguments = match function.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Null) | None => "{}".to_string(),
                        Some(other) => other.to_string(),
                    };
                    input.push(json!({
                        "type": "function_call",
                        "call_id": call.get("id").and_then(|i| i.as_str()).unwrap_or_default(),
                        "name": function.get("name").and_then(|n| n.as_str()).unwrap_or_default(),
                        "arguments": arguments,
                    }));
                }
            }
            "tool" => {
                conversation_started = true;
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": message.get("tool_call_id").and_then(|i| i.as_str()).unwrap_or_default(),
                    "output": text_of(message.get("content")),
                }));
            }
            _ => {}
        }
    }
    (instructions, input)
}

/// The text of a message's content: the string itself, or its text parts
/// joined. `cache_control` and other part fields fall away here.
fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

/// A user turn's content: a plain string stays a string, and parts become
/// Responses input parts. Audio and video never reach here: a body carrying
/// either does not take this route (`super::carries_media`).
fn user_content(content: Option<&Value>) -> Value {
    let Some(Value::Array(parts)) = content else {
        return json!(text_of(content));
    };
    let mut out = Vec::new();
    for part in parts {
        match part.get("type").and_then(|t| t.as_str()) {
            Some("image_url") => {
                let image = part.get("image_url").unwrap_or(&Value::Null);
                let url = image.as_str().or_else(|| image.get("url").and_then(|u| u.as_str()));
                if let Some(url) = url {
                    let detail = image.get("detail").and_then(|d| d.as_str()).unwrap_or("auto");
                    out.push(json!({ "type": "input_image", "image_url": url, "detail": detail }));
                }
            }
            Some("file") => {
                let file = part.get("file").unwrap_or(&Value::Null);
                let mut item = json!({ "type": "input_file" });
                for key in ["filename", "file_data"] {
                    if let Some(v) = file.get(key) {
                        item[key] = v.clone();
                    }
                }
                out.push(item);
            }
            _ => {
                if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                    out.push(json!({ "type": "input_text", "text": text }));
                }
            }
        }
    }
    Value::Array(out)
}

/// Chat tool definitions lose their `function` wrapper. `strict` is passed
/// on only when the caller set it: unset, Responses tries strict mode and
/// falls back to best effort, which is what a chat-completions caller got.
fn translate_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter(|t| t.get("type").and_then(|v| v.as_str()) == Some("function"))
        .filter_map(|t| {
            let function = t.get("function")?;
            let name = function.get("name")?.as_str()?;
            let mut tool = json!({
                "type": "function",
                "name": name,
                "parameters": function
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
            });
            if let Some(description) = function.get("description") {
                tool["description"] = description.clone();
            }
            if let Some(strict) = function.get("strict").filter(|s| s.is_boolean()) {
                tool["strict"] = strict.clone();
            }
            Some(tool)
        })
        .collect()
}

fn translate_tool_choice(choice: &Value) -> Option<Value> {
    match choice {
        Value::String(s) => Some(json!(s)),
        Value::Object(o) => {
            let name = o.get("function").and_then(|f| f.get("name")).and_then(|n| n.as_str())?;
            Some(json!({ "type": "function", "name": name }))
        }
        _ => None,
    }
}

/// `response_format` becomes `text.format`. A JSON schema's fields move up a
/// level: chat nests them under `json_schema`, Responses does not.
fn translate_response_format(format: &Value) -> Option<Value> {
    match format.get("type").and_then(|t| t.as_str())? {
        "json_schema" => {
            let spec = format.get("json_schema")?;
            let mut out = json!({
                "type": "json_schema",
                "name": spec.get("name").and_then(|n| n.as_str()).unwrap_or("response"),
                "schema": spec.get("schema").cloned().unwrap_or_else(|| json!({})),
            });
            for key in ["strict", "description"] {
                if let Some(v) = spec.get(key) {
                    out[key] = v.clone();
                }
            }
            Some(out)
        }
        "json_object" => Some(json!({ "type": "json_object" })),
        _ => None,
    }
}

// ─── Response, collapsed ────────────────────────────────────────────────────

/// The status and body a non-streaming caller gets.
pub struct Collapsed {
    pub status: u16,
    pub body: Value,
}

/// Collapse a whole Responses event stream into one chat completion.
///
/// Inference counts as done only on `response.completed` (or a closing
/// `response.incomplete`), as OpenAI's docs require. A stream that fails says
/// why in the plan's words; one that just stops is a 502.
pub fn collapse(stream_text: &str, model: &str) -> Collapsed {
    let mut items_done: Vec<Value> = Vec::new();
    for data in sse_data(stream_text) {
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        match event.get("type").and_then(|t| t.as_str()).unwrap_or_default() {
            "response.output_item.done" => {
                if let Some(item) = event.get("item") {
                    items_done.push(item.clone());
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = event.get("response").cloned().unwrap_or(Value::Null);
                return Collapsed {
                    status: 200,
                    body: completion_from_response(&response, &items_done, model),
                };
            }
            "response.failed" => {
                let error = event
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .unwrap_or(&Value::Null);
                return Failure::from_error_object(error, 502).collapsed();
            }
            "error" => return Failure::from_error_object(&event, 502).collapsed(),
            _ => {}
        }
    }
    Failure {
        status: 502,
        code: "stream_incomplete".into(),
        message: "ChatGPT stopped answering before it finished. Try again.".into(),
    }
    .collapsed()
}

/// One chat completion from a finished Responses object. `streamed_items` is
/// what `response.output_item.done` carried, used when the closing event
/// arrives without its `output`.
fn completion_from_response(response: &Value, streamed_items: &[Value], model: &str) -> Value {
    let output = response
        .get("output")
        .and_then(|o| o.as_array())
        .filter(|o| !o.is_empty())
        .map(Vec::as_slice)
        .unwrap_or(streamed_items);

    let mut content = String::new();
    let mut tool_calls = Vec::new();
    let mut reasoning_text = String::new();
    let mut reasoning_details = Vec::new();
    for item in output {
        match item.get("type").and_then(|t| t.as_str()).unwrap_or_default() {
            "message" => {
                for part in item.get("content").and_then(|c| c.as_array()).into_iter().flatten() {
                    let text = part
                        .get("text")
                        .or_else(|| part.get("refusal"))
                        .and_then(|t| t.as_str());
                    content.push_str(text.unwrap_or_default());
                }
            }
            "function_call" => tool_calls.push(json!({
                "id": item.get("call_id").cloned().unwrap_or(Value::Null),
                "type": "function",
                "function": {
                    "name": item.get("name").cloned().unwrap_or(Value::Null),
                    "arguments": item.get("arguments").and_then(|a| a.as_str()).unwrap_or("{}"),
                },
            })),
            "reasoning" => {
                for part in item.get("summary").and_then(|s| s.as_array()).into_iter().flatten() {
                    reasoning_text.push_str(part.get("text").and_then(|t| t.as_str()).unwrap_or_default());
                }
                if let Some(detail) = reasoning_detail(item, reasoning_details.len()) {
                    reasoning_details.push(detail);
                }
            }
            _ => {}
        }
    }

    let finish_reason = if response.get("status").and_then(|s| s.as_str()) == Some("incomplete") {
        incomplete_reason(response)
    } else if !tool_calls.is_empty() {
        "tool_calls"
    } else {
        "stop"
    };

    let mut message = json!({ "role": "assistant", "content": content });
    if !tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(tool_calls);
    }
    if !reasoning_text.is_empty() {
        message["reasoning"] = json!(reasoning_text);
    }
    if !reasoning_details.is_empty() {
        message["reasoning_details"] = Value::Array(reasoning_details);
    }
    let mut body = json!({
        "id": response.get("id").cloned().unwrap_or(Value::Null),
        "object": "chat.completion",
        "model": model,
        "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason }],
    });
    if let Some(usage) = response.get("usage").filter(|u| u.is_object()) {
        body["usage"] = chat_usage(usage);
    }
    body
}

fn incomplete_reason(response: &Value) -> &'static str {
    match response
        .get("incomplete_details")
        .and_then(|d| d.get("reason"))
        .and_then(|r| r.as_str())
    {
        Some("content_filter") => "content_filter",
        _ => "length",
    }
}

/// A reasoning item as the agent loop keeps it, in the gateway's
/// `reasoning_details` shape, so the next step can send it back.
fn reasoning_detail(item: &Value, index: usize) -> Option<Value> {
    let data = item.get("encrypted_content").and_then(|d| d.as_str())?;
    Some(json!({
        "type": "reasoning.encrypted",
        "data": data,
        "id": item.get("id").cloned().unwrap_or(Value::Null),
        "format": REASONING_FORMAT,
        "index": index,
    }))
}

/// Responses usage in chat-completions words, so `app_ai_calls` and the chat
/// read it the way they read every other route. No `cost`: the plan reports
/// none, and the row's cost stays 0-as-unknown.
fn chat_usage(usage: &Value) -> Value {
    let field = |path: &[&str]| -> Option<Value> {
        let mut v = usage;
        for key in path {
            v = v.get(*key)?;
        }
        v.as_u64().map(|n| json!(n))
    };
    let mut out = json!({});
    if let Some(v) = field(&["input_tokens"]) {
        out["prompt_tokens"] = v;
    }
    if let Some(v) = field(&["output_tokens"]) {
        out["completion_tokens"] = v;
    }
    if let Some(v) = field(&["total_tokens"]) {
        out["total_tokens"] = v;
    }
    if let Some(v) = field(&["input_tokens_details", "cached_tokens"]) {
        out["prompt_tokens_details"] = json!({ "cached_tokens": v });
    }
    if let Some(v) = field(&["output_tokens_details", "reasoning_tokens"]) {
        out["completion_tokens_details"] = json!({ "reasoning_tokens": v });
    }
    out
}

/// Every `data:` payload in an SSE body, in order. Events end at a blank
/// line; only the data matters here, since each payload names its own type.
fn sse_data(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim))
}

// ─── Response, streamed ─────────────────────────────────────────────────────

/// Turns a Responses event stream into the chat-completion chunks
/// `agent/stream.rs` reads, as bytes arrive.
///
/// Network chunks split anywhere, so bytes wait in `pending` until a newline
/// ends their line. Splitting on `\n` never cuts a UTF-8 character: no byte of
/// a multi-byte character is `0x0A`.
pub struct StreamTranslator {
    model: String,
    id: String,
    pending: Vec<u8>,
    /// The Responses `output_index` of each function call → its chat
    /// `tool_calls[].index`, in the order the model made them.
    tool_index: HashMap<i64, i64>,
    /// Calls whose arguments arrived as deltas, so the closing item does
    /// not send them twice.
    streamed_arguments: HashSet<i64>,
    reasoning_blocks: usize,
    done: bool,
}

impl StreamTranslator {
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
            id: String::new(),
            pending: Vec::new(),
            tool_index: HashMap::new(),
            streamed_arguments: HashSet::new(),
            reasoning_blocks: 0,
            done: false,
        }
    }

    /// A terminal event arrived, and nothing after it is translated.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Take one network chunk and return the chat SSE bytes it completes.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            if self.done {
                continue;
            }
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if let Ok(event) = serde_json::from_str::<Value>(data) {
                self.event(&event, &mut out);
            }
        }
        out
    }

    /// The body closed. A last line without its newline is still a line. A
    /// stream that never reached a terminal event writes nothing more, and
    /// the reader reports the reply as interrupted.
    pub fn finish(&mut self) -> Vec<u8> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        self.pending.push(b'\n');
        self.feed(&[])
    }

    fn event(&mut self, event: &Value, out: &mut Vec<u8>) {
        let kind = event.get("type").and_then(|t| t.as_str()).unwrap_or_default();
        match kind {
            "response.created" | "response.in_progress" => {
                if let Some(id) = event.get("response").and_then(|r| r.get("id")).and_then(|i| i.as_str()) {
                    self.id = id.to_string();
                }
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(delta) = event.get("delta").and_then(|d| d.as_str()).filter(|d| !d.is_empty()) {
                    self.chunk(out, json!({ "content": delta }), None, None);
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(|d| d.as_str()).filter(|d| !d.is_empty()) {
                    self.chunk(out, json!({ "reasoning": delta }), None, None);
                }
            }
            "response.output_item.added" => {
                let item = event.get("item").unwrap_or(&Value::Null);
                if item.get("type").and_then(|t| t.as_str()) == Some("function_call") {
                    let output_index = event.get("output_index").and_then(|i| i.as_i64()).unwrap_or(0);
                    self.start_call(out, output_index, item);
                }
            }
            "response.function_call_arguments.delta" => {
                let output_index = event.get("output_index").and_then(|i| i.as_i64()).unwrap_or(0);
                let delta = event.get("delta").and_then(|d| d.as_str()).unwrap_or_default();
                if let (Some(index), false) = (self.tool_index.get(&output_index).copied(), delta.is_empty()) {
                    self.streamed_arguments.insert(output_index);
                    self.chunk(
                        out,
                        json!({ "tool_calls": [{ "index": index, "function": { "arguments": delta } }] }),
                        None,
                        None,
                    );
                }
            }
            "response.output_item.done" => {
                let item = event.get("item").unwrap_or(&Value::Null);
                let output_index = event.get("output_index").and_then(|i| i.as_i64()).unwrap_or(0);
                match item.get("type").and_then(|t| t.as_str()) {
                    Some("function_call") => {
                        if !self.tool_index.contains_key(&output_index) {
                            self.start_call(out, output_index, item);
                        }
                        let arguments = item.get("arguments").and_then(|a| a.as_str()).unwrap_or_default();
                        if !self.streamed_arguments.contains(&output_index) && !arguments.is_empty() {
                            self.streamed_arguments.insert(output_index);
                            let index = self.tool_index[&output_index];
                            self.chunk(
                                out,
                                json!({ "tool_calls": [{ "index": index, "function": { "arguments": arguments } }] }),
                                None,
                                None,
                            );
                        }
                    }
                    Some("reasoning") => {
                        if let Some(detail) = reasoning_detail(item, self.reasoning_blocks) {
                            self.reasoning_blocks += 1;
                            self.chunk(out, json!({ "reasoning_details": [detail] }), None, None);
                        }
                    }
                    _ => {}
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = event.get("response").unwrap_or(&Value::Null);
                let reason = if kind == "response.incomplete" {
                    incomplete_reason(response)
                } else if self.tool_index.is_empty() {
                    "stop"
                } else {
                    "tool_calls"
                };
                let usage = response.get("usage").filter(|u| u.is_object()).map(chat_usage);
                self.chunk(out, json!({}), Some(reason), usage);
                out.extend_from_slice(b"data: [DONE]\n\n");
                self.done = true;
            }
            "response.failed" => {
                let error = event
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .unwrap_or(&Value::Null);
                self.error_frame(out, &Failure::from_error_object(error, 502));
            }
            "error" => self.error_frame(out, &Failure::from_error_object(event, 502)),
            _ => {}
        }
    }

    fn start_call(&mut self, out: &mut Vec<u8>, output_index: i64, item: &Value) {
        let index = self.tool_index.len() as i64;
        self.tool_index.insert(output_index, index);
        let arguments = item.get("arguments").and_then(|a| a.as_str()).unwrap_or_default();
        if !arguments.is_empty() {
            self.streamed_arguments.insert(output_index);
        }
        self.chunk(
            out,
            json!({ "tool_calls": [{
                "index": index,
                "id": item.get("call_id").and_then(|c| c.as_str()).unwrap_or_default(),
                "type": "function",
                "function": {
                    "name": item.get("name").and_then(|n| n.as_str()).unwrap_or_default(),
                    "arguments": arguments,
                },
            }] }),
            None,
            None,
        );
    }

    fn chunk(&self, out: &mut Vec<u8>, delta: Value, finish_reason: Option<&str>, usage: Option<Value>) {
        let mut frame = json!({
            "id": self.id,
            "object": "chat.completion.chunk",
            "model": self.model,
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish_reason }],
        });
        if let Some(usage) = usage {
            frame["usage"] = usage;
        }
        out.extend_from_slice(b"data: ");
        out.extend_from_slice(frame.to_string().as_bytes());
        out.extend_from_slice(b"\n\n");
    }

    /// The error frame `agent/stream.rs` stops on, carrying the sentence for
    /// the person.
    fn error_frame(&mut self, out: &mut Vec<u8>, failure: &Failure) {
        let frame = json!({ "error": { "code": failure.code, "message": failure.message } });
        out.extend_from_slice(b"data: ");
        out.extend_from_slice(frame.to_string().as_bytes());
        out.extend_from_slice(b"\n\n");
        self.done = true;
    }
}

// ─── Errors ─────────────────────────────────────────────────────────────────

/// A refusal from the plan, in one sentence the person can act on.
///
/// The plan answers in three shapes (`errors-and-recovery`): `{"detail": …}`
/// from admission before a request starts, `{"error": {"code": …}}` after,
/// and a `response.failed` event once streaming has begun. All three land
/// here. A failed call never re-runs on the wallet.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl Failure {
    /// A non-2xx answer from `POST /v1/responses`, its body as text.
    pub fn from_http(status: u16, body: &str) -> Self {
        let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        if let Some(error) = parsed.get("error").filter(|e| e.is_object()) {
            return Self::from_error_object(error, status);
        }
        let detail = parsed
            .get("detail")
            .and_then(|d| d.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| body.chars().take(300).collect());
        let message = match status {
            401 => SIGN_IN_AGAIN.to_string(),
            429 => usage_limit_sentence(),
            503 => "ChatGPT plan use is unavailable right now. Try again in a few minutes.".to_string(),
            _ => format!("ChatGPT refused this request ({status}): {detail}"),
        };
        Self {
            status,
            code: format!("chatgpt_{status}"),
            message,
        }
    }

    /// An `error` object (`{code, message, param}`) from a response body or
    /// event. `fallback_status` applies when the code does not imply one.
    pub fn from_error_object(error: &Value, fallback_status: u16) -> Self {
        let code = error
            .get("code")
            .and_then(|c| c.as_str())
            .unwrap_or("unknown_error")
            .to_string();
        let upstream = error.get("message").and_then(|m| m.as_str()).unwrap_or_default();
        let param = error.get("param").and_then(|p| p.as_str());
        let (status, message) = match code.as_str() {
            "subscription_sharing_usage_limit_exceeded" => (429, usage_limit_sentence()),
            "subscription_sharing_user_not_eligible" => (
                403,
                "This ChatGPT account or workspace can't use its plan in other apps. Sign out of it in Settings, or ask your workspace admin.".to_string(),
            ),
            "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => (
                503,
                "ChatGPT couldn't check your plan just now. Try again in a few minutes.".to_string(),
            ),
            "subscription_sharing_invalid_user" => (401, SIGN_IN_AGAIN.to_string()),
            "subscription_sharing_unsupported_capability" => (
                400,
                match param {
                    Some(p) => format!("Your ChatGPT plan can't take part of this request ({p}). Nothing was sent again."),
                    None => "Your ChatGPT plan can't take part of this request. Nothing was sent again.".to_string(),
                },
            ),
            _ => {
                let status = match fallback_status {
                    0 => 502,
                    s => s,
                };
                let said = if upstream.is_empty() { code.as_str() } else { upstream };
                (status, format!("ChatGPT refused this request: {said}"))
            }
        };
        Self { status, code, message }
    }

    /// The JSON body every door caller reads: the gateway's
    /// `{"error": {"code", "message"}}` shape, so a caller that formats a
    /// failed body shows the sentence.
    pub fn body(&self) -> Value {
        json!({
            "error": { "code": self.code, "message": self.message },
            "message": self.message,
        })
    }

    fn collapsed(self) -> Collapsed {
        Collapsed {
            status: self.status,
            body: self.body(),
        }
    }
}

/// What a call says once the plan's sign-in has ended. Text never moves to
/// Virtues AI on its own, so the sentence names both ways forward.
pub const SIGN_IN_AGAIN: &str =
    "Your ChatGPT sign-in has ended. Sign in again in Settings, or sign out of your ChatGPT plan there to use Virtues AI.";

/// The usage-limit sentence. No reset time, percent or count: the code alone
/// does not say when the limit lifts, and an app-specific limit can apply too.
fn usage_limit_sentence() -> String {
    format!("You've reached your ChatGPT plan's usage limit for now. You can see your limits at {USAGE_SETTINGS_URL}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sse(events: &[Value]) -> String {
        events
            .iter()
            .map(|e| format!("event: {}\ndata: {}\n\n", e["type"].as_str().unwrap(), e))
            .collect()
    }

    /// Run a whole stream through the translator, split into tiny chunks so
    /// every line crosses a chunk boundary, and read it back with the same
    /// accumulator the chat uses.
    fn through_the_chat_reader(
        stream: &str,
    ) -> Result<crate::agent::stream::LlmStreamResult, crate::agent::stream::StreamError> {
        let mut tr = StreamTranslator::new("plan-model");
        let mut translated = Vec::new();
        for piece in stream.as_bytes().chunks(7) {
            translated.extend(tr.feed(piece));
        }
        translated.extend(tr.finish());
        let mut sse = crate::agent::stream::SseAccumulator::new();
        let mut emit = |_e: crate::agent::AgentEvent| {};
        for piece in translated.chunks(5) {
            if sse.feed(piece, &mut emit)? == crate::agent::stream::Flow::Done {
                return sse.finish(&mut emit);
            }
        }
        sse.eof(&mut emit)?;
        sse.finish(&mut emit)
    }

    #[test]
    fn system_messages_become_instructions_and_late_ones_developer_turns() {
        let body = json!({
            "model": "ours/standard",
            "temperature": 0.2,
            "max_tokens": 900,
            "messages": [
                { "role": "system", "content": [{ "type": "text", "text": "You are careful.", "cache_control": { "type": "ephemeral" } }] },
                { "role": "user", "content": "What did I do on Tuesday?" },
                { "role": "system", "content": "No more tool calls this turn." },
            ],
        });
        let out = to_responses_request(&body, "plan-model");
        assert_eq!(out["model"], "plan-model");
        assert_eq!(out["instructions"], "You are careful.");
        assert_eq!(
            out["input"][0],
            json!({ "role": "user", "content": "What did I do on Tuesday?" })
        );
        assert_eq!(
            out["input"][1],
            json!({ "role": "developer", "content": "No more tool calls this turn." })
        );
        assert_eq!(out["store"], false);
        assert_eq!(out["stream"], true);
        for dropped in ["temperature", "max_tokens", "max_output_tokens", "messages"] {
            assert!(out.get(dropped).is_none(), "{dropped} must not reach the plan");
        }
        assert!(!out.to_string().contains("cache_control"));
        assert!(
            !out.to_string().contains("\"role\":\"system\""),
            "a system item is rejected on this route"
        );
    }

    #[test]
    fn a_tool_round_trip_becomes_function_call_items() {
        let body = json!({
            "messages": [
                { "role": "user", "content": "How far did I walk?" },
                {
                    "role": "assistant",
                    "content": null,
                    "reasoning_details": [
                        { "type": "reasoning.encrypted", "data": "enc-1", "format": REASONING_FORMAT, "index": 0 },
                        { "type": "reasoning.text", "text": "from another route", "signature": "sig" },
                    ],
                    "tool_calls": [{ "id": "call_1", "type": "function", "function": { "name": "sql_query", "arguments": "{\"q\":\"steps\"}" } }],
                },
                { "role": "tool", "tool_call_id": "call_1", "content": "[{\"km\": 4}]" },
            ],
            "tools": [{ "type": "function", "function": { "name": "sql_query", "description": "Query the record.", "parameters": { "type": "object", "properties": { "q": { "type": "string" } } } } }],
            "tool_choice": { "type": "function", "function": { "name": "sql_query" } },
        });
        let out = to_responses_request(&body, "plan-model");
        let input = out["input"].as_array().unwrap();
        assert_eq!(
            input[1],
            json!({ "type": "reasoning", "summary": [], "encrypted_content": "enc-1" })
        );
        assert_eq!(
            input[2],
            json!({ "type": "function_call", "call_id": "call_1", "name": "sql_query", "arguments": "{\"q\":\"steps\"}" })
        );
        assert_eq!(
            input[3],
            json!({ "type": "function_call_output", "call_id": "call_1", "output": "[{\"km\": 4}]" })
        );
        assert_eq!(input.len(), 4, "only this route's reasoning goes back");
        assert_eq!(out["tools"][0]["name"], "sql_query");
        assert!(out["tools"][0].get("function").is_none());
        assert!(out["tools"][0].get("strict").is_none());
        assert_eq!(out["tool_choice"], json!({ "type": "function", "name": "sql_query" }));
    }

    #[test]
    fn a_json_schema_and_an_image_translate() {
        let body = json!({
            "messages": [{ "role": "user", "content": [
                { "type": "text", "text": "Describe this." },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } },
            ] }],
            "response_format": { "type": "json_schema", "json_schema": { "name": "scene", "strict": true, "schema": { "type": "object" } } },
            "reasoning": { "enabled": false },
        });
        let out = to_responses_request(&body, "plan-model");
        assert_eq!(
            out["input"][0]["content"],
            json!([
                { "type": "input_text", "text": "Describe this." },
                { "type": "input_image", "image_url": "data:image/png;base64,AAAA", "detail": "auto" },
            ])
        );
        assert_eq!(
            out["text"]["format"],
            json!({ "type": "json_schema", "name": "scene", "schema": { "type": "object" }, "strict": true })
        );
        assert_eq!(out["reasoning"]["effort"], "low");
    }

    #[test]
    fn effort_folds_onto_three_words() {
        for (asked, sent) in [
            ("minimal", "low"),
            ("none", "low"),
            ("medium", "medium"),
            ("xhigh", "high"),
            ("max", "high"),
        ] {
            let out = to_responses_request(&json!({ "messages": [], "reasoning_effort": asked }), "m");
            assert_eq!(out["reasoning"]["effort"], sent, "{asked}");
        }
        let unset = to_responses_request(&json!({ "messages": [] }), "m");
        assert!(unset["reasoning"].get("effort").is_none());
    }

    fn completed(output: Value, usage: Value) -> Value {
        json!({ "type": "response.completed", "response": { "id": "resp_1", "status": "completed", "output": output, "usage": usage } })
    }

    #[test]
    fn a_text_stream_reads_as_a_chat_reply_with_usage() {
        let stream = sse(&[
            json!({ "type": "response.created", "response": { "id": "resp_1" } }),
            json!({ "type": "response.output_text.delta", "delta": "Ann" }),
            json!({ "type": "response.output_text.delta", "delta": "é walked 4 km." }),
            completed(
                json!([]),
                json!({ "input_tokens": 120, "output_tokens": 9, "output_tokens_details": { "reasoning_tokens": 3 } }),
            ),
        ]);
        let step = through_the_chat_reader(&stream).unwrap();
        assert_eq!(step.content, "Anné walked 4 km.");
        let usage = step.usage.unwrap();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (120, 9));
        assert_eq!(usage.reasoning_tokens, Some(3));
        assert_eq!(usage.cost_micros, None, "the plan reports no cost");
    }

    #[test]
    fn a_streamed_tool_call_reaches_the_chat_reader_whole() {
        let stream = sse(&[
            json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "enc-9" } }),
            json!({ "type": "response.output_item.added", "output_index": 1, "item": { "type": "function_call", "call_id": "call_7", "name": "sql_query", "arguments": "" } }),
            json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "delta": "{\"q\":" }),
            json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "delta": "\"steps\"}" }),
            json!({ "type": "response.output_item.done", "output_index": 1, "item": { "type": "function_call", "call_id": "call_7", "name": "sql_query", "arguments": "{\"q\":\"steps\"}" } }),
            completed(json!([]), json!({ "input_tokens": 50, "output_tokens": 12 })),
        ]);
        let step = through_the_chat_reader(&stream).unwrap();
        assert_eq!(step.tool_calls.len(), 1);
        assert_eq!(step.tool_calls[0].id, "call_7");
        assert_eq!(step.tool_calls[0].name, "sql_query");
        assert_eq!(
            step.tool_calls[0].arguments,
            json!({ "q": "steps" }),
            "arguments are not sent twice"
        );
        assert_eq!(step.finish_reason, crate::agent::protocol::StepReason::ToolCalls);
        assert_eq!(step.reasoning_details.len(), 1);
        assert_eq!(step.reasoning_details[0]["data"], "enc-9");
        assert_eq!(step.reasoning_details[0]["format"], REASONING_FORMAT);
    }

    #[test]
    fn a_usage_limit_mid_stream_stops_the_reply_with_the_plans_sentence() {
        let stream = sse(&[
            json!({ "type": "response.output_text.delta", "delta": "Part" }),
            json!({ "type": "response.failed", "response": { "error": { "code": "subscription_sharing_usage_limit_exceeded", "message": "limit" } } }),
        ]);
        match through_the_chat_reader(&stream) {
            Err(crate::agent::stream::StreamError::Interrupted(message)) => {
                assert!(message.contains("usage limit"), "{message}");
                assert!(message.contains(USAGE_SETTINGS_URL));
            }
            other => panic!("expected an interruption, got {other:?}"),
        }
    }

    #[test]
    fn a_stream_that_just_stops_is_not_a_finished_reply() {
        let stream = sse(&[json!({ "type": "response.output_text.delta", "delta": "Half a" })]);
        assert!(matches!(
            through_the_chat_reader(&stream),
            Err(crate::agent::stream::StreamError::Interrupted(_))
        ));
        let collapsed = collapse(&stream, "m");
        assert_eq!(collapsed.status, 502);
    }

    #[test]
    fn a_collapsed_stream_is_one_chat_completion() {
        let stream = sse(&[
            json!({ "type": "response.output_text.delta", "delta": "{\"title\":" }),
            completed(
                json!([
                    { "type": "reasoning", "id": "rs_2", "summary": [{ "type": "summary_text", "text": "Thinking." }], "encrypted_content": "enc-2" },
                    { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "{\"title\":\"A quiet day\"}" }] },
                ]),
                json!({ "input_tokens": 40, "output_tokens": 8, "input_tokens_details": { "cached_tokens": 0 } }),
            ),
        ]);
        let out = collapse(&stream, "plan-model");
        assert_eq!(out.status, 200);
        let choice = &out.body["choices"][0];
        assert_eq!(choice["message"]["content"], "{\"title\":\"A quiet day\"}");
        assert_eq!(choice["finish_reason"], "stop");
        assert_eq!(choice["message"]["reasoning"], "Thinking.");
        assert_eq!(choice["message"]["reasoning_details"][0]["data"], "enc-2");
        assert_eq!(out.body["usage"]["prompt_tokens"], 40);
        assert_eq!(out.body["usage"]["completion_tokens"], 8);
        assert!(out.body["usage"].get("cost").is_none());
        assert_eq!(out.body["model"], "plan-model");
    }

    #[test]
    fn a_collapsed_tool_call_and_an_incomplete_reply() {
        let calls = sse(&[completed(
            json!([{ "type": "function_call", "call_id": "call_3", "name": "search", "arguments": "{}" }]),
            json!({}),
        )]);
        let out = collapse(&calls, "m");
        assert_eq!(out.body["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(out.body["choices"][0]["message"]["tool_calls"][0]["id"], "call_3");

        let cut = sse(&[json!({ "type": "response.incomplete", "response": {
            "status": "incomplete", "incomplete_details": { "reason": "max_output_tokens" },
            "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "Partial" }] }] } })]);
        let out = collapse(&cut, "m");
        assert_eq!(out.body["choices"][0]["finish_reason"], "length");
    }

    #[test]
    fn the_three_error_shapes_become_one_sentence_each() {
        let admission = Failure::from_http(403, r#"{"detail":"Region not supported"}"#);
        assert_eq!(admission.status, 403);
        assert!(admission.message.contains("Region not supported"));

        let limit = Failure::from_http(
            429,
            r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"x"}}"#,
        );
        assert_eq!(limit.status, 429);
        assert!(limit.message.contains("usage limit") && limit.message.contains(USAGE_SETTINGS_URL));
        for word in ["%", "hour", "minute", "reset"] {
            assert!(
                !limit.message.contains(word),
                "no countdown or percent: {}",
                limit.message
            );
        }
        assert_eq!(
            limit.body()["error"]["code"],
            "subscription_sharing_usage_limit_exceeded"
        );

        let not_eligible =
            Failure::from_error_object(&json!({ "code": "subscription_sharing_user_not_eligible" }), 403);
        assert!(not_eligible.message.contains("workspace"));

        let unsupported = Failure::from_error_object(
            &json!({ "code": "subscription_sharing_unsupported_capability", "param": "tools[0]" }),
            400,
        );
        assert!(unsupported.message.contains("tools[0]"));

        assert_eq!(Failure::from_http(401, "{}").message, SIGN_IN_AGAIN);
    }
}
