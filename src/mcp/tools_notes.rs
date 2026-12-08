use std::collections::HashSet;
use std::path::PathBuf;

use anki::notes::Note;
use anki::prelude::{DeckId, DeckKind, NotetypeId};
use serde_json::{Map, Value, json};

use crate::study::{BrowseCardState, BrowseMode, NoteTypeChoice, SortMode, StudySession};

use super::helpers::{
    ToolOk, build_fields_vec, decode_base64, opt_bool, opt_deck_arg, opt_str, opt_str_array,
    opt_tags, opt_u32, opt_u64, req_i64, req_i64_array, req_str, req_tags, resolve_deck_arg,
    resolve_deck_val, resolve_notetype_arg, resolve_notetype_val, view_summary,
};

pub(crate) fn search_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let query = opt_str(args, "query")?.unwrap_or_default();
    let mode_str = opt_str(args, "mode")?.unwrap_or_else(|| "cards".to_string());
    let mode = match mode_str.as_str() {
        "cards" => BrowseMode::Cards,
        "notes" => BrowseMode::Notes,
        _ => return Err("Parameter 'mode' must be 'cards' or 'notes'.".into()),
    };
    let offset = opt_u64(args, "offset")?.unwrap_or(0) as usize;
    let limit = opt_u64(args, "limit")?.unwrap_or(50).clamp(1, 200) as usize;

    let mut all_rows = Vec::new();
    let page = session
        .browse_sorted(&query, mode, SortMode::NoOrder, offset)
        .map_err(|e| e.to_string())?;
    let total = page.total;
    let actual_offset = page.offset;
    let skip_in_page = offset.saturating_sub(actual_offset);

    for row in page.rows.into_iter().skip(skip_in_page) {
        if all_rows.len() >= limit {
            break;
        }
        all_rows.push(serialize_browse_row(&row));
    }

    if all_rows.len() < limit && actual_offset + crate::study::BrowsePage::SIZE < total {
        let next_page = session
            .browse_sorted(
                &query,
                mode,
                SortMode::NoOrder,
                actual_offset + crate::study::BrowsePage::SIZE,
            )
            .map_err(|e| e.to_string())?;
        for row in next_page.rows {
            if all_rows.len() >= limit {
                break;
            }
            all_rows.push(serialize_browse_row(&row));
        }
    }

    ToolOk::read(json!({
        "query": query,
        "mode": mode_str,
        "total": total,
        "offset": offset,
        "returned": all_rows.len(),
        "results": all_rows,
    }))
}

fn serialize_browse_row(row: &crate::study::BrowseRow) -> Value {
    let state = match row.state {
        BrowseCardState::New => "new",
        BrowseCardState::Learning => "learning",
        BrowseCardState::Review => "review",
        BrowseCardState::Relearning => "relearning",
    };
    json!({
        "id": row.key,
        "note_id": row.note_id,
        "title": row.title,
        "detail": row.detail,
        "deck_name": row.deck_name,
        "state": state,
        "due": row.due,
        "interval": row.interval,
        "flag": row.flag,
        "suspended": row.suspended,
        "buried": row.buried,
        "tags": row.tags,
    })
}

pub(crate) fn get_note(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_id = req_i64(args, "note_id")?;
    let draft = session.note_draft(note_id).map_err(|e| e.to_string())?;
    let card_ids: Vec<i64> = session
        .col_mut()
        .search_cards(&format!("nid:{note_id}"), SortMode::NoOrder)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|c| c.0)
        .collect();

    let mut fields_map = Map::new();
    for (name, val) in draft.model.fields.iter().zip(draft.fields.iter()) {
        fields_map.insert(name.clone(), Value::String(val.clone()));
    }
    let tags: Vec<&str> = draft.tags.split_whitespace().collect();

    ToolOk::read(json!({
        "note_id": draft.id,
        "note_type": {
            "id": draft.model.id,
            "name": draft.model.name,
            "field_names": draft.model.fields,
        },
        "fields": fields_map,
        "fields_ordered": draft.fields,
        "tags": tags,
        "card_ids": card_ids,
    }))
}

pub(crate) fn get_card(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_id = req_i64(args, "card_id")?;
    let info = session.card_info(card_id).map_err(|e| e.to_string())?;
    let revlog: Vec<Value> = info
        .revlog
        .iter()
        .map(|r| {
            json!({
                "time": r.time,
                "review_kind": r.review_kind,
                "button_chosen": r.button_chosen,
                "interval_secs": r.interval_secs,
                "last_interval_secs": r.last_interval_secs,
                "ease": r.ease,
                "taken_secs": r.taken_secs,
                "stability": r.stability,
                "difficulty": r.difficulty,
            })
        })
        .collect();

    ToolOk::read(json!({
        "card_id": info.card_id,
        "note_id": info.note_id,
        "deck": info.deck,
        "original_deck": info.original_deck,
        "added": info.added,
        "first_review": info.first_review,
        "latest_review": info.latest_review,
        "due_date": info.due_date,
        "due_position": info.due_position,
        "interval": info.interval,
        "ease": info.ease,
        "reviews": info.reviews,
        "lapses": info.lapses,
        "average_secs": info.average_secs,
        "total_secs": info.total_secs,
        "card_type": info.card_type,
        "notetype": info.notetype,
        "stability": info.stability,
        "difficulty": info.difficulty,
        "fsrs_retrievability": info.fsrs_retrievability,
        "fsrs_enabled": info.fsrs_enabled,
        "desired_retention": info.desired_retention,
        "preset": info.preset,
        "revlog": revlog,
    }))
}

pub(crate) fn create_note(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let models = session.note_types().map_err(|e| e.to_string())?;
    let deck_id = match opt_deck_arg(session, args, "deck")? {
        Some(id) => id,
        None => session
            .col_mut()
            .get_current_deck()
            .map_err(|e| e.to_string())?
            .id
            .0,
    };
    let model = match resolve_notetype_arg(&models, args)? {
        Some(m) => m,
        None => default_notetype(&models)?,
    };
    let fields_val = args
        .get("fields")
        .ok_or_else(|| "Missing required parameter 'fields'.".to_string())?;
    let tags = opt_tags(args, "tags")?.unwrap_or_default();

    let (note_id, cards_added) = add_single_note(session, deck_id, &model, fields_val, &tags)?;
    session.invalidate_study_caches();

    ToolOk::write(json!({
        "note_id": note_id,
        "cards_added": cards_added,
        "deck_id": deck_id,
        "note_type": model.name,
    }))
}

pub(crate) fn create_notes(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let notes_arr = args
        .get("notes")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing required parameter 'notes' (array of note objects).".to_string())?;
    if notes_arr.is_empty() {
        return Err("'notes' array cannot be empty.".into());
    }

    let models = session.note_types().map_err(|e| e.to_string())?;
    let default_deck_id = match opt_deck_arg(session, args, "deck")? {
        Some(id) => id,
        None => session
            .col_mut()
            .get_current_deck()
            .map_err(|e| e.to_string())?
            .id
            .0,
    };
    let default_model = match resolve_notetype_arg(&models, args)? {
        Some(m) => m,
        None => default_notetype(&models)?,
    };
    let continue_on_error = opt_bool(args, "continue_on_error", false)?;

    let mut created = Vec::new();
    let mut errors = Vec::new();

    for (index, item) in notes_arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            let msg = format!("Note at index {index} must be a JSON object.");
            if !continue_on_error {
                return Err(msg);
            }
            errors.push(json!({ "index": index, "error": msg }));
            continue;
        };

        let res = (|| -> Result<(i64, usize), String> {
            let deck_id = match obj.get("deck").filter(|v| !v.is_null()) {
                Some(v) => resolve_deck_val(session, v)?,
                None => default_deck_id,
            };
            let model = match obj
                .get("note_type")
                .or_else(|| obj.get("notetype"))
                .filter(|v| !v.is_null())
            {
                Some(v) => resolve_notetype_val(&models, v)?,
                None => default_model.clone(),
            };
            let fields_val = obj
                .get("fields")
                .ok_or_else(|| format!("Note at index {index} is missing 'fields'."))?;
            let tags = opt_tags(obj, "tags")?.unwrap_or_default();
            add_single_note(session, deck_id, &model, fields_val, &tags)
        })();

        match res {
            Ok((note_id, cards_added)) => {
                created.push(json!({
                    "index": index,
                    "note_id": note_id,
                    "cards_added": cards_added,
                }));
            }
            Err(err) => {
                if !continue_on_error {
                    return Err(format!("Batch note {index} failed: {err}"));
                }
                errors.push(json!({ "index": index, "error": err }));
            }
        }
    }

    if !created.is_empty() {
        session.invalidate_study_caches();
    }

    Ok(ToolOk {
        data: json!({
            "created_count": created.len(),
            "error_count": errors.len(),
            "created": created,
            "errors": errors,
        }),
        mutated: !created.is_empty(),
    })
}

fn default_notetype(models: &[NoteTypeChoice]) -> Result<NoteTypeChoice, String> {
    models
        .iter()
        .find(|m| m.name == "Basic")
        .or_else(|| models.first())
        .cloned()
        .ok_or_else(|| "No note types exist in this collection.".to_string())
}

fn add_single_note(
    session: &mut StudySession,
    deck_id: i64,
    model_choice: &NoteTypeChoice,
    fields_val: &Value,
    tags: &str,
) -> Result<(i64, usize), String> {
    let deck = session
        .col_mut()
        .get_deck(DeckId(deck_id))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Deck {deck_id} not found."))?;
    if !matches!(&deck.kind, DeckKind::Normal(_)) {
        return Err(format!("Deck '{}' is not a normal deck.", deck.name));
    }

    let model = session
        .col_mut()
        .get_notetype(NotetypeId(model_choice.id))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Note type '{}' not found.", model_choice.name))?;

    let fields = build_fields_vec(fields_val, model_choice, None)?;
    if !fields.iter().any(|f| !f.trim().is_empty()) {
        return Err("At least one field must be non-empty.".into());
    }

    let mut note = Note::new(&model);
    for (idx, val) in fields.into_iter().enumerate() {
        note.set_field(idx, val).map_err(|e| e.to_string())?;
    }
    let mut seen = HashSet::new();
    note.tags = tags
        .split_whitespace()
        .filter(|t| seen.insert(t.to_ascii_lowercase()))
        .map(str::to_owned)
        .collect();

    let added = session
        .col_mut()
        .add_note(&mut note, deck.id)
        .map_err(|e| e.to_string())?
        .output;
    Ok((note.id.0, added))
}

pub(crate) fn edit_note(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_id = req_i64(args, "note_id")?;
    let draft = session.note_draft(note_id).map_err(|e| e.to_string())?;
    let models = session.note_types().map_err(|e| e.to_string())?;

    let target_model = match resolve_notetype_arg(&models, args)? {
        Some(m) => m,
        None => draft.model.clone(),
    };

    let existing_fields = if target_model.id == draft.model.id {
        Some(draft.fields.as_slice())
    } else {
        None
    };

    let fields = match args.get("fields").filter(|v| !v.is_null()) {
        Some(val) => build_fields_vec(val, &target_model, existing_fields)?,
        None => {
            if target_model.id == draft.model.id {
                draft.fields.clone()
            } else {
                return Err(
                    "'fields' is required when changing a note's note type.".into(),
                );
            }
        }
    };

    let tags = match opt_tags(args, "tags")? {
        Some(t) => t,
        None => draft.tags.clone(),
    };

    let view = session
        .edit_note(note_id, target_model.id, fields, tags)
        .map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "note_id": note_id,
        "summary": view_summary(&view),
    }))
}

pub(crate) fn delete_notes(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_ids = req_i64_array(args, "note_ids")?;
    let view = session.remove_notes(&note_ids).map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "deleted_count": note_ids.len(),
        "summary": view_summary(&view),
    }))
}

pub(crate) fn list_tags(session: &mut StudySession) -> Result<ToolOk, String> {
    let tags = session.all_tags().map_err(|e| e.to_string())?;
    ToolOk::read(json!({ "tags": tags }))
}

pub(crate) fn add_tags(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_ids = req_i64_array(args, "note_ids")?;
    let tags = req_tags(args, "tags")?;
    let view = session
        .add_tags(&note_ids, &tags)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn remove_tags(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_ids = req_i64_array(args, "note_ids")?;
    let tags = req_tags(args, "tags")?;
    let view = session
        .remove_tags(&note_ids, &tags)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn find_and_replace(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let note_ids = req_i64_array(args, "note_ids")?;
    let find = req_str(args, "find")?;
    let replace = req_str(args, "replace")?;
    let field_name = opt_str(args, "field_name")?;
    let view = session
        .find_and_replace(&note_ids, &find, &replace, field_name)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn suspend_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let view = session.suspend_cards(&card_ids).map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn unsuspend_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let view = session
        .unsuspend_cards(&card_ids)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn bury_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let view = session.bury_cards(&card_ids).map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn set_card_deck(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let deck_id = resolve_deck_arg(session, args, "deck")?;
    let view = session
        .set_deck(&card_ids, deck_id)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn set_card_flag(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let flag = opt_u32(args, "flag", 0)?;
    if flag > 7 {
        return Err("Parameter 'flag' must be between 0 and 7.".into());
    }
    let view = session
        .set_user_flag(&card_ids, flag)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn forget_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let restore = opt_bool(args, "restore_original_position", true)?;
    let reset_counts = opt_bool(args, "reset_counts", false)?;
    let view = session
        .forget_cards(&card_ids, restore, reset_counts)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn set_due_date(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let days = req_str(args, "days")?;
    let view = session
        .set_due_date(&card_ids, &days)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn reposition_cards(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let card_ids = req_i64_array(args, "card_ids")?;
    let start = opt_u32(args, "start", 0)?;
    let step = opt_u32(args, "step", 1)?;
    let randomize = opt_bool(args, "randomize", false)?;
    let shift = opt_bool(args, "shift", true)?;
    let view = session
        .reposition_cards(&card_ids, start, step, randomize, shift)
        .map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn import_apkg(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let path = PathBuf::from(req_str(args, "path")?);
    let view = session.import(&path).map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "imported_path": path.display().to_string(),
        "summary": view_summary(&view),
    }))
}

pub(crate) fn export_apkg(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let path = PathBuf::from(req_str(args, "path")?);
    let deck_id = opt_deck_arg(session, args, "deck")?;
    let query = match opt_str(args, "query")? {
        Some(q) => q,
        None => deck_id.map(|id| format!("did:{id}")).unwrap_or_default(),
    };
    let with_scheduling = opt_bool(args, "with_scheduling", false)?;
    let with_media = opt_bool(args, "with_media", true)?;
    let with_deck_configs = opt_bool(args, "with_deck_configs", false)?;
    session
        .export_apkg(&path, &query, with_scheduling, with_media, with_deck_configs)
        .map_err(|e| e.to_string())?;
    ToolOk::read(json!({
        "exported_path": path.display().to_string(),
        "deck_id": deck_id,
        "query": query,
    }))
}

pub(crate) fn add_media_file(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    if let Some(source_path) = opt_str(args, "source_path")? {
        let stored = session
            .add_media_file(&PathBuf::from(source_path))
            .map_err(|e| e.to_string())?;
        return ToolOk::write(json!({ "filename": stored }));
    }

    let filename = req_str(args, "filename")?;
    let data_base64 = req_str(args, "data_base64")?;
    let bytes = decode_base64(&data_base64)?;
    let stored = session
        .add_media_bytes(&filename, &bytes)
        .map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "filename": stored,
        "bytes": bytes.len(),
    }))
}

pub(crate) fn list_unused_media(session: &mut StudySession) -> Result<ToolOk, String> {
    let unused = session.unused_media().map_err(|e| e.to_string())?;
    ToolOk::read(json!({
        "count": unused.len(),
        "files": unused,
    }))
}

pub(crate) fn trash_unused_media(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let files = match opt_str_array(args, "files")? {
        Some(f) => f,
        None => session.unused_media().map_err(|e| e.to_string())?,
    };
    if files.is_empty() {
        return ToolOk::read(json!({ "trashed_count": 0, "files": [] }));
    }
    session.trash_media(&files).map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "trashed_count": files.len(),
        "files": files,
    }))
}
