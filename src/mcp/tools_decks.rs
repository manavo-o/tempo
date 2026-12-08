use anki::notetype::{
    CardTemplate, CardTemplateConfig, NoteField, Notetype, NotetypeKind,
};
use anki::prelude::{NotetypeId, TimestampSecs, Usn};
use anki_proto::notetypes::stock_notetype::OriginalStockKind;
use serde_json::{Map, Value, json};

use crate::study::{DeckOptions, StudySession};

use super::helpers::{
    ToolOk, opt_bool, opt_str, opt_str_array, req_i64, req_str, resolve_deck_arg,
    resolve_notetype_arg, view_summary,
};

pub(crate) fn list_decks(session: &mut StudySession) -> Result<ToolOk, String> {
    let view = session.refresh().map_err(|e| e.to_string())?;
    let decks: Vec<Value> = view
        .decks
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "name": d.name,
                "depth": d.depth,
                "total_cards": d.total_cards,
                "counts": {
                    "new": d.counts.new,
                    "learning": d.counts.learning,
                    "review": d.counts.review,
                    "total": d.counts.total(),
                }
            })
        })
        .collect();
    ToolOk::read(json!({
        "current_deck_id": view.deck,
        "decks": decks,
    }))
}

pub(crate) fn create_deck(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let name = req_str(args, "name")?;
    let view = session.create_deck(&name).map_err(|e| e.to_string())?;
    let deck_id = session
        .col_mut()
        .get_deck_id(name.trim())
        .map_err(|e| e.to_string())?
        .map(|d| d.0);
    ToolOk::write(json!({
        "deck_id": deck_id,
        "name": name.trim(),
        "summary": view_summary(&view),
    }))
}

pub(crate) fn rename_deck(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let new_name = req_str(args, "new_name")
        .or_else(|_| req_str(args, "name"))?;
    let view = session
        .rename_deck(deck_id, &new_name)
        .map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "deck_id": deck_id,
        "new_name": new_name.trim(),
        "summary": view_summary(&view),
    }))
}

pub(crate) fn delete_deck(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let view = session.delete_deck(deck_id).map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "deleted_deck_id": deck_id,
        "summary": view_summary(&view),
    }))
}

pub(crate) fn get_deck_description(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let description = session
        .get_deck_description(deck_id)
        .map_err(|e| e.to_string())?;
    ToolOk::read(json!({
        "deck_id": deck_id,
        "description": description,
    }))
}

pub(crate) fn set_deck_description(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let description = req_str(args, "description")?;
    let view = session
        .set_deck_description(deck_id, &description)
        .map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "deck_id": deck_id,
        "description": description,
        "summary": view_summary(&view),
    }))
}

pub(crate) fn list_presets(session: &mut StudySession) -> Result<ToolOk, String> {
    let presets = session.list_presets().map_err(|e| e.to_string())?;
    let list: Vec<Value> = presets
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "use_count": p.use_count,
            })
        })
        .collect();
    ToolOk::read(json!({ "presets": list }))
}

pub(crate) fn get_deck_config(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let opts = session.get_deck_config(deck_id).map_err(|e| e.to_string())?;
    ToolOk::read(serialize_deck_options(&opts))
}

pub(crate) fn update_deck_config(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let mut opts = session.get_deck_config(deck_id).map_err(|e| e.to_string())?;

    if let Some(v) = args.get("new_per_day").and_then(|v| v.as_u64()) {
        opts.new_per_day = u32::try_from(v).map_err(|_| "new_per_day out of range".to_string())?;
    }
    if let Some(v) = args.get("reviews_per_day").and_then(|v| v.as_u64()) {
        opts.reviews_per_day =
            u32::try_from(v).map_err(|_| "reviews_per_day out of range".to_string())?;
    }
    if let Some(v) = args.get("fsrs_enabled").and_then(|v| v.as_bool()) {
        opts.fsrs_enabled = v;
    }
    if let Some(v) = args.get("fsrs_reschedule").and_then(|v| v.as_bool()) {
        opts.fsrs_reschedule = v;
    }
    if let Some(v) = args.get("desired_retention").and_then(|v| v.as_f64()) {
        opts.desired_retention = v as f32;
    }
    if let Some(v) = args.get("bury_new").and_then(|v| v.as_bool()) {
        opts.bury_new = v;
    }
    if let Some(v) = args.get("bury_reviews").and_then(|v| v.as_bool()) {
        opts.bury_reviews = v;
    }
    if let Some(v) = args.get("bury_interday").and_then(|v| v.as_bool()) {
        opts.bury_interday = v;
    }
    if let Some(v) = args.get("max_interval").and_then(|v| v.as_u64()) {
        opts.max_interval =
            u32::try_from(v).map_err(|_| "max_interval out of range".to_string())?;
    }
    if let Some(v) = args.get("starting_ease").and_then(|v| v.as_f64()) {
        opts.starting_ease = v as f32;
    }
    if let Some(v) = args.get("leech_threshold").and_then(|v| v.as_u64()) {
        opts.leech_threshold =
            u32::try_from(v).map_err(|_| "leech_threshold out of range".to_string())?;
    }
    if let Some(v) = args.get("timer_limit").and_then(|v| v.as_u64()) {
        opts.timer_limit = u32::try_from(v).map_err(|_| "timer_limit out of range".to_string())?;
    }
    if let Some(v) = args.get("show_timer").and_then(|v| v.as_bool()) {
        opts.show_timer = v;
    }
    if let Some(arr) = args.get("learn_steps").and_then(|v| v.as_array()) {
        opts.learn_steps = arr
            .iter()
            .filter_map(|x| x.as_f64().map(|f| f as f32))
            .collect();
    }
    if let Some(arr) = args.get("relearn_steps").and_then(|v| v.as_array()) {
        opts.relearn_steps = arr
            .iter()
            .filter_map(|x| x.as_f64().map(|f| f as f32))
            .collect();
    }

    let _view = session
        .update_deck_config(deck_id, opts.clone())
        .map_err(|e| e.to_string())?;
    let updated = session.get_deck_config(deck_id).map_err(|e| e.to_string())?;
    ToolOk::write(serialize_deck_options(&updated))
}

pub(crate) fn assign_preset(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let preset_id = req_i64(args, "preset_id")?;
    let view = session
        .assign_preset(deck_id, preset_id)
        .map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "deck_id": deck_id,
        "preset_id": preset_id,
        "summary": view_summary(&view),
    }))
}

pub(crate) fn list_note_types(session: &mut StudySession) -> Result<ToolOk, String> {
    let models = session.note_types().map_err(|e| e.to_string())?;
    let list: Vec<Value> = models
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.name,
                "fields": m.fields,
            })
        })
        .collect();
    ToolOk::read(json!({ "note_types": list }))
}

pub(crate) fn get_note_type(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let models = session.note_types().map_err(|e| e.to_string())?;
    let choice = resolve_notetype_arg(&models, args)?
        .ok_or_else(|| "Missing required parameter 'note_type' (ID or name).".to_string())?;
    let nt = session
        .col_mut()
        .get_notetype(NotetypeId(choice.id))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Note type {} not found.", choice.id))?;

    let is_cloze = nt.config.kind() == NotetypeKind::Cloze;
    let is_image_occlusion =
        nt.config.original_stock_kind() == OriginalStockKind::ImageOcclusion;

    let fields: Vec<Value> = nt
        .fields
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            json!({
                "ord": f.ord.unwrap_or(idx as u32),
                "name": f.name,
                "sticky": f.config.sticky,
                "rtl": f.config.rtl,
                "plain_text": f.config.plain_text,
            })
        })
        .collect();

    let templates: Vec<Value> = nt
        .templates
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            json!({
                "ord": t.ord.unwrap_or(idx as u32),
                "name": t.name,
                "qfmt": t.config.q_format,
                "afmt": t.config.a_format,
            })
        })
        .collect();

    ToolOk::read(json!({
        "id": nt.id.0,
        "name": nt.name,
        "kind": if is_cloze { "cloze" } else { "normal" },
        "is_cloze": is_cloze,
        "is_image_occlusion": is_image_occlusion,
        "css": nt.config.css,
        "fields": fields,
        "templates": templates,
    }))
}

pub(crate) fn create_note_type(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let name = req_str(args, "name")?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Note type name cannot be empty.".into());
    }
    let field_names = opt_str_array(args, "fields")?
        .ok_or_else(|| "Missing required parameter 'fields' (array of field names).".to_string())?;
    if field_names.is_empty() {
        return Err("Note type must have at least one field.".into());
    }
    let is_cloze = opt_bool(args, "is_cloze", false)?;
    let css = opt_str(args, "css")?;

    let mut nt = Notetype::default();
    nt.name = name.clone();
    if is_cloze {
        nt.config.kind = NotetypeKind::Cloze as i32;
    }
    if let Some(css) = css {
        nt.config.css = css;
    }

    nt.fields = field_names
        .iter()
        .enumerate()
        .map(|(idx, fname)| {
            let mut f = NoteField::new(fname.trim());
            f.ord = Some(idx as u32);
            f
        })
        .collect();

    let templates = match args.get("templates") {
        Some(Value::Array(arr)) if !arr.is_empty() => {
            let mut out = Vec::with_capacity(arr.len());
            for (idx, item) in arr.iter().enumerate() {
                let obj = item
                    .as_object()
                    .ok_or_else(|| "Each template must be an object with name, qfmt, afmt.".to_string())?;
                let tname = obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Card")
                    .to_string();
                let qfmt = obj
                    .get("qfmt")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("Template {idx} is missing 'qfmt'."))?
                    .to_string();
                let afmt = obj
                    .get("afmt")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("Template {idx} is missing 'afmt'."))?
                    .to_string();
                out.push(CardTemplate {
                    ord: Some(idx as u32),
                    mtime_secs: TimestampSecs(0),
                    usn: Usn(0),
                    name: tname,
                    config: CardTemplateConfig {
                        q_format: qfmt,
                        a_format: afmt,
                        ..Default::default()
                    },
                });
            }
            out
        }
        _ => {
            let first = &field_names[0];
            let second = field_names.get(1).unwrap_or(first);
            let (q_format, a_format) = if is_cloze {
                (
                    format!("{{{{cloze:{first}}}}}"),
                    format!("{{{{cloze:{first}}}}}<br>{{{{{second}}}}}"),
                )
            } else {
                (
                    format!("{{{{{first}}}}}"),
                    format!("{{{{FrontSide}}}}<hr id=answer>{{{{{second}}}}}"),
                )
            };
            vec![CardTemplate {
                ord: Some(0),
                mtime_secs: TimestampSecs(0),
                usn: Usn(0),
                name: if is_cloze { "Cloze" } else { "Card 1" }.into(),
                config: CardTemplateConfig {
                    q_format,
                    a_format,
                    ..Default::default()
                },
            }]
        }
    };
    nt.templates = templates;

    session
        .col_mut()
        .add_notetype(&mut nt, false)
        .map_err(|e| e.to_string())?;
    session.invalidate_study_caches();

    ToolOk::write(json!({
        "id": nt.id.0,
        "name": nt.name,
        "is_cloze": is_cloze,
        "fields": nt.fields.iter().map(|f| &f.name).collect::<Vec<_>>(),
        "templates": nt.templates.iter().map(|t| &t.name).collect::<Vec<_>>(),
    }))
}

fn serialize_deck_options(opts: &DeckOptions) -> Value {
    json!({
        "preset_id": opts.preset_id,
        "preset_name": opts.preset_name,
        "new_per_day": opts.new_per_day,
        "reviews_per_day": opts.reviews_per_day,
        "learn_steps": opts.learn_steps,
        "relearn_steps": opts.relearn_steps,
        "fsrs_enabled": opts.fsrs_enabled,
        "fsrs_reschedule": opts.fsrs_reschedule,
        "desired_retention": opts.desired_retention,
        "fsrs_params": opts.fsrs_params,
        "bury_new": opts.bury_new,
        "bury_reviews": opts.bury_reviews,
        "bury_interday": opts.bury_interday,
        "max_interval": opts.max_interval,
        "starting_ease": opts.starting_ease,
        "leech_threshold": opts.leech_threshold,
        "leech_action": opts.leech_action,
        "new_gather_order": opts.new_gather_order,
        "new_sort_order": opts.new_sort_order,
        "review_sort_order": opts.review_sort_order,
        "timer_limit": opts.timer_limit,
        "show_timer": opts.show_timer,
    })
}
