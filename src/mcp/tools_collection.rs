use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::presentation::Presentation;
use crate::study::{Rating, ReviewCard, StudySession};

use super::helpers::{
    ToolOk, opt_bool, opt_deck_arg, opt_str, opt_u32, opt_u64, req_str, view_summary,
};

pub(crate) fn get_collection_status(session: Option<&mut StudySession>) -> Result<ToolOk, String> {
    let Some(session) = session else {
        return ToolOk::read(json!({ "open": false }));
    };
    let view = session.refresh().map_err(|e| e.to_string())?;
    let total_cards: u32 = view.decks.iter().map(|d| d.total_cards).sum();
    ToolOk::read(json!({
        "open": true,
        "collection_path": session.path().display().to_string(),
        "media_dir": view.media.display().to_string(),
        "deck_count": view.decks.len(),
        "total_cards": total_cards,
        "current_deck_id": view.deck,
        "current_deck_name": view.name,
        "due_counts": {
            "new": view.counts.new,
            "learning": view.counts.learning,
            "review": view.counts.review,
            "total": view.counts.total(),
        },
        "can_undo": view.can_undo,
        "can_redo": view.can_redo,
        "undo_label": view.undo_label,
        "redo_label": view.redo_label,
        "signed_in_sync": session.is_signed_in(),
    }))
}

pub(crate) fn get_stats(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let query = opt_str(args, "query")?.unwrap_or_default();
    let days = opt_u32(args, "days", 30)?;
    let summary = session
        .stats_summary(&query, days)
        .map_err(|e| e.to_string())?;
    let studied_today = session.studied_today().map_err(|e| e.to_string())?;
    ToolOk::read(json!({
        "query": query,
        "days": summary.days,
        "studied_today_text": studied_today,
        "studied_today_cards": summary.studied_today_cards,
        "studied_today_secs": summary.studied_today_secs,
        "card_counts": {
            "new": summary.card_counts_new,
            "learning": summary.card_counts_learning,
            "young": summary.card_counts_young,
            "mature": summary.card_counts_mature,
            "suspended": summary.card_counts_suspended,
            "buried": summary.card_counts_buried,
        },
        "true_retention": {
            "young_passed": summary.true_retention_young_passed,
            "young_failed": summary.true_retention_young_failed,
            "mature_passed": summary.true_retention_mature_passed,
            "mature_failed": summary.true_retention_mature_failed,
        },
        "average_ease": summary.average_ease,
        "average_retrievability": summary.average_retrievability,
    }))
}

pub(crate) fn check_database(session: &mut StudySession) -> Result<ToolOk, String> {
    let problems = session.check_database().map_err(|e| e.to_string())?;
    ToolOk::write(json!({
        "ok": problems.is_empty(),
        "problems": problems,
    }))
}

pub(crate) fn create_backup(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let folder = match opt_str(args, "backup_folder")? {
        Some(p) => PathBuf::from(p),
        None => session
            .path()
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("backups"),
    };
    let force = opt_bool(args, "force", true)?;
    let created = session
        .create_backup(&folder, force)
        .map_err(|e| e.to_string())?;
    ToolOk::read(json!({
        "created": created,
        "backup_folder": folder.display().to_string(),
    }))
}

pub(crate) fn undo(session: &mut StudySession) -> Result<ToolOk, String> {
    let view = session.undo().map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn redo(session: &mut StudySession) -> Result<ToolOk, String> {
    let view = session.redo().map_err(|e| e.to_string())?;
    ToolOk::write(view_summary(&view))
}

pub(crate) fn get_due_card(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let view = if let Some(deck_id) = opt_deck_arg(session, args, "deck")? {
        session.select(deck_id).map_err(|e| e.to_string())?
    } else {
        session.refresh().map_err(|e| e.to_string())?
    };

    let card_json = view.card.as_ref().map(serialize_review_card);
    ToolOk::read(json!({
        "deck_id": view.deck,
        "deck_name": view.name,
        "counts": {
            "new": view.counts.new,
            "learning": view.counts.learning,
            "review": view.counts.review,
            "total": view.counts.total(),
        },
        "card_error": view.card_error,
        "card": card_json,
    }))
}

pub(crate) fn answer_card(
    session: &mut StudySession,
    args: &Map<String, Value>,
) -> Result<ToolOk, String> {
    let rating = parse_rating(args)?;
    let milliseconds = opt_u32(args, "milliseconds", 5000)?;
    let ticket = match opt_u64(args, "ticket")? {
        Some(t) => t,
        None => session
            .pending_ticket()
            .ok_or_else(|| "No due card is currently pending; call get_due_card first.".to_string())?,
    };
    let view = session
        .grade(ticket, rating, milliseconds)
        .map_err(|e| e.to_string())?;
    let next_card = view.card.as_ref().map(serialize_review_card);
    ToolOk::write(json!({
        "graded": true,
        "summary": view_summary(&view),
        "next_card": next_card,
    }))
}

fn parse_rating(args: &Map<String, Value>) -> Result<Rating, String> {
    match args.get("rating") {
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "again" | "1" => Ok(Rating::Again),
            "hard" | "2" => Ok(Rating::Hard),
            "good" | "3" => Ok(Rating::Good),
            "easy" | "4" => Ok(Rating::Easy),
            _ => Err("Parameter 'rating' must be one of: again, hard, good, easy (or 1..4).".into()),
        },
        Some(Value::Number(n)) => match n.as_u64() {
            Some(1) => Ok(Rating::Again),
            Some(2) => Ok(Rating::Hard),
            Some(3) => Ok(Rating::Good),
            Some(4) => Ok(Rating::Easy),
            _ => Err("Numeric 'rating' must be 1 (Again), 2 (Hard), 3 (Good), or 4 (Easy).".into()),
        },
        Some(_) => Err("Parameter 'rating' must be a string or integer 1..4.".into()),
        None => Err("Missing required parameter 'rating'.".into()),
    }
}

fn serialize_review_card(card: &ReviewCard) -> Value {
    let presentation = match &card.presentation {
        Presentation::Native(native) => json!({
            "mode": "native",
            "front": native.front.text,
            "back": native.back.text,
            "repeats_front": native.repeats_front,
            "front_image": native.front.image,
            "back_image": native.back.image,
            "front_sounds": native.front.sounds,
            "back_sounds": native.back.sounds,
        }),
        Presentation::Web(web) => json!({
            "mode": "web",
            "front_html": web.front,
            "back_html": web.back,
            "front_sounds": web.front_sounds,
            "back_sounds": web.back_sounds,
        }),
    };
    json!({
        "ticket": card.ticket,
        "card_id": card.card_id,
        "note_id": card.note_id,
        "deck": card.deck,
        "flag": card.flag,
        "marked": card.marked,
        "intervals": {
            "again": card.intervals[0],
            "hard": card.intervals[1],
            "good": card.intervals[2],
            "easy": card.intervals[3],
        },
        "presentation": presentation,
    })
}

pub(crate) fn read_resource(
    session: &mut StudySession,
    params: &Value,
) -> Result<(String, Value), (i32, String)> {
    let uri = params
        .as_object()
        .and_then(|m| req_str(m, "uri").ok())
        .ok_or_else(|| (-32602, "Missing required parameter 'uri'.".to_string()))?;

    let payload = match uri.as_str() {
        "tempo://collection/summary" => {
            let ok = get_collection_status(Some(session)).map_err(|e| (-32603, e))?;
            ok.data
        }
        "tempo://decks" => {
            let view = session.refresh().map_err(|e| (-32603, e.to_string()))?;
            let decks: Vec<Value> = view
                .decks
                .iter()
                .map(|d| {
                    json!({
                        "id": d.id,
                        "name": d.name,
                        "depth": d.depth,
                        "total_cards": d.total_cards,
                        "new": d.counts.new,
                        "learning": d.counts.learning,
                        "review": d.counts.review,
                    })
                })
                .collect();
            json!({ "decks": decks })
        }
        "tempo://note-types" => {
            let models = session.note_types().map_err(|e| (-32603, e.to_string()))?;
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
            json!({ "note_types": list })
        }
        "tempo://tags" => {
            let tags = session.all_tags().map_err(|e| (-32603, e.to_string()))?;
            json!({ "tags": tags })
        }
        _ => return Err((-32002, format!("Unknown resource URI: {uri}"))),
    };

    Ok((uri, payload))
}
