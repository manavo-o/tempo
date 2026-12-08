# Tempo 0.2

Tempo is a Rust and GPUI rebuild of Anki’s desktop study workflow for Apple silicon Macs. It links the pinned Anki Rust library in-process for collections, imports, note editing, search, scheduling, statistics, and sync.

## Open and study

Extract the macOS ZIP and open **Tempo.app**. The bundle carries an ad hoc signature for local use. Choose **Try Sample Decks**, **Import File** for an Anki .apkg, or **Open Collection** for an existing .anki2 database. A .colpkg backup restores into a separate collection. Close the collection in Anki before opening the same writable database in Tempo and keep its media folder beside it.

The top toolbar follows Anki’s **Decks**, **Add**, **Browse**, **Stats**, and **Sync** navigation. Click a deck to open its overview, then **Study Now**. **Browse** supports Anki search, card and note modes, and editing a note’s fields and tags. **Stats** shows today’s activity and the next 30 days of scheduled reviews. **Sync** uses Anki’s normal AnkiWeb and media sync after sign-in. Live AnkiWeb sync was not exercised during release verification. Resolve one-way sync conflicts in Anki Desktop.

Tempo’s library and sample library live under `~/Library/Application Support/Tempo` by default. Set `TEMPO_DATA_DIR` before launch to use another folder.

| Shortcut | Action |
| --- | --- |
| A or B on Decks | Add or Browse |
| S on Decks or during review | Open the study overview |
| Space or Return | Start studying or reveal the answer |
| Space, Return, or 3 on the answer | Submit Good |
| 1, 2, or 4 | Submit Again, Hard, or Easy |
| Command-Z during review | Undo the latest review |
| Command-comma | Open Preferences |

Use the onscreen review controls when a card’s embedded WebView has keyboard focus.

## Themes

Choose **Light**, **Dark**, or **High contrast** under **Preferences**. Tempo remembers the choice. **Custom** reads `theme.json` from Tempo’s data folder. Use any built-in theme as a base and override individual colors with six-digit hexadecimal values. Start with the included [theme example](assets/themes/field-notes.json).

The interface uses Anki’s central deck table, New/Learn/Due count colors, study overview, and neutral surfaces. The color research treated purple gradients as an aesthetic convention to avoid, with Anki’s interface as the direct visual reference. [Anki desktop manual](https://docs.ankiweb.net/manual/studying) · [Anki desktop example](https://forums.ankiweb.net/t/decks-new-learn-due-buttons-are-unresponsive/55647) · [HTTP Archive analysis](https://cdn.httparchive.org/v1/static/almanac/ebooks/web_almanac_2025_en.pdf#page=100)

## Built-in MCP server

Tempo includes a built-in Model Context Protocol (MCP, JSON-RPC 2.0) server so AI clients such as Claude Desktop, Cursor, or Antigravity can inspect, import, create, and edit decks and notes.

### Connect via HTTP (desktop app)

When the desktop app is running, the MCP server is enabled by default on `http://127.0.0.1:17325/mcp` (health check at `GET /health`). Set `TEMPO_MCP_PORT` before launch (or `mcp_port` in `prefs.json`) to use another port. Open **Preferences** (`Command-comma`) to toggle the **Built-in MCP Server**, check its status, or click **Copy Endpoint** / **Copy MCP Config**:

```json
{
  "mcpServers": {
    "tempo": {
      "url": "http://127.0.0.1:17325/mcp"
    }
  }
}
```

Changes made over MCP automatically refresh the open **Decks**, **Browse**, **Study**, and **Stats** views.

### Connect via stdio (`tempo --mcp`)

For stdio MCP clients, run `tempo --mcp [--port PORT] [COLLECTION.anki2]`:

```json
{
  "mcpServers": {
    "tempo": {
      "command": "/Applications/Tempo.app/Contents/MacOS/tempo",
      "args": ["--mcp"]
    }
  }
}
```

If the Tempo desktop app is already listening on that port, `tempo --mcp` proxies requests to `http://127.0.0.1:<port>/mcp` so both share the open collection; otherwise it opens the specified `.anki2` file (or the default collection) directly.

### Tools and resources

- **Collection & maintenance**: `get_collection_status`, `get_stats`, `check_database`, `create_backup`, `undo`, `redo`
- **Decks & presets**: `list_decks`, `create_deck`, `rename_deck`, `delete_deck`, `get_deck_description`, `set_deck_description`, `list_presets`, `get_deck_config`, `update_deck_config`, `assign_preset`
- **Note types**: `list_note_types`, `get_note_type`, `create_note_type`
- **Notes & cards**: `search_cards`, `get_note`, `get_card`, `create_note`, `create_notes` (batch), `edit_note`, `delete_notes`, `list_tags`, `add_tags`, `remove_tags`, `find_and_replace`, `suspend_cards`, `unsuspend_cards`, `bury_cards`, `set_card_deck`, `set_card_flag`, `forget_cards`, `set_due_date`, `reposition_cards`
- **Import, export & media**: `import_apkg`, `export_apkg`, `add_media_file`, `list_unused_media`, `trash_unused_media`
- **Study**: `get_due_card`, `answer_card`
- **Resources**: `tempo://collection/summary`, `tempo://decks`, `tempo://note-types`, `tempo://tags`

## Rendering and performance

- Rust parses plain text, common inline formatting, line breaks, stock clozes, and a checked subset of card CSS into GPUI text and style runs. Simple local PNG, JPEG, and WebP cards use GPUI’s image path within size limits.
- Templates requiring unsupported layout, JavaScript, interactive media, offline MathJax, typed answer input, or image occlusion use WebKit. One WebView is created on demand, blanked when hidden, and released after 20 seconds. The **Native Cards** and **Template Lab** sample decks exercise both paths.
- Anki handles template expansion, answer intervals, and FSRS scheduling when enabled in the collection. The worker prepares one card at a time, Browse reuses search results while paging, and GPUI virtualizes both lists.
- Blitz and Servo were assessed as alternative renderers. Blitz targets HTML/CSS without browser JavaScript support. Servo is an embeddable browser engine with ongoing integration work. Tempo uses the smaller GPUI renderer for compatible cards and retains WebKit for browser-dependent templates. [Blitz](https://blitz.is/about) · [Servo embedding guide](https://doc.servo.org/)

The release timing probes measure Rust-side preparation and exclude GPU painting and WebKit startup.

## Build and verify

Install Rust and Xcode command-line tools on macOS. This release was built with Rust 1.100. Bootstrap checks out the exact Anki revision and translation submodules and prepares Protocol Buffers. GPUI compiles its Metal shaders at runtime.

```sh
./script/bootstrap
cargo build --locked --release --features desktop
./script/bundle target/release/tempo ./Tempo.app
cargo test --locked --features desktop
cargo test --locked --release --lib profile -- --ignored --nocapture
cargo check --locked --lib --target aarch64-apple-ios-sim
```

To run the demo using a separate library file:

```sh
cargo run --locked --features desktop -- --demo ./demo.anki2
```

The reusable Rust library builds without GPUI and Wry. An iOS host can supply its own database and media paths and drive native screens from the same review snapshots. Tempo still has a narrower editor, statistics view, and deck management surface than Anki. Template editing, add-ons, one-way sync, and an iOS interface remain outside this build.

See [LICENSE](LICENSE) and [third-party notices](NOTICE).
