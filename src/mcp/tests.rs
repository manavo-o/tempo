use serde_json::{Value, json};
use tempfile::TempDir;

use crate::study::StudySession;

use super::{DEFAULT_MCP_PORT, McpOutcome, handle_json_rpc};

fn temp_session() -> (TempDir, StudySession) {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("collection.anki2");
    let session = StudySession::open(&path, true, false).expect("open empty collection");
    (dir, session)
}

fn call_rpc(session: Option<&mut StudySession>, req: Value) -> (McpOutcome, Value) {
    let outcome = handle_json_rpc(session, &req.to_string());
    let parsed: Value = outcome
        .response_json
        .as_deref()
        .map(|s| serde_json::from_str(s).expect("valid json response"))
        .unwrap_or(Value::Null);
    (outcome, parsed)
}

fn call_tool(session: Option<&mut StudySession>, name: &str, args: Value) -> (bool, bool, Value) {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": args
        }
    });
    let (outcome, resp) = call_rpc(session, req);
    let result = resp.get("result").expect("tool result");
    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let text = result["content"][0]["text"]
        .as_str()
        .expect("text content");
    let payload = if is_error {
        Value::String(text.to_string())
    } else {
        serde_json::from_str(text).expect("tool json payload")
    };
    (outcome.mutated, is_error, payload)
}

#[test]
fn protocol_handshake_and_ping() {
    assert_eq!(DEFAULT_MCP_PORT, 17325);

    let (outcome, resp) = call_rpc(
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        }),
    );
    assert!(!outcome.mutated);
    assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(resp["result"]["serverInfo"]["name"], "tempo-anki");

    // Notification returns None
    let notif = handle_json_rpc(
        None,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string(),
    );
    assert!(notif.response_json.is_none());
    assert!(!notif.mutated);

    // Ping
    let (ping_out, ping_resp) = call_rpc(
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "ping"
        }),
    );
    assert!(!ping_out.mutated);
    assert!(ping_resp["result"].is_object());
}

#[test]
fn tools_list_contains_all_core_tools() {
    let (outcome, resp) = call_rpc(
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list"
        }),
    );
    assert!(!outcome.mutated);
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(|n| n.as_str()))
        .collect();

    for expected in [
        "get_collection_status",
        "get_stats",
        "check_database",
        "create_backup",
        "undo",
        "redo",
        "list_decks",
        "create_deck",
        "rename_deck",
        "delete_deck",
        "get_deck_description",
        "set_deck_description",
        "list_presets",
        "get_deck_config",
        "update_deck_config",
        "assign_preset",
        "list_note_types",
        "get_note_type",
        "create_note_type",
        "search_cards",
        "get_note",
        "get_card",
        "create_note",
        "create_notes",
        "edit_note",
        "delete_notes",
        "list_tags",
        "add_tags",
        "remove_tags",
        "find_and_replace",
        "suspend_cards",
        "unsuspend_cards",
        "bury_cards",
        "set_card_deck",
        "set_card_flag",
        "forget_cards",
        "set_due_date",
        "reposition_cards",
        "import_apkg",
        "export_apkg",
        "add_media_file",
        "list_unused_media",
        "trash_unused_media",
        "get_due_card",
        "answer_card",
    ] {
        assert!(names.contains(&expected), "Missing tool: {expected}");
    }
}

#[test]
fn error_handling_for_invalid_rpc_and_missing_session() {
    let bad_json = handle_json_rpc(None, "{not json");
    let resp: Value = serde_json::from_str(bad_json.response_json.as_deref().unwrap()).unwrap();
    assert_eq!(resp["error"]["code"], -32700);

    let (_, unknown_method) = call_rpc(
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "nope/method" }),
    );
    assert_eq!(unknown_method["error"]["code"], -32601);

    let (_, unknown_tool) = call_rpc(
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "nonexistent_tool", "arguments": {} }
        }),
    );
    assert_eq!(unknown_tool["error"]["code"], -32602);

    // get_collection_status works when session is None
    let (mutated, is_err, status) = call_tool(None, "get_collection_status", json!({}));
    assert!(!mutated);
    assert!(!is_err);
    assert_eq!(status["open"], false);

    // Other tools return isError: true when session is None
    let (mutated, is_err, err_msg) = call_tool(None, "list_decks", json!({}));
    assert!(!mutated);
    assert!(is_err);
    assert!(err_msg.as_str().unwrap().contains("No collection"));
}

#[test]
fn deck_management_and_descriptions() {
    let (_dir, mut session) = temp_session();

    let (mutated, is_err, created) =
        call_tool(Some(&mut session), "create_deck", json!({ "name": "Japanese::Vocab" }));
    assert!(mutated && !is_err);
    let deck_id = created["deck_id"].as_i64().expect("deck_id");

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "set_deck_description",
        json!({ "deck": deck_id, "description": "Core vocabulary" }),
    );
    assert!(mutated && !is_err);

    let (mutated, is_err, desc) = call_tool(
        Some(&mut session),
        "get_deck_description",
        json!({ "deck": "Japanese::Vocab" }),
    );
    assert!(!mutated && !is_err);
    assert_eq!(desc["description"], "Core vocabulary");

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "rename_deck",
        json!({ "deck": deck_id, "new_name": "Japanese::Core" }),
    );
    assert!(mutated && !is_err);

    let (_, is_err, decks) = call_tool(Some(&mut session), "list_decks", json!({}));
    assert!(!is_err);
    let names: Vec<&str> = decks["decks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["name"].as_str())
        .collect();
    assert!(names.contains(&"Core"));

    let (mutated, is_err, _) =
        call_tool(Some(&mut session), "delete_deck", json!({ "deck": deck_id }));
    assert!(mutated && !is_err);
}

#[test]
fn batch_notes_search_edit_tags_and_cards() {
    let (_dir, mut session) = temp_session();

    let (_, is_err, _) = call_tool(
        Some(&mut session),
        "create_deck",
        json!({ "name": "Biology" }),
    );
    assert!(!is_err);

    let (mutated, is_err, batch) = call_tool(
        Some(&mut session),
        "create_notes",
        json!({
            "deck": "Biology",
            "note_type": "Basic",
            "notes": [
                {
                    "fields": { "Front": "Powerhouse of the cell?", "Back": "Mitochondria" },
                    "tags": ["cell", "organelle"]
                },
                {
                    "fields": { "Front": "Site of photosynthesis?", "Back": "Chloroplast" },
                    "tags": "plant cell"
                }
            ]
        }),
    );
    assert!(mutated && !is_err);
    assert_eq!(batch["created_count"], 2);
    let note1_id = batch["created"][0]["note_id"].as_i64().unwrap();
    let note2_id = batch["created"][1]["note_id"].as_i64().unwrap();

    // Search
    let (mutated, is_err, search) = call_tool(
        Some(&mut session),
        "search_cards",
        json!({ "query": "deck:Biology tag:cell", "mode": "cards" }),
    );
    assert!(!mutated && !is_err);
    assert_eq!(search["total"], 2);
    let card1_id = search["results"][0]["id"].as_i64().unwrap();

    // Get note & edit note (partial field update preserves other fields and tags)
    let (_, is_err, note1) = call_tool(
        Some(&mut session),
        "get_note",
        json!({ "note_id": note1_id }),
    );
    assert!(!is_err);
    assert_eq!(note1["fields"]["Back"], "Mitochondria");

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "edit_note",
        json!({
            "note_id": note1_id,
            "fields": { "Back": "Mitochondrion" }
        }),
    );
    assert!(mutated && !is_err);

    let (_, is_err, note1_after) = call_tool(
        Some(&mut session),
        "get_note",
        json!({ "note_id": note1_id }),
    );
    assert!(!is_err);
    assert_eq!(note1_after["fields"]["Front"], "Powerhouse of the cell?");
    assert_eq!(note1_after["fields"]["Back"], "Mitochondrion");

    // Tags
    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "add_tags",
        json!({ "note_ids": [note1_id, note2_id], "tags": ["exam"] }),
    );
    assert!(mutated && !is_err);

    let (_, is_err, tags) = call_tool(Some(&mut session), "list_tags", json!({}));
    assert!(!is_err);
    let tag_list: Vec<&str> = tags["tags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(tag_list.contains(&"exam"));

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "remove_tags",
        json!({ "note_ids": [note2_id], "tags": "plant" }),
    );
    assert!(mutated && !is_err);

    // Card flags & suspend/unsuspend
    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "set_card_flag",
        json!({ "card_ids": [card1_id], "flag": 1 }),
    );
    assert!(mutated && !is_err);

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "suspend_cards",
        json!({ "card_ids": [card1_id] }),
    );
    assert!(mutated && !is_err);

    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "unsuspend_cards",
        json!({ "card_ids": [card1_id] }),
    );
    assert!(mutated && !is_err);

    // Get card info
    let (_, is_err, card_info) = call_tool(
        Some(&mut session),
        "get_card",
        json!({ "card_id": card1_id }),
    );
    assert!(!is_err);
    assert_eq!(card_info["deck"], "Biology");

    // Delete note
    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "delete_notes",
        json!({ "note_ids": [note2_id] }),
    );
    assert!(mutated && !is_err);
}

#[test]
fn notetypes_media_study_and_resources() {
    let (_dir, mut session) = temp_session();

    // Create custom note type
    let (mutated, is_err, nt) = call_tool(
        Some(&mut session),
        "create_note_type",
        json!({
            "name": "VocabCustom",
            "fields": ["Word", "Meaning", "Example"]
        }),
    );
    assert!(mutated && !is_err);
    assert_eq!(nt["name"], "VocabCustom");

    let (_, is_err, nt_info) = call_tool(
        Some(&mut session),
        "get_note_type",
        json!({ "note_type": "VocabCustom" }),
    );
    assert!(!is_err);
    assert_eq!(nt_info["is_cloze"], false);
    assert_eq!(nt_info["fields"].as_array().unwrap().len(), 3);

    // Add note and study it
    let (mutated, is_err, _) = call_tool(
        Some(&mut session),
        "create_note",
        json!({
            "note_type": "VocabCustom",
            "fields": { "Word": "neko", "Meaning": "cat", "Example": "neko ga suki" }
        }),
    );
    assert!(mutated && !is_err);

    let (mutated, is_err, due) = call_tool(Some(&mut session), "get_due_card", json!({}));
    assert!(!mutated && !is_err);
    assert!(due["card"].is_object());
    let ticket = due["card"]["ticket"].as_u64().unwrap();

    let (mutated, is_err, graded) = call_tool(
        Some(&mut session),
        "answer_card",
        json!({ "ticket": ticket, "rating": "good", "milliseconds": 2500 }),
    );
    assert!(mutated && !is_err);
    assert_eq!(graded["graded"], true);

    // Undo & redo
    let (mutated, is_err, _) = call_tool(Some(&mut session), "undo", json!({}));
    assert!(mutated && !is_err);
    let (mutated, is_err, _) = call_tool(Some(&mut session), "redo", json!({}));
    assert!(mutated && !is_err);

    // Media via base64
    // "hello" in base64 = "aGVsbG8="
    let (mutated, is_err, media) = call_tool(
        Some(&mut session),
        "add_media_file",
        json!({ "filename": "test.txt", "data_base64": "aGVsbG8=" }),
    );
    assert!(mutated && !is_err);
    assert_eq!(media["filename"], "test.txt");

    let (_, is_err, unused) = call_tool(Some(&mut session), "list_unused_media", json!({}));
    assert!(!is_err);
    assert_eq!(unused["count"], 1);

    let (mutated, is_err, trashed) =
        call_tool(Some(&mut session), "trash_unused_media", json!({}));
    assert!(mutated && !is_err);
    assert_eq!(trashed["trashed_count"], 1);

    // Resources
    let (_, res_list) = call_rpc(
        Some(&mut session),
        json!({ "jsonrpc": "2.0", "id": 10, "method": "resources/list" }),
    );
    assert_eq!(res_list["result"]["resources"].as_array().unwrap().len(), 4);

    for uri in [
        "tempo://collection/summary",
        "tempo://decks",
        "tempo://note-types",
        "tempo://tags",
    ] {
        let (_, res_read) = call_rpc(
            Some(&mut session),
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "resources/read",
                "params": { "uri": uri }
            }),
        );
        assert_eq!(res_read["result"]["contents"][0]["uri"], uri);
    }
}
