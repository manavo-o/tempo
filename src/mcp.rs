//! Built-in Model Context Protocol (MCP, JSON-RPC 2.0) server logic for Tempo.

mod helpers;
mod schema;
mod tools_collection;
mod tools_decks;
mod tools_notes;

#[cfg(test)]
mod tests;

use serde_json::{Value, json};

use crate::study::StudySession;

use helpers::{ToolOk, args_map, req_str};

pub const DEFAULT_MCP_PORT: u16 = 17325;

#[derive(Debug, Clone)]
pub struct McpOutcome {
    pub response_json: Option<String>,
    pub mutated: bool,
}

pub fn handle_json_rpc(session: Option<&mut StudySession>, raw_json: &str) -> McpOutcome {
    let parsed: Value = match serde_json::from_str(raw_json) {
        Ok(v) => v,
        Err(err) => {
            return McpOutcome {
                response_json: Some(error_json(
                    Value::Null,
                    -32700,
                    &format!("Parse error: {err}"),
                )),
                mutated: false,
            };
        }
    };

    let Some(obj) = parsed.as_object() else {
        return McpOutcome {
            response_json: Some(error_json(Value::Null, -32600, "Invalid Request")),
            mutated: false,
        };
    };

    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if obj.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
        return McpOutcome {
            response_json: if has_id {
                Some(error_json(id, -32600, "Invalid Request: jsonrpc must be '2.0'"))
            } else {
                None
            },
            mutated: false,
        };
    }

    let Some(method) = obj.get("method").and_then(|v| v.as_str()) else {
        return McpOutcome {
            response_json: if has_id {
                Some(error_json(id, -32600, "Invalid Request: missing method"))
            } else {
                None
            },
            mutated: false,
        };
    };

    let params = obj
        .get("params")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));

    if !has_id {
        // JSON-RPC notification: no response should be emitted.
        let _ = dispatch_method(session, method, &params);
        return McpOutcome {
            response_json: None,
            mutated: false,
        };
    }

    let (response, mutated) = match dispatch_method(session, method, &params) {
        Ok((result, mutated)) => (result_json(id, result), mutated),
        Err((code, msg)) => (error_json(id, code, &msg), false),
    };

    McpOutcome {
        response_json: Some(response),
        mutated,
    }
}

fn dispatch_method(
    session: Option<&mut StudySession>,
    method: &str,
    params: &Value,
) -> Result<(Value, bool), (i32, String)> {
    match method {
        "initialize" => Ok((initialize_result(params), false)),
        "notifications/initialized" | "notifications/cancelled" => Ok((json!({}), false)),
        "ping" => Ok((json!({}), false)),
        "tools/list" => Ok((schema::tools_list(), false)),
        "tools/call" => dispatch_tool_call(session, params),
        "resources/list" => Ok((resources_list(), false)),
        "resources/read" => {
            let Some(session) = session else {
                return Err((-32002, "No collection is currently open.".into()));
            };
            let (uri, payload) = tools_collection::read_resource(session, params)?;
            let text = serde_json::to_string_pretty(&payload).map_err(|e| (-32603, e.to_string()))?;
            Ok((
                json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": text,
                    }]
                }),
                false,
            ))
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    }
}

fn initialize_result(params: &Value) -> Value {
    let client_version = params
        .get("protocolVersion")
        .and_then(|v| v.as_str())
        .unwrap_or("2024-11-05");
    let protocol_version = match client_version {
        "2025-03-26" | "2024-11-05" => client_version,
        _ => "2024-11-05",
    };

    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "subscribe": false, "listChanged": false }
        },
        "serverInfo": {
            "name": "tempo-anki",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Tempo built-in Anki MCP server. Use list_decks and list_note_types to inspect decks/fields, create_notes for batch note creation, search_cards with Anki search syntax, and get_due_card/answer_card for study."
    })
}

fn resources_list() -> Value {
    json!({
        "resources": [
            {
                "uri": "tempo://collection/summary",
                "name": "Collection Summary",
                "description": "Current collection path, deck/card counts, due counts, and undo state.",
                "mimeType": "application/json"
            },
            {
                "uri": "tempo://decks",
                "name": "Decks",
                "description": "All decks with IDs, names, total cards, and due counts.",
                "mimeType": "application/json"
            },
            {
                "uri": "tempo://note-types",
                "name": "Note Types",
                "description": "All note types (models) with IDs, names, and field names.",
                "mimeType": "application/json"
            },
            {
                "uri": "tempo://tags",
                "name": "Tags",
                "description": "All tags present in the collection.",
                "mimeType": "application/json"
            }
        ]
    })
}

fn dispatch_tool_call(
    session: Option<&mut StudySession>,
    params: &Value,
) -> Result<(Value, bool), (i32, String)> {
    let Some(params_obj) = params.as_object() else {
        return Err((-32602, "Invalid params: expected object.".into()));
    };
    let name = req_str(params_obj, "name").map_err(|e| (-32602, e))?;
    let args = args_map(params).map_err(|e| (-32602, e))?;

    if name == "get_collection_status" {
        return wrap_tool_result(tools_collection::get_collection_status(session));
    }

    if !is_known_tool(&name) {
        return Err((-32602, format!("Unknown tool: {name}")));
    }

    let Some(session) = session else {
        return wrap_tool_result(Err("No collection is currently open.".into()));
    };

    let outcome = match name.as_str() {
        // Collection & Maintenance
        "get_stats" => tools_collection::get_stats(session, &args),
        "check_database" => tools_collection::check_database(session),
        "create_backup" => tools_collection::create_backup(session, &args),
        "undo" => tools_collection::undo(session),
        "redo" => tools_collection::redo(session),

        // Decks & Presets
        "list_decks" => tools_decks::list_decks(session),
        "create_deck" => tools_decks::create_deck(session, &args),
        "rename_deck" => tools_decks::rename_deck(session, &args),
        "delete_deck" => tools_decks::delete_deck(session, &args),
        "get_deck_description" => tools_decks::get_deck_description(session, &args),
        "set_deck_description" => tools_decks::set_deck_description(session, &args),
        "list_presets" => tools_decks::list_presets(session),
        "get_deck_config" => tools_decks::get_deck_config(session, &args),
        "update_deck_config" => tools_decks::update_deck_config(session, &args),
        "assign_preset" => tools_decks::assign_preset(session, &args),

        // Note Types
        "list_note_types" => tools_decks::list_note_types(session),
        "get_note_type" => tools_decks::get_note_type(session, &args),
        "create_note_type" => tools_decks::create_note_type(session, &args),

        // Notes & Cards
        "search_cards" => tools_notes::search_cards(session, &args),
        "get_note" => tools_notes::get_note(session, &args),
        "get_card" => tools_notes::get_card(session, &args),
        "create_note" => tools_notes::create_note(session, &args),
        "create_notes" => tools_notes::create_notes(session, &args),
        "edit_note" => tools_notes::edit_note(session, &args),
        "delete_notes" => tools_notes::delete_notes(session, &args),
        "list_tags" => tools_notes::list_tags(session),
        "add_tags" => tools_notes::add_tags(session, &args),
        "remove_tags" => tools_notes::remove_tags(session, &args),
        "find_and_replace" => tools_notes::find_and_replace(session, &args),
        "suspend_cards" => tools_notes::suspend_cards(session, &args),
        "unsuspend_cards" => tools_notes::unsuspend_cards(session, &args),
        "bury_cards" => tools_notes::bury_cards(session, &args),
        "set_card_deck" => tools_notes::set_card_deck(session, &args),
        "set_card_flag" => tools_notes::set_card_flag(session, &args),
        "forget_cards" => tools_notes::forget_cards(session, &args),
        "set_due_date" => tools_notes::set_due_date(session, &args),
        "reposition_cards" => tools_notes::reposition_cards(session, &args),

        // Import / Export / Media
        "import_apkg" => tools_notes::import_apkg(session, &args),
        "export_apkg" => tools_notes::export_apkg(session, &args),
        "add_media_file" => tools_notes::add_media_file(session, &args),
        "list_unused_media" => tools_notes::list_unused_media(session),
        "trash_unused_media" => tools_notes::trash_unused_media(session, &args),

        // Study
        "get_due_card" => tools_collection::get_due_card(session, &args),
        "answer_card" => tools_collection::answer_card(session, &args),

        _ => return Err((-32602, format!("Unknown tool: {name}"))),
    };

    wrap_tool_result(outcome)
}

fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "get_collection_status"
            | "get_stats"
            | "check_database"
            | "create_backup"
            | "undo"
            | "redo"
            | "list_decks"
            | "create_deck"
            | "rename_deck"
            | "delete_deck"
            | "get_deck_description"
            | "set_deck_description"
            | "list_presets"
            | "get_deck_config"
            | "update_deck_config"
            | "assign_preset"
            | "list_note_types"
            | "get_note_type"
            | "create_note_type"
            | "search_cards"
            | "get_note"
            | "get_card"
            | "create_note"
            | "create_notes"
            | "edit_note"
            | "delete_notes"
            | "list_tags"
            | "add_tags"
            | "remove_tags"
            | "find_and_replace"
            | "suspend_cards"
            | "unsuspend_cards"
            | "bury_cards"
            | "set_card_deck"
            | "set_card_flag"
            | "forget_cards"
            | "set_due_date"
            | "reposition_cards"
            | "import_apkg"
            | "export_apkg"
            | "add_media_file"
            | "list_unused_media"
            | "trash_unused_media"
            | "get_due_card"
            | "answer_card"
    )
}

fn wrap_tool_result(res: Result<ToolOk, String>) -> Result<(Value, bool), (i32, String)> {
    match res {
        Ok(ok) => {
            let text = serde_json::to_string_pretty(&ok.data)
                .map_err(|e| (-32603, e.to_string()))?;
            Ok((
                json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                }),
                ok.mutated,
            ))
        }
        Err(err) => Ok((
            json!({
                "content": [{ "type": "text", "text": err }],
                "isError": true
            }),
            false,
        )),
    }
}

fn result_json(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
    .to_string()
}

fn error_json(id: Value, code: i32, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
    .to_string()
}
