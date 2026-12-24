//! Manual discovery only. Catalog contents never enter the capability registry.
use super::*;

#[derive(Clone, PartialEq, Eq)]
pub struct Key(Service, &'static str, u64);

impl Key {
    pub fn current(service: Service) -> Self {
        Self(
            service,
            service.endpoint(true),
            service.credential_revision(),
        )
    }
}
#[derive(Default)]
pub struct Catalog {
    key: Option<Key>,
    rows: Vec<String>,
}
impl Catalog {
    pub fn matches(&self, key: &Key) -> bool {
        self.key.as_ref() == Some(key)
    }
    pub fn filter<'a>(&'a self, needle: &str) -> impl Iterator<Item = &'a String> {
        let needle = needle.to_lowercase();
        self.rows
            .iter()
            .filter(move |row| row.to_lowercase().contains(&needle))
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
}
const INVALID: &str = "Invalid or incomplete provider catalog. Type the model ID manually.";
fn page(s: Service, v: &Value) -> Fallible<Vec<String>> {
    let models = if s == Service::Go {
        parse_go_catalog(v)
            .map_err(legacy_error)?
            .into_iter()
            .map(|m| (m.id, m.name))
            .collect::<Vec<_>>()
    } else {
        v["data"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .map(|m| {
                let id = m["id"].as_str().ok_or(INVALID)?;
                let name = m["display_name"]
                    .as_str()
                    .or_else(|| m["name"].as_str())
                    .unwrap_or("");
                Ok((id.to_owned(), name.to_owned()))
            })
            .collect::<Fallible<Vec<_>>>()?
    };
    let mut rows = Vec::new();
    for (id, name) in models {
        if !(Choice {
            fast: false,
            low: false,
            service: s,
            model: id.clone(),
        })
        .valid()
        {
            continue;
        }
        rows.push(
            if name != id
                && safe_text(&name)
                && !name.contains(['\r', '\n'])
                && name.len() <= 140
                && !name.contains("sk-")
            {
                format!("{id}  ·  {name}")
            } else {
                id
            },
        );
    }
    Ok(rows)
}
fn collect(key: Key, mut get: impl FnMut(Option<&str>) -> Fallible<Value>) -> Fallible<Catalog> {
    let mut rows = vec![];
    let mut cursor = None::<String>;
    for _ in 0..16 {
        let v = get(cursor.as_deref())?;
        rows.extend(page(key.0, &v)?);
        if rows.len() > 10000 {
            return Err(INVALID);
        }
        if !v["has_more"].as_bool().unwrap_or(false) {
            rows.sort();
            rows.dedup();
            if rows.is_empty() {
                return Err("No compatible models returned. Type an ID or check this account.");
            }
            return Ok(Catalog {
                key: Some(key),
                rows,
            });
        }
        let after = v["last_id"]
            .as_str()
            .filter(|s| safe_text(s) && s.len() <= 200)
            .ok_or(INVALID)?;
        if Some(after) == cursor.as_deref()
            || !matches!(key.0, Service::Anthropic | Service::OpenAI)
        {
            return Err(INVALID);
        }
        cursor = Some(after.into());
    }
    Err(INVALID)
}
pub fn fetch(service: Option<Service>, stop: &StopToken) -> Fallible<Catalog> {
    let s = service.ok_or("Discovery unavailable. Select a supported provider.")?;
    let key = Key::current(s);
    let result = collect(key.clone(), |cursor| {
        stop.check()?;
        if Key::current(s) != key {
            return Err("Credential changed. Fetch again.");
        }
        request_with_limit(
            &mut Delivery::NotSent,
            Some(&Choice {
                service: s,
                model: "catalog".into(),
                fast: false,
                low: false,
            }),
            stop,
            2_097_152,
            |client| {
                let mut r = client.get(s.endpoint(true));
                if matches!(s, Service::OpenAI | Service::Anthropic) {
                    r = r.bearer_auth(s.key()?);
                }
                if s == Service::Anthropic {
                    r = r.header("anthropic-version", "2026-10-21");
                }
                if let Some(id) = cursor {
                    r = r.query(&[(
                        if s == Service::Anthropic {
                            "after_id"
                        } else {
                            "after"
                        },
                        id,
                    )]);
                }
                Ok(r)
            },
        )
        .map(|p| p.0)
        .map_err(legacy_error)
    })?;
    stop.check()?;
    if !result.matches(&Key::current(s)) {
        return Err("Credential changed. Fetch again.");
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn catalog_refresh_and_credential_change() {
        let key = Key(Service::Anthropic, "origin", 1);
        let c=collect(key.clone(),|after|Ok(if after.is_none(){
            json!({"data":[{"id":"claude-a","display_name":"First"}],"has_more":true,"last_id":"a"})
        }else{
            assert_eq!(after,Some("a"));
            json!({"data":[{"id":"claude-b"}]})
        })).unwrap();
        assert_eq!(c.filter("FIRST").count(), 1);
        assert_eq!(c.len(), 2);
        for changed in [
            Key(Service::Anthropic, "other", 1),
            Key(Service::Anthropic, "origin", 2),
            Key(Service::OpenAI, "origin", 1),
        ] {
            assert!(!c.matches(&changed));
        }
        let c = collect(key, |_| Ok(json!({"data":[{"id":"claude-c"}]}))).unwrap();
        assert_eq!(c.filter("first").count(), 0);
        assert_eq!(c.len(), 1);
    }
    #[test]
    fn unsupported_invalid_credentials_and_partial_catalog() {
        assert!(fetch(None, &StopToken::default()).is_err());
        assert!(legacy_error(http_error(401)).contains("denied"));
        assert!(collect(Key(Service::OpenAI, "origin", 0), |_| Ok(
            json!({"data":[{"id":"m"}],"has_more":true})
        ))
        .is_err());
        assert!(page(Service::Ollama, &json!({"data":[{"id":"sk-secret"}]}))
            .unwrap()
            .is_empty());
    }
}
