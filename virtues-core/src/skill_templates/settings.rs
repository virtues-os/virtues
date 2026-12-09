//! A skill's `settings`: the values a person can set, which the skill
//! declares in its file with a type and an optional default.
//!
//! ```yaml
//! metadata:
//!   settings: items (number 1-10, 3), city (text), units (metric | imperial, metric)
//! ```
//!
//! The declaration comes from the file. The person's values live in the
//! skill's row as `config.settings`, which reconcile leaves alone, and are
//! laid over the defaults when a run starts ([`resolve`]). A run gets them
//! as `input.settings`, as `{{name}}` in its prompt ([`fill`]) and as a
//! one-row `settings` table in its gate ([`gate_cte`]). The design is in
//! agents/plan/skill-settings-plan.md.

use serde_json::{Map, Value};

/// One declared setting.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub name: String,
    pub kind: Kind,
    /// `None` makes the setting required.
    pub default: Option<Value>,
}

/// What a setting's value may be.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Number { min: Option<f64>, max: Option<f64> },
    Text,
    Choice(Vec<String>),
}

/// The settings a run uses, after the person's values are laid over the
/// defaults.
#[derive(Debug, Default, PartialEq)]
pub struct Resolved {
    /// Every setting that has a value, by name.
    pub values: Map<String, Value>,
    /// One sentence for each of the person's values that is not used.
    pub dropped: Vec<String>,
    /// Required settings with no value, which keep the skill from running.
    pub missing: Vec<String>,
}

/// Read a `settings` value. `Err` holds one sentence per problem.
pub fn parse(text: &str) -> Result<Vec<Setting>, Vec<String>> {
    let mut out: Vec<Setting> = Vec::new();
    let mut errors = Vec::new();
    for entry in split_outside(text, ',', true).into_iter().map(str::trim).filter(|e| !e.is_empty()) {
        match parse_entry(entry) {
            Ok(s) if out.iter().any(|o| o.name == s.name) => {
                errors.push(format!("`settings` names `{}` twice.", s.name));
            }
            Ok(s) => out.push(s),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

fn parse_entry(entry: &str) -> Result<Setting, String> {
    let shape = || {
        format!("`settings` has \"{entry}\". Each setting is a name and its type in parentheses, such as `items (number 1-10, 3)`.")
    };
    let open = entry.find('(').ok_or_else(shape)?;
    let inner = entry[open + 1..].strip_suffix(')').ok_or_else(shape)?;
    let name = entry[..open].trim();
    if !valid_name(name) {
        return Err(format!(
            "`settings` has the name \"{name}\". A name is lowercase letters, digits and underscores, starting with a letter."
        ));
    }
    let mut halves = split_outside(inner, ',', false).into_iter();
    let ty = halves.next().unwrap_or_default().trim();
    let default = halves.next().map(str::trim);
    if halves.next().is_some() {
        return Err(format!("`{name}` in `settings` has more than one default."));
    }
    let kind = parse_kind(name, ty)?;
    let default = match default {
        None => None,
        Some(raw) => {
            let raw = unquote(raw);
            let value = match &kind {
                Kind::Number { .. } => raw
                    .parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number)
                    .ok_or_else(|| format!("`{name}` in `settings` is a number, and its default \"{raw}\" is not one."))?,
                _ => Value::String(raw.to_string()),
            };
            Some(kind.check(&value).map_err(|why| format!("The default of `{name}` in `settings` does not fit: {why}"))?)
        }
    };
    Ok(Setting { name: name.to_string(), kind, default })
}

fn parse_kind(name: &str, ty: &str) -> Result<Kind, String> {
    if ty == "text" {
        return Ok(Kind::Text);
    }
    if ty == "number" {
        return Ok(Kind::Number { min: None, max: None });
    }
    if let Some(range) = ty.strip_prefix("number ") {
        let range = range.trim();
        // The `-` between the two ends, found after a leading minus sign.
        let split = range.char_indices().skip(1).find(|(_, c)| *c == '-').map(|(i, _)| i);
        let ends = split.map(|i| (range[..i].trim().parse::<f64>(), range[i + 1..].trim().parse::<f64>()));
        return match ends {
            Some((Ok(min), Ok(max))) if min <= max => Ok(Kind::Number { min: Some(min), max: Some(max) }),
            _ => Err(format!("`{name}` in `settings` has the range \"{range}\". A range is two numbers, the smaller first, such as `number 1-10`.")),
        };
    }
    if ty.contains('|') {
        let options: Vec<String> = ty.split('|').map(|o| o.trim().to_string()).collect();
        if options.iter().any(|o| o.is_empty() || o.contains(char::is_whitespace)) {
            return Err(format!("`{name}` in `settings` has an empty choice or a choice with a space. Each choice is one word."));
        }
        if (1..options.len()).any(|i| options[..i].contains(&options[i])) {
            return Err(format!("`{name}` in `settings` lists a choice twice."));
        }
        return Ok(Kind::Choice(options));
    }
    Err(format!(
        "`{name}` in `settings` has the type \"{ty}\". A type is `number`, `number 1-10`, `text`, or choices such as `metric | imperial`."
    ))
}

impl Kind {
    /// `value` as this kind stores it, or why it does not fit. A number may
    /// arrive as a string from a form.
    pub fn check(&self, value: &Value) -> Result<Value, String> {
        match self {
            Kind::Number { min, max } => {
                let n = match value {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                }
                .filter(|n| n.is_finite())
                .ok_or("it is not a number.")?;
                if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                    return Err(format!(
                        "{} is outside {} to {}.",
                        show_number(n),
                        show_number(min.unwrap_or(f64::MIN)),
                        show_number(max.unwrap_or(f64::MAX))
                    ));
                }
                // A whole number stays whole, so code reads `3` and not `3.0`.
                if n.fract() == 0.0 && n.abs() < 9e15 {
                    return Ok(Value::from(n as i64));
                }
                serde_json::Number::from_f64(n).map(Value::Number).ok_or_else(|| "it is not a number.".to_string())
            }
            Kind::Text => match value {
                Value::String(s) if !s.contains('\n') => Ok(Value::String(s.clone())),
                Value::String(_) => Err("it is more than one line.".into()),
                _ => Err("it is not text.".into()),
            },
            Kind::Choice(options) => match value {
                Value::String(s) if options.contains(s) => Ok(Value::String(s.clone())),
                _ => Err(format!("it is not one of {}.", options.join(", "))),
            },
        }
    }
}

/// The person's values in `row` (the row's `config.settings`) laid over
/// the defaults of `declared`. A value whose setting is gone, or that no
/// longer fits its type, is dropped with a sentence and the default is used.
pub fn resolve(declared: &[Setting], row: Option<&Value>) -> Resolved {
    let mut out = Resolved::default();
    let given = row.and_then(Value::as_object);
    if let Some(given) = given {
        for name in given.keys().filter(|n| !declared.iter().any(|s| &s.name == *n)) {
            out.dropped.push(format!("`{name}` is no longer a setting of this skill, so your value for it is not used."));
        }
    }
    for s in declared {
        let mine = given.and_then(|g| g.get(&s.name)).filter(|v| !v.is_null());
        let value = match mine.map(|v| s.kind.check(v)) {
            Some(Ok(v)) => Some(v),
            Some(Err(why)) => {
                let fallback = if s.default.is_some() { " Its default is used." } else { "" };
                out.dropped.push(format!("Your value for `{}` is not used, because {why}{fallback}", s.name));
                s.default.clone()
            }
            None => s.default.clone(),
        };
        match value {
            Some(v) => {
                out.values.insert(s.name.clone(), v);
            }
            None => out.missing.push(s.name.clone()),
        }
    }
    out
}

/// The row's `config.settings` after `patch`, an object of values by
/// name where `null` removes a value. A name the skill does not declare, or
/// a value that does not fit, refuses the whole patch with a sentence. A
/// stored value whose setting is gone is dropped here too.
pub fn merge(declared: &[Setting], row: Option<&Value>, patch: &Value) -> Result<Map<String, Value>, String> {
    let patch = patch.as_object().ok_or("`settings` is an object of values by name.")?;
    let mut out: Map<String, Value> = row
        .and_then(Value::as_object)
        .map(|m| m.iter().filter(|(k, _)| declared.iter().any(|s| &s.name == *k)).map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    for (name, value) in patch {
        let s = declared
            .iter()
            .find(|s| &s.name == name)
            .ok_or_else(|| format!("`{name}` is not a setting of this skill."))?;
        if value.is_null() {
            out.remove(name);
        } else {
            let v = s.kind.check(value).map_err(|why| format!("`{name}` was not saved, because {why}"))?;
            out.insert(name.clone(), v);
        }
    }
    Ok(out)
}

/// The settings as the skill's page shows them: each with its type, default
/// and the person's own value (`null` when they set none or it no longer
/// fits), and whether the skill needs a value before it can run. The
/// sentences are the values [`resolve`] drops.
pub fn describe(declared: &[Setting], row: Option<&Value>) -> (Vec<Value>, Vec<String>) {
    let resolved = resolve(declared, row);
    let given = row.and_then(Value::as_object);
    let list = declared
        .iter()
        .map(|s| {
            let mine = given.and_then(|g| g.get(&s.name)).and_then(|v| s.kind.check(v).ok());
            let mut out = serde_json::json!({
                "name": s.name,
                "default": s.default,
                "value": mine,
                "required": s.default.is_none(),
                "missing": resolved.missing.contains(&s.name),
            });
            let o = out.as_object_mut().expect("an object");
            match &s.kind {
                Kind::Number { min, max } => {
                    o.insert("type".into(), "number".into());
                    o.insert("min".into(), serde_json::json!(min));
                    o.insert("max".into(), serde_json::json!(max));
                }
                Kind::Text => {
                    o.insert("type".into(), "text".into());
                }
                Kind::Choice(options) => {
                    o.insert("type".into(), "choice".into());
                    o.insert("options".into(), serde_json::json!(options));
                }
            }
            out
        })
        .collect();
    (list, resolved.dropped)
}

/// What a run whose required settings have no value records as its
/// summary.
pub fn missing_sentence(missing: &[String]) -> String {
    let names: Vec<String> = missing.iter().map(|n| format!("`{n}`")).collect();
    let list = match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("It needs a value for {list} before it can run. Set it on this skill's page.")
}

/// The names a prompt asks for as `{{name}}`, in order, each once.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, name, _) in spans(text) {
        if !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// `text` with each `{{name}}` that has a value replaced by it. A name with
/// no value stays as written.
pub fn fill(text: &str, values: &Map<String, Value>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, name, end) in spans(text) {
        if let Some(v) = values.get(name) {
            out.push_str(&text[at..start]);
            out.push_str(&show(v));
            at = end;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The one-row `settings` table a gate reads, as a CTE without `WITH`, and
/// the values to bind to its parameters in order. Every value is bound, so
/// nothing a person typed is pasted into the SQL. `None` when the skill has
/// no setting with a value.
pub fn gate_cte(declared: &[Setting], values: &Map<String, Value>) -> Option<(String, Vec<String>)> {
    let mut columns = Vec::new();
    let mut binds = Vec::new();
    for s in declared {
        let Some(v) = values.get(&s.name) else { continue };
        binds.push(show(v));
        let cast = match s.kind {
            Kind::Number { .. } => "::text::numeric",
            _ => "::text",
        };
        // A name is lowercase letters, digits and underscores, so it is a
        // plain identifier.
        columns.push(format!("${}{cast} AS {}", binds.len(), s.name));
    }
    (!columns.is_empty()).then(|| (format!("settings AS (SELECT {})", columns.join(", ")), binds))
}

/// A value as a prompt and a gate read it: a whole number without `.0`.
fn show(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map(show_number).unwrap_or_else(|| n.to_string()),
        other => other.to_string(),
    }
}

fn show_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

/// Each `{{name}}` in `text`: where it starts, the name, and where it ends.
/// Spaces inside the braces are allowed.
fn spans(text: &str) -> Vec<(usize, &str, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("{{").map(|i| from + i) {
        let Some(close) = text[open + 2..].find("}}").map(|i| open + 2 + i) else { break };
        let name = text[open + 2..close].trim();
        if valid_name(name) {
            out.push((open, name, close + 2));
            from = close + 2;
        } else {
            from = open + 2;
        }
    }
    out
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

/// `text` split on `sep` where it is outside double quotes and, when
/// `depth` is set, outside parentheses.
fn split_outside(text: &str, sep: char, depth: bool) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut level, mut quoted, mut start) = (0i32, false, 0);
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if depth && !quoted => level += 1,
            ')' if depth && !quoted => level -= 1,
            c if c == sep && !quoted && level == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn declared() -> Vec<Setting> {
        parse(r#"items (number 1-10, 3), city (text), units (metric | imperial, metric), place (text, "Elmridge, VT")"#).unwrap()
    }

    #[test]
    fn each_type_reads_with_its_default() {
        let d = declared();
        assert_eq!(d.len(), 4);
        assert_eq!(d[0], Setting { name: "items".into(), kind: Kind::Number { min: Some(1.0), max: Some(10.0) }, default: Some(json!(3)) });
        assert_eq!(d[1].kind, Kind::Text);
        assert_eq!(d[1].default, None, "no default makes it required");
        assert_eq!(d[2].kind, Kind::Choice(vec!["metric".into(), "imperial".into()]));
        assert_eq!(d[3].default, Some(json!("Elmridge, VT")), "a quoted default keeps its comma");
        assert_eq!(parse("offset (number -5-5, -2)").unwrap()[0].kind, Kind::Number { min: Some(-5.0), max: Some(5.0) });
        assert!(parse("").unwrap().is_empty());
    }

    #[test]
    fn a_malformed_entry_is_refused_with_a_sentence() {
        for (text, says) in [
            ("items", "a name and its type in parentheses"),
            ("Items (number)", "lowercase letters"),
            ("items (count)", "has the type \"count\""),
            ("items (number 10-1)", "the smaller first"),
            ("items (number 1-10, 30)", "outside 1 to 10"),
            ("items (number, three)", "is not one"),
            ("units (metric | imperial, kelvin)", "not one of metric, imperial"),
            ("units (metric | metric)", "a choice twice"),
            ("units (metric | very big)", "one word"),
            ("items (number), items (text)", "names `items` twice"),
            ("items (number, 1, 2)", "more than one default"),
        ] {
            let e = parse(text).unwrap_err();
            assert!(e.iter().any(|e| e.contains(says)), "{text}: {e:?}");
        }
    }

    #[test]
    fn values_lay_over_defaults_and_bad_ones_are_dropped() {
        let d = declared();
        let r = resolve(&d, Some(&json!({ "items": "5", "city": "Elmridge", "units": "kelvin", "gone": 1 })));
        assert_eq!(r.values["items"], json!(5), "a number from a form arrives as a string");
        assert_eq!(r.values["city"], json!("Elmridge"));
        assert_eq!(r.values["units"], json!("metric"), "a value that does not fit falls back to the default");
        assert!(r.missing.is_empty());
        assert_eq!(r.dropped.len(), 2, "{:?}", r.dropped);
        assert!(r.dropped.iter().any(|d| d.contains("`gone` is no longer a setting")));
        assert!(r.dropped.iter().any(|d| d.contains("`units`") && d.contains("default is used")));

        let none = resolve(&d, None);
        assert_eq!(none.missing, ["city"], "a required setting with no value");
        assert_eq!(missing_sentence(&none.missing), "It needs a value for `city` before it can run. Set it on this skill's page.");
    }

    #[test]
    fn a_prompt_gets_its_values_and_keeps_unknown_names() {
        let values = resolve(&declared(), Some(&json!({ "city": "Elmridge" }))).values;
        let prompt = "List {{ items }} things to do in {{city}}, in {{units}} units. Keep {{other}} and {{Not A Name}}.";
        assert_eq!(placeholders(prompt), ["items", "city", "units", "other"]);
        assert_eq!(fill(prompt, &values), "List 3 things to do in Elmridge, in metric units. Keep {{other}} and {{Not A Name}}.");
    }

    #[test]
    fn a_patch_sets_clears_and_refuses() {
        let d = declared();
        let row = json!({ "city": "Elmridge", "gone": 1 });
        let merged = merge(&d, Some(&row), &json!({ "items": "7", "city": null })).unwrap();
        assert_eq!(Value::Object(merged), json!({ "items": 7 }), "set, cleared, and a stale value dropped");
        assert!(merge(&d, None, &json!({ "colour": "red" })).unwrap_err().contains("`colour` is not a setting"));
        assert!(merge(&d, None, &json!({ "items": 40 })).unwrap_err().contains("outside 1 to 10"));
        assert!(merge(&d, None, &json!([])).is_err());
    }

    #[test]
    fn the_page_sees_each_setting_with_its_value() {
        let d = declared();
        let (list, notes) = describe(&d, Some(&json!({ "items": 4, "units": "kelvin" })));
        assert_eq!(list[0], json!({ "name": "items", "type": "number", "min": 1.0, "max": 10.0, "default": 3, "value": 4, "required": false, "missing": false }));
        assert_eq!(list[1]["missing"], json!(true), "city is required and has no value");
        assert_eq!(list[2]["value"], Value::Null, "a value that no longer fits shows as none");
        assert_eq!(list[2]["options"], json!(["metric", "imperial"]));
        assert_eq!(notes.len(), 1, "{notes:?}");
    }

    #[test]
    fn a_gate_reads_bound_values() {
        let d = declared();
        let values = resolve(&d, Some(&json!({ "city": "O'Brien; drop table x" }))).values;
        let (cte, binds) = gate_cte(&d, &values).unwrap();
        assert_eq!(cte, "settings AS (SELECT $1::text::numeric AS items, $2::text AS city, $3::text AS units, $4::text AS place)");
        assert_eq!(binds, ["3", "O'Brien; drop table x", "metric", "Elmridge, VT"], "text is bound, never pasted");
        assert!(gate_cte(&[], &values).is_none());
    }
}
