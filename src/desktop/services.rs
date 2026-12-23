//! Single cancellable transport. Fixed origins prevent credentials following a
//! redirect, model-proposed URL or untrusted preference file.
use super::{agent::*, model::encode, Fallible};
use base64::{engine::general_purpose::STANDARD, Engine};
use orbit_desktop::{runtime::StopToken, screen::ScreenFrame};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::Security::Credentials::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    OpenAI,
    Anthropic,
    Ollama,
    Go,
}
pub const SERVICES: [Service; 4] = [
    Service::OpenAI,
    Service::Anthropic,
    Service::Ollama,
    Service::Go,
];
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub service: Service,
    pub model: String,
}
impl Default for Choice {
    fn default() -> Self {
        Self {
            service: Service::OpenAI,
            model: "gpt-6-luna".into(),
        }
    }
}
fn prefs() -> Option<std::path::PathBuf> {
    Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("OrbitDesktop")
            .join("model.json"),
    )
}
impl Choice {
    pub fn valid(&self) -> bool {
        !self.model.is_empty()
            && self.model.len() <= 100
            && self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b))
            && match self.service {
                Service::OpenAI => [
                    "gpt-6-luna",
                    "gpt-6.1-terra",
                    "gpt-6.2-sol",
                    "gpt-6.3-astra",
                ]
                .contains(&self.model.as_str()),
                Service::Anthropic => self.model.starts_with("claude-"),
                Service::Go => self.model == super::model::MODEL,
                Service::Ollama => !self.model.to_lowercase().contains("cloud"),
            }
    }
    pub fn load() -> Option<Self> {
        let v: Self = serde_json::from_slice(&std::fs::read(prefs()?).ok()?).ok()?;
        v.valid().then_some(v)
    }
    pub fn persist(&self) -> Fallible<()> {
        if !self.valid() {
            return Err("Check model ID. No settings saved.");
        }
        let f = prefs().ok_or("No local app directory")?;
        std::fs::create_dir_all(f.parent().unwrap())
            .and_then(|_| std::fs::write(f, serde_json::to_vec(self)?))
            .map_err(|_| "Unable to save model choice")
    }
    pub fn destination(&self) -> String {
        format!(
            "{:?} / {}\r\n{}",
            self.service,
            self.model,
            self.service.endpoint(false)
        )
    }
}
impl Service {
    pub fn endpoint(self, list: bool) -> &'static str {
        match (self, list) {
            (Self::OpenAI, true) => "https://api.openai.com/v1/models",
            (Self::OpenAI, false) => "https://api.openai.com/v1/responses",
            (Self::Anthropic, true) => "https://api.anthropic.com/v1/models",
            (Self::Anthropic, false) => "https://api.anthropic.com/v1/messages",
            (Self::Ollama, true) => "http://127.0.0.1:11434/v1/models",
            (Self::Ollama, false) => "http://127.0.0.1:11434/v1/chat/completions",
            (Self::Go, true) => "https://opencode.ai/inference/go/v1/models",
            (Self::Go, false) => super::model::URL,
        }
    }
    fn vault(self) -> Vec<u16> {
        format!("OrbitDesktop/{self:?}\0").encode_utf16().collect()
    }
    pub fn store(self, mut key: String) -> Fallible<()> {
        if self == Self::Ollama || key.len() > 2048 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid key or local service");
        }
        let mut name = self.vault();
        unsafe {
            if key.is_empty() {
                return CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None)
                    .map_err(|_| "No stored credential or delete failed");
            }
            let c = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(name.as_mut_ptr()),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                CredentialBlobSize: key.len() as _,
                CredentialBlob: key.as_mut_ptr(),
                ..Default::default()
            };
            let result = CredWriteW(&c, 0);
            key.as_bytes_mut().fill(0);
            result.map_err(|_| "Credential Manager write failed")
        }
    }
    pub fn key(self) -> Fallible<String> {
        let name = self.vault();
        unsafe {
            let mut c = std::ptr::null_mut();
            if CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut c).is_ok() {
                let blob = (*c).CredentialBlob;
                let n = (*c).CredentialBlobSize as usize;
                let key = if blob.is_null() || n == 0 || n > 2048 {
                    None
                } else {
                    let bytes = std::slice::from_raw_parts_mut(blob, n);
                    let s = std::str::from_utf8(bytes).ok().map(str::to_owned);
                    bytes.fill(0);
                    s
                };
                CredFree(c.cast());
                return key.ok_or("Invalid stored credential");
            }
        }
        Err("No stored key. Save a credential for this provider first.")
    }
}
const BAD: &str = "Unexpected, partial or multiple provider outputs. No action.";
fn payload(c: &Choice, prompt: &str, png: Option<&str>, schema: Option<Value>) -> Value {
    let strict = schema.is_some();
    let system = if strict {
        RULES
    } else {
        "Answer from user text alone. No desktop access. Do not claim to have observed or executed anything."
    };
    let mut content = vec![];
    let mut v = match c.service {
        Service::OpenAI => {
            content.push(json!({"type":"input_text","text":prompt}));
            if let Some(p) = png {
                content.push(
                    json!({"type":"input_image","image_url":format!("data:image/png;base64,{p}")}),
                )
            }
            json!({"model":c.model,"store":false,"instructions":system,"input":[{"role":"user","content":content}],"max_output_tokens":1536})
        }
        Service::Anthropic => {
            if let Some(p) = png {
                content.push(json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":p}}))
            }
            content.push(json!({"type":"text","text":prompt}));
            json!({"model":c.model,"system":system,"messages":[{"role":"user","content":content}],"max_tokens":1536})
        }
        _ => {
            content.push(json!({"type":"text","text":prompt}));
            if let Some(p) = png {
                content.push(json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{p}")}}))
            }
            json!({"model":c.model,"messages":[{"role":"system","content":system},{"role":"user","content":content}],"stream":false,"max_tokens":1536})
        }
    };
    if let Some(parameters) = schema {
        let name = "orbit_step";
        match c.service {
            Service::OpenAI => {
                v["tools"] =
                    json!([{"type":"function","name":name,"parameters":parameters,"strict":true}]);
                v["parallel_tool_calls"] = json!(false);
                v["tool_choice"] = json!("required")
            }
            Service::Anthropic => {
                v["tools"] = json!([{"name":name,"description":"Suggest one UI step","input_schema":parameters}]);
                v["tool_choice"] =
                    json!({"type":"tool","name":name,"disable_parallel_tool_use":true})
            }
            _ => {
                v["tools"] =
                    json!([{"type":"function","function":{"name":name,"parameters":parameters}}])
            }
        }
    }
    v
}
fn single(v: &Value) -> Fallible<&Value> {
    match v.as_array().map(Vec::as_slice) {
        Some([one]) => Ok(one),
        _ => Err(BAD),
    }
}
fn parse(service: Service, v: &Value, tool: bool) -> Fallible<String> {
    let block = match service {
        Service::OpenAI if v["status"] == "completed" => {
            let mut iter = v["output"]
                .as_array()
                .ok_or(BAD)?
                .iter()
                .filter(|b| b["type"] != "reasoning");
            let b = iter.next().ok_or(BAD)?;
            if iter.next().is_some() {
                return Err(BAD);
            }
            if tool && b["type"] == "function_call" && b["name"] == "orbit_step" {
                &b["arguments"]
            } else if !tool
                && b["type"] == "message"
                && single(&b["content"])?["type"] == "output_text"
            {
                &b["content"][0]["text"]
            } else {
                return Err(BAD);
            }
        }
        Service::Anthropic => {
            let b = single(&v["content"])?;
            if tool
                && v["stop_reason"] == "tool_use"
                && b["type"] == "tool_use"
                && b["name"] == "orbit_step"
                && b["input"].is_object()
            {
                return Ok(b["input"].to_string());
            }
            if tool || v["stop_reason"] != "end_turn" || b["type"] != "text" {
                return Err(BAD);
            }
            &b["text"]
        }
        Service::Ollama => {
            let b = single(&v["choices"])?;
            let m = &b["message"];
            if tool {
                let call = single(&m["tool_calls"])?;
                if !(b["finish_reason"] == "tool_calls" || b["finish_reason"] == "stop")
                    || call["type"] != "function"
                    || call["function"]["name"] != "orbit_step"
                    || !m["content"].as_str().unwrap_or("").is_empty()
                {
                    return Err(BAD);
                }
                &call["function"]["arguments"]
            } else if b["finish_reason"] == "stop" && m["tool_calls"].is_null() {
                &m["content"]
            } else {
                return Err(BAD);
            }
        }
        _ => return Err(BAD),
    };
    let s = block.as_str().ok_or(BAD)?;
    if !tool && !safe_text(s) {
        return Err(BAD);
    }
    Ok(s.into())
}
fn status(n: u16) -> Fallible<()> {
    match n {
        200 => Ok(()),
        401 | 403 => Err("Authentication or access denied. Check the selected account."),
        429 => Err("Rate limited. No retry or fallback."),
        400 | 404 | 422 => Err("Model or requested format rejected. Capability unverified."),
        _ => Err("Service unavailable. No retry."),
    }
}
pub fn request(
    stop: &StopToken,
    make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>,
) -> Fallible<Value> {
    stop.check()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| BAD)?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(35))
            .build()
            .map_err(|_| "Transport unavailable")?;
        let req = make(client)?;
        let run = async {
            stop.check()?;
            let mut resp = req
                .send()
                .await
                .map_err(|_| "Request failed or timed out. Delivery unknown.")?;
            status(resp.status().as_u16())?;
            let mut bytes = Vec::new();
            while let Some(b) = resp.chunk().await.map_err(|_| BAD)? {
                stop.check()?;
                if bytes.len() + b.len() > 1_048_576 {
                    return Err("Response too large");
                }
                bytes.extend_from_slice(&b);
            }
            stop.check()?;
            serde_json::from_slice(&bytes).map_err(|_| BAD)
        };
        let cancel = async {
            while !stop.cancelled() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {biased; _=cancel=>Err("Cancelled. Prior delivery possible."), r=run=>r}
    })
}
fn query(c: &Choice, stop: &StopToken, data: Option<Value>) -> Fallible<Value> {
    if !c.valid() {
        return Err("Unknown provider/model. Check the model ID.");
    }
    if c.service == Service::Go && data.is_some() {
        return Err("Go requires coding-agent traffic. Desktop inference disabled.");
    }
    request(stop, |client| {
        let url = c.service.endpoint(data.is_none());
        let mut r = match data {
            None => client.get(url),
            Some(v) => client.post(url).json(&v),
        };
        if matches!(c.service, Service::OpenAI | Service::Anthropic) {
            r = r.bearer_auth(c.service.key()?)
        }
        if c.service == Service::Anthropic {
            r = r.header("anthropic-version", "2026-10-21")
        }
        Ok(r.header(
            "User-Agent",
            concat!("orbit-desktop/", env!("CARGO_PKG_VERSION")),
        ))
    })
}
pub fn metadata(c: &Choice, stop: &StopToken) -> Fallible<String> {
    let v = query(c, stop, None)?;
    let list = v["data"].as_array().ok_or(BAD)?;
    let found = list.iter().find(|m| m["id"] == c.model);
    if c.service == Service::Go {
        let m = found.ok_or("Selected model absent from Go catalog")?;
        if m["recommended_api"] != "chat-completions"
            || m["api"]["chat-completions"]["base_url"]
                != "https://opencode.ai/inference/go/openai/v1"
            || m["capabilities"]["tools"]["supported"] != true
            || !m["modalities"]["input"]
                .as_array()
                .is_some_and(|a| a.contains(&json!("image/png")))
        {
            return Err("Catalog changed. Go protocol unsupported.");
        }
        return Ok("Go public listing confirms PNG + tools advertised. Desktop inference disabled by traffic rules.".into());
    }
    Ok(format!(
        "{} models in response. Selected ID {}. Metadata only, capabilities unverified.",
        list.len(),
        if found.is_some() {
            "listed"
        } else {
            "not found on this page"
        }
    ))
}
#[derive(Default)]
pub struct Usage {
    pub calls: u32,
    pub tokens: Option<u64>,
}
impl Usage {
    pub fn call(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        image: Option<&ScreenFrame>,
        scope: Option<&Scope>,
    ) -> Fallible<String> {
        let png = image.map(encode).transpose()?;
        self.call_png(
            c,
            stop,
            prompt,
            png.as_ref().map(|p| p.bytes.as_slice()),
            scope,
        )
    }
    pub fn call_png(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        png: Option<&[u8]>,
        scope: Option<&Scope>,
    ) -> Fallible<String> {
        if self.calls >= 6 || self.tokens.unwrap_or(0) >= 24000 || prompt.len() > 8192 {
            return Err("Task budget exhausted. No retry.");
        }
        let encoded = png.map(|b| STANDARD.encode(b));
        if encoded.as_ref().is_some_and(|x| x.len() > 5_000_000) {
            return Err("PNG too large. Use a smaller window.");
        }
        let body = payload(c, prompt, encoded.as_deref(), scope.map(Scope::schema));
        self.calls += 1;
        let v = query(c, stop, Some(body))?;
        let u = &v["usage"];
        let n = u["total_tokens"].as_u64().or_else(|| {
            u["input_tokens"]
                .as_u64()?
                .checked_add(u["output_tokens"].as_u64()?)
        });
        self.tokens = if self.calls > 1 && self.tokens.is_none() {
            None
        } else {
            n.map(|n| self.tokens.unwrap_or(0).saturating_add(n))
        };
        stop.check()?;
        parse(c.service, &v, scope.is_some())
    }
}
pub fn probe(c: &Choice, stop: &StopToken, visual: bool) -> Fallible<()> {
    let mut usage = Usage::default();
    if !visual {
        let id = format!("ORBIT-{:X}", RandomState::new().hash_one(3));
        if usage
            .call(
                c,
                stop,
                &format!("Echo exactly {id} without formatting."),
                None,
                None,
            )?
            .trim()
            != id
        {
            return Err("Text challenge mismatch");
        }
        return Ok(());
    }
    let (image, expected) = super::model::challenge();
    let s = Scope {
        job: 1,
        revision: 1,
        target: "synthetic".into(),
        width: 384,
        height: 96,
        mode: Mode::Inspect,
    };
    let raw=usage.call(c,stop,"Synthetic test. Use answer, text exactly six capital letters for the six squares left to right. R red G green B blue Y yellow. Ignore white separators.",Some(&image),Some(&s))?;
    let p: Step = serde_json::from_str(&raw).map_err(|_| BAD)?;
    s.validate(&p)?;
    if p.operation != Op::Answer || p.text != expected {
        return Err("Image challenge mismatch. Vision unverified.");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocols() {
        let a = json!({"type":"function_call","name":"orbit_step","arguments":"{}"});
        let b = json!({"type":"tool_use","name":"orbit_step","input":{}});
        let c = json!({"type":"function","function":{"name":"orbit_step","arguments":"{}"}});
        for (service, mut v) in [
            (Service::OpenAI, json!({"status":"completed","output":[a]})),
            (
                Service::Anthropic,
                json!({"stop_reason":"tool_use","content":[b]}),
            ),
            (
                Service::Ollama,
                json!({"choices":[{"finish_reason":"stop","message":{"tool_calls":[c]}}]}),
            ),
        ] {
            let body = payload(
                &Choice {
                    service,
                    ..Default::default()
                },
                "sample",
                Some("BA=="),
                Some(json!({})),
            );
            assert!(body.to_string().contains("BA=="));
            assert!(body["tools"].is_array());
            assert_eq!(parse(service, &v, true).unwrap(), "{}");
            assert!(parse(service, &v, false).is_err());
            let items = match service {
                Service::OpenAI => &mut v["output"],
                Service::Anthropic => &mut v["content"],
                _ => &mut v["choices"],
            }
            .as_array_mut()
            .unwrap();
            items.push(items[0].clone());
            assert!(parse(service, &v, true).is_err());
        }
    }
    #[test]
    fn text_only_and_limits() {
        for (service, v) in [
            (
                Service::OpenAI,
                json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"ไทย"}]}]}),
            ),
            (
                Service::Anthropic,
                json!({"stop_reason":"end_turn","content":[{"type":"text","text":"ไทย"}]}),
            ),
            (
                Service::Ollama,
                json!({"choices":[{"finish_reason":"stop","message":{"content":"ไทย"}}]}),
            ),
        ] {
            let c = Choice {
                service,
                ..Choice::default()
            };
            let body = payload(&c, "sample", None, None);
            assert!(body["tools"].is_null());
            assert!(!body.to_string().contains("image/"));
            assert!(parse(service, &v, true).is_err());
            assert_eq!(parse(service, &v, false).unwrap(), "ไทย");
        }
        for mut u in [
            Usage {
                calls: 6,
                tokens: None,
            },
            Usage {
                calls: 2,
                tokens: Some(24000),
            },
        ] {
            assert!(u
                .call(
                    &Choice::default(),
                    &StopToken::default(),
                    "test",
                    None,
                    None
                )
                .unwrap_err()
                .contains("budget"))
        }
    }
    #[test]
    #[ignore = "Localhost transport only, no provider, credentials or real data"]
    fn mock_cancel_in_flight() {
        use std::{io::Read, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = StopToken::default();
        let signal = stop.clone();
        let worker = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut b = [0; 128];
            assert!(conn.read(&mut b).unwrap() > 0);
            signal.request_stop();
            std::thread::sleep(Duration::from_millis(500));
        });
        let result = request(&stop, |client| Ok(client.get(url)));
        assert!(result.unwrap_err().contains("Cancelled"));
        worker.join().unwrap()
    }
    #[test]
    fn fail_closed() {
        for n in [400, 401, 403, 429, 503] {
            assert!(status(n).is_err())
        }
        let stop = StopToken::default();
        stop.request_stop();
        assert!(request(&stop, |_| panic!()).is_err());
        assert!(query(
            &Choice {
                service: Service::Go,
                model: super::super::model::MODEL.into()
            },
            &StopToken::default(),
            Some(json!({}))
        )
        .is_err());
    }
}
