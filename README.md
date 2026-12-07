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
