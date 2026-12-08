use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::study::{NoteTypeChoice, StudySession, StudyView};

pub(crate) struct ToolOk {
    pub data: Value,
    pub mutated: bool,
}

impl ToolOk {
    pub fn read(data: Value) -> Result<Self, String> {
        Ok(Self {
            data,
            mutated: false,
        })
    }

    pub fn write(data: Value) -> Result<Self, String> {
        Ok(Self {
            data,
            mutated: true,
        })
    }
}

pub(crate) fn args_map(params: &Value) -> Result<Map<String, Value>, String> {
    match params.get("arguments") {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err("Tool 'arguments' must be a JSON object.".into()),
    }
}

pub(crate) fn req_str(args: &Map<String, Value>, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!("Parameter '{key}' must be a string.")),
        None => Err(format!("Missing required parameter '{key}'.")),
    }
}

pub(crate) fn opt_str(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("Parameter '{key}' must be a string.")),
    }
}

pub(crate) fn req_i64(args: &Map<String, Value>, key: &str) -> Result<i64, String> {
    match args.get(key) {
        Some(Value::Number(n)) => n
            .as_i64()
            .ok_or_else(|| format!("Parameter '{key}' must be an integer.")),
        Some(_) => Err(format!("Parameter '{key}' must be an integer.")),
        None => Err(format!("Missing required parameter '{key}'.")),
    }
}

pub(crate) fn opt_u64(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("Parameter '{key}' must be a non-negative integer.")),
        Some(_) => Err(format!("Parameter '{key}' must be a non-negative integer.")),
    }
}

pub(crate) fn opt_u32(args: &Map<String, Value>, key: &str, default: u32) -> Result<u32, String> {
    match opt_u64(args, key)? {
        None => Ok(default),
        Some(n) => u32::try_from(n)
            .map_err(|_| format!("Parameter '{key}' is out of u32 range.")),
    }
}

pub(crate) fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("Parameter '{key}' must be a boolean.")),
    }
}

pub(crate) fn req_i64_array(args: &Map<String, Value>, key: &str) -> Result<Vec<i64>, String> {
    let Some(val) = args.get(key) else {
        return Err(format!("Missing required parameter '{key}'."));
    };
    let Some(arr) = val.as_array() else {
        return Err(format!("Parameter '{key}' must be an array of integers."));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .as_i64()
            .ok_or_else(|| format!("All items in '{key}' must be integers."))?;
        out.push(id);
    }
    Ok(out)
}

pub(crate) fn opt_str_array(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let Some(arr) = val.as_array() else {
        return Err(format!("Parameter '{key}' must be an array of strings."));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("All items in '{key}' must be strings."))?;
        out.push(s.to_string());
    }
    Ok(Some(out))
}

pub(crate) fn parse_tags_value(val: &Value) -> Result<String, String> {
    match val {
        Value::String(s) => Ok(s.trim().to_string()),
        Value::Array(arr) => {
            let mut tags = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| "Tag array items must be strings.".to_string())?;
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    tags.push(trimmed.replace(' ', "_"));
                }
            }
            Ok(tags.join(" "))
        }
        _ => Err("Parameter 'tags' must be a string or array of strings.".into()),
    }
}

pub(crate) fn opt_tags(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => parse_tags_value(v).map(Some),
    }
}

pub(crate) fn req_tags(args: &Map<String, Value>, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(v) => parse_tags_value(v),
        None => Err(format!("Missing required parameter '{key}'.")),
    }
}

pub(crate) fn resolve_deck_val(session: &mut StudySession, val: &Value) -> Result<i64, String> {
    match val {
        Value::Number(n) => {
            let id = n
                .as_i64()
                .ok_or_else(|| "Deck ID must be an integer.".to_string())?;
            let exists = session
                .col_mut()
                .get_deck(anki::prelude::DeckId(id))
                .map_err(|e| e.to_string())?
                .is_some();
            if !exists {
                return Err(format!("Deck with id {id} not found."));
            }
            Ok(id)
        }
        Value::String(name) => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err("Deck name cannot be empty.".into());
            }
            let deck_id = session
                .col_mut()
                .get_deck_id(trimmed)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Deck '{trimmed}' not found."))?;
            Ok(deck_id.0)
        }
        _ => Err("Deck must be an integer ID or deck name string.".into()),
    }
}

pub(crate) fn resolve_deck_arg(
    session: &mut StudySession,
    args: &Map<String, Value>,
    primary_key: &str,
) -> Result<i64, String> {
    if let Some(v) = args.get(primary_key).filter(|v| !v.is_null()) {
        return resolve_deck_val(session, v);
    }
    for alias in ["deck_id", "deck_name", "deck"] {
        if alias != primary_key
            && let Some(v) = args.get(alias).filter(|v| !v.is_null())
        {
            return resolve_deck_val(session, v);
        }
    }
    Err(format!("Missing required parameter '{primary_key}'."))
}

pub(crate) fn opt_deck_arg(
    session: &mut StudySession,
    args: &Map<String, Value>,
    primary_key: &str,
) -> Result<Option<i64>, String> {
    if let Some(v) = args.get(primary_key).filter(|v| !v.is_null()) {
        return resolve_deck_val(session, v).map(Some);
    }
    for alias in ["deck_id", "deck_name", "deck"] {
        if alias != primary_key
            && let Some(v) = args.get(alias).filter(|v| !v.is_null())
        {
            return resolve_deck_val(session, v).map(Some);
        }
    }
    Ok(None)
}

pub(crate) fn resolve_notetype_val(
    models: &[NoteTypeChoice],
    val: &Value,
) -> Result<NoteTypeChoice, String> {
    match val {
        Value::Number(n) => {
            let id = n
                .as_i64()
                .ok_or_else(|| "Note type ID must be an integer.".to_string())?;
            models
                .iter()
                .find(|m| m.id == id)
                .cloned()
                .ok_or_else(|| format!("Note type with id {id} not found."))
        }
        Value::String(name) => {
            let trimmed = name.trim();
            models
                .iter()
                .find(|m| m.name == trimmed)
                .or_else(|| models.iter().find(|m| m.name.eq_ignore_ascii_case(trimmed)))
                .cloned()
                .ok_or_else(|| format!("Note type '{trimmed}' not found."))
        }
        _ => Err("Note type must be an integer ID or name string.".into()),
    }
}

pub(crate) fn resolve_notetype_arg(
    models: &[NoteTypeChoice],
    args: &Map<String, Value>,
) -> Result<Option<NoteTypeChoice>, String> {
    for key in [
        "note_type",
        "notetype",
        "notetype_id",
        "notetype_name",
        "model_id",
        "model_name",
    ] {
        if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
            return resolve_notetype_val(models, v).map(Some);
        }
    }
    Ok(None)
}

pub(crate) fn build_fields_vec(
    val: &Value,
    model: &NoteTypeChoice,
    existing: Option<&[String]>,
) -> Result<Vec<String>, String> {
    match val {
        Value::Array(arr) => {
            if arr.len() != model.fields.len() {
                return Err(format!(
                    "Note type '{}' expects {} fields ({:?}), got {}.",
                    model.name,
                    model.fields.len(),
                    model.fields,
                    arr.len()
                ));
            }
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| "Field values must be strings.".to_string())?;
                out.push(s.to_string());
            }
            Ok(out)
        }
        Value::Object(map) => {
            let mut out = match existing {
                Some(prev) if prev.len() == model.fields.len() => prev.to_vec(),
                _ => vec![String::new(); model.fields.len()],
            };
            let mut lookup: HashMap<String, usize> = HashMap::new();
            for (idx, name) in model.fields.iter().enumerate() {
                lookup.insert(name.to_lowercase(), idx);
            }
            for (k, v) in map {
                let s = v
                    .as_str()
                    .ok_or_else(|| format!("Field '{k}' value must be a string."))?;
                let idx = model
                    .fields
                    .iter()
                    .position(|f| f == k)
                    .or_else(|| lookup.get(&k.to_lowercase()).copied())
                    .ok_or_else(|| {
                        format!(
                            "Unknown field '{k}' for note type '{}'. Valid fields: {:?}",
                            model.name, model.fields
                        )
                    })?;
                out[idx] = s.to_string();
            }
            Ok(out)
        }
        _ => Err("'fields' must be an object mapping field names to strings, or an array of strings.".into()),
    }
}

pub(crate) fn view_summary(view: &StudyView) -> Value {
    json!({
        "current_deck_id": view.deck,
        "current_deck_name": view.name,
        "counts": {
            "new": view.counts.new,
            "learning": view.counts.learning,
            "review": view.counts.review,
            "total": view.counts.total(),
        },
        "completed_today_session": view.completed,
        "can_undo": view.can_undo,
        "can_redo": view.can_redo,
        "undo_label": view.undo_label,
        "redo_label": view.redo_label,
        "message": view.message,
    })
}

pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.len() % 4 != 0 {
        return Err("Invalid base64 length.".into());
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for chunk in cleaned.chunks_exact(4) {
        let a = val(chunk[0]).ok_or_else(|| "Invalid base64 character.".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "Invalid base64 character.".to_string())?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| "Invalid base64 character.".to_string())?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| "Invalid base64 character.".to_string())?;
                out.push((c << 6) | d);
            }
        } else if chunk[3] != b'=' {
            return Err("Invalid base64 padding.".into());
        }
    }
    Ok(out)
}
