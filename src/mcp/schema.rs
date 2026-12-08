use serde_json::{Value, json};

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
        }
    })
}

fn deck_prop(desc: &str) -> Value {
    json!({
        "type": ["integer", "string"],
        "description": desc
    })
}

fn notetype_prop(desc: &str) -> Value {
    json!({
        "type": ["integer", "string"],
        "description": desc
    })
}

fn tags_prop() -> Value {
    json!({
        "type": ["string", "array"],
        "items": { "type": "string" },
        "description": "Tags as a space-separated string or array of tag strings"
    })
}

fn int_array_prop(desc: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "integer" },
        "description": desc
    })
}

pub(crate) fn tools_list() -> Value {
    json!({
        "tools": [
            // Collection & Maintenance
            tool("get_collection_status", "Get current Anki collection status, open path, deck/card counts, due counts, and undo/redo availability.", json!({}), &[]),
            tool("get_stats", "Get study statistics summary (studied today, card maturity counts, retention, average ease/retrievability).", json!({
                "query": { "type": "string", "description": "Optional Anki search query to scope stats (e.g. 'deck:Japanese')" },
                "days": { "type": "integer", "description": "Number of days for history window (default 30)" }
            }), &[]),
            tool("check_database", "Run Anki's database integrity check and return any problems found.", json!({}), &[]),
            tool("create_backup", "Create an Anki collection backup (.colpkg).", json!({
                "backup_folder": { "type": "string", "description": "Optional backup directory path (defaults to <collection_dir>/backups)" },
                "force": { "type": "boolean", "description": "Force creating a backup even if one was created recently (default true)" }
            }), &[]),
            tool("undo", "Undo the last Anki operation.", json!({}), &[]),
            tool("redo", "Redo the last undone Anki operation.", json!({}), &[]),

            // Decks & Presets
            tool("list_decks", "List all decks with IDs, names, nesting depth, total cards, and due counts.", json!({}), &[]),
            tool("create_deck", "Create a new normal deck (supports 'Parent::Child' hierarchy).", json!({
                "name": { "type": "string", "description": "Deck name" }
            }), &["name"]),
            tool("rename_deck", "Rename an existing deck.", json!({
                "deck": deck_prop("Deck ID or current name"),
                "new_name": { "type": "string", "description": "New deck name" }
            }), &["deck", "new_name"]),
            tool("delete_deck", "Delete a deck and its cards.", json!({
                "deck": deck_prop("Deck ID or name")
            }), &["deck"]),
            tool("get_deck_description", "Get a deck's description.", json!({
                "deck": deck_prop("Deck ID or name")
            }), &["deck"]),
            tool("set_deck_description", "Set a deck's description.", json!({
                "deck": deck_prop("Deck ID or name"),
                "description": { "type": "string", "description": "New deck description (HTML or plain text)" }
            }), &["deck", "description"]),
            tool("list_presets", "List all deck option presets.", json!({}), &[]),
            tool("get_deck_config", "Get the deck options/preset configuration for a deck.", json!({
                "deck": deck_prop("Deck ID or name")
            }), &["deck"]),
            tool("update_deck_config", "Update deck options (daily limits, FSRS, steps, burying, max interval, etc.).", json!({
                "deck": deck_prop("Deck ID or name"),
                "new_per_day": { "type": "integer" },
                "reviews_per_day": { "type": "integer" },
                "fsrs_enabled": { "type": "boolean" },
                "fsrs_reschedule": { "type": "boolean" },
                "desired_retention": { "type": "number" },
                "learn_steps": { "type": "array", "items": { "type": "number" } },
                "relearn_steps": { "type": "array", "items": { "type": "number" } },
                "bury_new": { "type": "boolean" },
                "bury_reviews": { "type": "boolean" },
                "bury_interday": { "type": "boolean" },
                "max_interval": { "type": "integer" },
                "starting_ease": { "type": "number" },
                "leech_threshold": { "type": "integer" },
                "timer_limit": { "type": "integer" },
                "show_timer": { "type": "boolean" }
            }), &["deck"]),
            tool("assign_preset", "Assign an existing deck option preset to a deck.", json!({
                "deck": deck_prop("Deck ID or name"),
                "preset_id": { "type": "integer", "description": "Preset ID from list_presets" }
            }), &["deck", "preset_id"]),

            // Note Types
            tool("list_note_types", "List all note types (models) with IDs, names, and field names.", json!({}), &[]),
            tool("get_note_type", "Get full details of a note type including fields, cloze/image-occlusion flags, CSS, and card templates.", json!({
                "note_type": notetype_prop("Note type ID or name")
            }), &["note_type"]),
            tool("create_note_type", "Create a new note type (model) with custom fields and optional card templates.", json!({
                "name": { "type": "string", "description": "Name of the new note type" },
                "fields": { "type": "array", "items": { "type": "string" }, "description": "Ordered list of field names" },
                "is_cloze": { "type": "boolean", "description": "Whether this is a cloze note type (default false)" },
                "css": { "type": "string", "description": "Optional CSS styling" },
                "templates": {
                    "type": "array",
                    "description": "Optional card templates (defaults to Card 1 or Cloze template)",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "qfmt": { "type": "string" },
                            "afmt": { "type": "string" }
                        },
                        "required": ["qfmt", "afmt"]
                    }
                }
            }), &["name", "fields"]),

            // Notes & Cards
            tool("search_cards", "Search cards or notes using Anki search syntax (e.g. 'deck:Default tag:vocab is:due').", json!({
                "query": { "type": "string", "description": "Anki search query (empty string matches all)" },
                "mode": { "type": "string", "enum": ["cards", "notes"], "description": "Return cards or notes (default 'cards')" },
                "limit": { "type": "integer", "description": "Max results to return (1..200, default 50)" },
                "offset": { "type": "integer", "description": "Pagination offset (default 0)" }
            }), &[]),
            tool("get_note", "Get a note by ID with its note type, named field values, tags, and card IDs.", json!({
                "note_id": { "type": "integer", "description": "Note ID" }
            }), &["note_id"]),
            tool("get_card", "Get detailed scheduling info, FSRS memory state, and review log for a card.", json!({
                "card_id": { "type": "integer", "description": "Card ID" }
            }), &["card_id"]),
            tool("create_note", "Create a single note in a deck using field name->value map or ordered field array.", json!({
                "deck": deck_prop("Target deck ID or name (defaults to current deck)"),
                "note_type": notetype_prop("Note type ID or name (defaults to 'Basic')"),
                "fields": {
                    "type": ["object", "array"],
                    "description": "Object mapping field names to values (e.g. {\"Front\": \"Q\", \"Back\": \"A\"}) or ordered array"
                },
                "tags": tags_prop()
            }), &["fields"]),
            tool("create_notes", "Batch create multiple notes in one call. Supports top-level default deck/note_type and per-note overrides.", json!({
                "deck": deck_prop("Default deck ID or name for all notes (defaults to current deck)"),
                "note_type": notetype_prop("Default note type ID or name (defaults to 'Basic')"),
                "continue_on_error": { "type": "boolean", "description": "Continue creating remaining notes if one fails (default false)" },
                "notes": {
                    "type": "array",
                    "description": "List of notes to create",
                    "items": {
                        "type": "object",
                        "properties": {
                            "deck": deck_prop("Optional per-note deck override"),
                            "note_type": notetype_prop("Optional per-note note_type override"),
                            "fields": { "type": ["object", "array"] },
                            "tags": tags_prop()
                        },
                        "required": ["fields"]
                    }
                }
            }), &["notes"]),
            tool("edit_note", "Edit an existing note's fields (partial field map or full array), tags, or note type.", json!({
                "note_id": { "type": "integer", "description": "Note ID to edit" },
                "note_type": notetype_prop("Optional new note type ID or name"),
                "fields": { "type": ["object", "array"], "description": "Fields to update (object merges with existing fields)" },
                "tags": tags_prop()
            }), &["note_id"]),
            tool("delete_notes", "Delete one or more notes (and all their cards) by note IDs.", json!({
                "note_ids": int_array_prop("Note IDs to delete")
            }), &["note_ids"]),
            tool("list_tags", "List all tags used in the collection.", json!({}), &[]),
            tool("add_tags", "Add tags to one or more notes.", json!({
                "note_ids": int_array_prop("Target note IDs"),
                "tags": tags_prop()
            }), &["note_ids", "tags"]),
            tool("remove_tags", "Remove tags from one or more notes.", json!({
                "note_ids": int_array_prop("Target note IDs"),
                "tags": tags_prop()
            }), &["note_ids", "tags"]),
            tool("find_and_replace", "Find and replace text across specified notes (optionally scoped to one field).", json!({
                "note_ids": int_array_prop("Target note IDs"),
                "find": { "type": "string" },
                "replace": { "type": "string" },
                "regex": { "type": "boolean", "description": "Treat 'find' as regex (default false)" },
                "match_case": { "type": "boolean", "description": "Case-sensitive match (default false)" },
                "field_name": { "type": "string", "description": "Optional field name to restrict replacement to" }
            }), &["note_ids", "find", "replace"]),
            tool("suspend_cards", "Suspend one or more cards.", json!({
                "card_ids": int_array_prop("Card IDs to suspend")
            }), &["card_ids"]),
            tool("unsuspend_cards", "Unsuspend one or more cards.", json!({
                "card_ids": int_array_prop("Card IDs to unsuspend")
            }), &["card_ids"]),
            tool("bury_cards", "Bury one or more cards until the next day.", json!({
                "card_ids": int_array_prop("Card IDs to bury")
            }), &["card_ids"]),
            tool("set_card_deck", "Move one or more cards to a different deck.", json!({
                "card_ids": int_array_prop("Card IDs to move"),
                "deck": deck_prop("Destination deck ID or name")
            }), &["card_ids", "deck"]),
            tool("set_card_flag", "Set a colored flag on cards (0=none, 1=red, 2=orange, 3=green, 4=blue, 5=pink, 6=turquoise, 7=purple).", json!({
                "card_ids": int_array_prop("Card IDs"),
                "flag": { "type": "integer", "minimum": 0, "maximum": 7 }
            }), &["card_ids", "flag"]),
            tool("forget_cards", "Reset cards back to New state.", json!({
                "card_ids": int_array_prop("Card IDs to reset"),
                "restore_original_position": { "type": "boolean", "description": "Restore original new-card queue position (default true)" }
            }), &["card_ids"]),
            tool("set_due_date", "Set card due dates (e.g. '0' for today, '3' for 3 days, '1-5' for range, '7!' to also set interval).", json!({
                "card_ids": int_array_prop("Card IDs"),
                "days": { "type": "string", "description": "Anki due date spec (e.g. '0', '3', '1-5', '7!')" }
            }), &["card_ids", "days"]),
            tool("reposition_cards", "Reposition new cards in the new-card queue.", json!({
                "card_ids": int_array_prop("Card IDs"),
                "start": { "type": "integer", "description": "Starting position (default 0)" },
                "step": { "type": "integer", "description": "Step between cards (default 1)" },
                "randomize": { "type": "boolean", "description": "Randomize order (default false)" },
                "shift": { "type": "boolean", "description": "Shift existing cards (default true)" }
            }), &["card_ids"]),

            // Import / Export / Media
            tool("import_apkg", "Import an .apkg package file into the collection.", json!({
                "path": { "type": "string", "description": "Filesystem path to .apkg file" }
            }), &["path"]),
            tool("export_apkg", "Export the collection or a single deck to an .apkg file.", json!({
                "path": { "type": "string", "description": "Output .apkg file path" },
                "deck": deck_prop("Optional deck ID or name to export only that deck"),
                "with_scheduling": { "type": "boolean", "description": "Include scheduling info (default false)" },
                "with_media": { "type": "boolean", "description": "Include media files (default true)" },
                "legacy": { "type": "boolean", "description": "Use legacy .apkg format (default false)" }
            }), &["path"]),
            tool("add_media_file", "Add a media file to the collection from a local path or base64-encoded bytes.", json!({
                "source_path": { "type": "string", "description": "Local file path to copy into Anki media folder" },
                "filename": { "type": "string", "description": "Target filename when using data_base64" },
                "data_base64": { "type": "string", "description": "Base64-encoded file contents" }
            }), &[]),
            tool("list_unused_media", "List media files in the collection media folder that are not referenced by any note.", json!({}), &[]),
            tool("trash_unused_media", "Move unused media files to Anki's media trash.", json!({
                "files": { "type": "array", "items": { "type": "string" }, "description": "Optional list of filenames (defaults to all unused media)" }
            }), &[]),

            // Study
            tool("get_due_card", "Get the next due card for study (optionally selecting a deck first), along with its ticket and scheduling intervals.", json!({
                "deck": deck_prop("Optional deck ID or name to select before fetching")
            }), &[]),
            tool("answer_card", "Grade the current due card (Again/Hard/Good/Easy) and return the next due card.", json!({
                "rating": { "type": ["string", "integer"], "description": "'again'|'hard'|'good'|'easy' or 1..4" },
                "ticket": { "type": "integer", "description": "Optional ticket from get_due_card (defaults to current pending card)" },
                "milliseconds": { "type": "integer", "description": "Time taken in ms (default 5000)" }
            }), &["rating"]),
        ]
    })
}
