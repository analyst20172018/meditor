# MEditor technical design

**Design owner** · Senior engineer, Windows editor  
**Status** · Implemented Windows editor. Peer and principal engineer sign-off is pending.

One source file backs one editable rendered page. Correcting a shortcut in a table replaces the source spelling of that cell. Saving writes the resulting Markdown directly, preserving unrelated markup. The Windows application owns local file access, and its embedded editor owns the live selection and undo history. [Product vision](Vision.md) · [Product requirements](Product-Requirements.md) · [UX design](UX_Design.md)

## Architecture

| Boundary | Implementation and responsibilities <!-- meditor-widths: 113,631 --> |
| --- | --- |
| Windows host | A Rust executable creates the window and event loop with Tao and hosts Microsoft Edge WebView2 through Wry. Rust embeds the HTML, CSS and JavaScript at build time. The event loop handles window actions, native file dialogs and clipboard requests. WebView2 manages its own renderer and helper processes. [Desktop host](../src/desktop.rs) · [WebView2 process model](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model) |
| Editing surface | One `contenteditable` article displays generated HTML. JavaScript owns the authoritative Markdown string for the open session, source selections, editing commands and undo/redo. WebView2 provides layout, text hit testing, visual selection, scrolling, composition and the platform accessibility bridge. [Editor](../ui/editor.js) · [Application commands](../ui/app.js) |
| Markdown worker | A dedicated Rust thread parses an immutable source snapshot and returns HTML with source-coordinate attributes. The editor keeps one render request in flight, checks the revision before installing its reply and requests the latest revision when needed. [Renderer](../src/markdown.rs) |
| File worker | A separate Rust thread owns one `Storage` session and serializes open, save, image import and image-read jobs. A failed operation returns an error to the requesting window. New and open replace the previous storage session on success. [File and asset service](../src/storage.rs) |

The host loads a bundled page, allows the initial navigation, and denies subsequent page navigation and new windows. The page policy restricts scripts to the bundle, images to data URLs, and outbound connections. Markdown strings are escaped into generated elements. Links carry an inert destination which an explicit **Open link** action can submit to the host for HTTP or HTTPS handling. Markdown HTML is shown as literal text. The core workflow runs offline and requires the WebView2 Runtime on Windows. [Bundled interface and policy](../ui/window.html) · [Wry platform documentation](https://docs.rs/wry/latest/wry/#windows)

## Markdown projection and editing

The Rust renderer uses `pulldown-cmark` events with byte ranges, enabling tables, task lists and strikethrough. It recognizes extended autolinks in eligible text runs. It emits headings, lists, quotations, formatting, code, aligned table cells, links and inline images. Unsupported events, raw HTML and visible source outside recognized structures can be rendered literally. The original source remains available for saving even if a Markdown extension has no dedicated rendering. The first-release compatibility target is GitHub Flavored Markdown. Full conformance still requires comparison with the specification examples. [Parser offset API](https://docs.rs/pulldown-cmark/latest/pulldown_cmark/struct.Parser.html#method.into_offset_iter) · [GFM specification](https://github.github.com/gfm/)

**Position mapping.** Rust converts source byte positions to UTF-16 offsets for the browser. Each generated block carries a source range. Text runs carry their own ranges and, where necessary, an explicit map from displayed positions to source boundaries. In `A\|B &amp; C`, replacing the displayed ampersand replaces the five source bytes spelling `&amp;`. Cell separators, escaped punctuation and adjacent cells retain their original spelling. A table row with missing trailing fields gets insertion anchors. Typing in a padded cell creates the required separators and content in one edit. [Table rules](https://github.github.com/gfm/#tables-extension-)

**Leaving a list.** Enter on an empty item removes the marker and inserts any blank lines needed to separate the new paragraph from neighboring blocks in one source edit. The renderer excludes unclaimed trailing blank lines from list and item ranges so each line has its own caret position. Between sibling items, these positions share the same rendered list and align with the page margin, preserving the numbering.

**Column widths.** Tables start with automatic sizing. When the writer resizes a column, the editor measures the other columns and stores the resulting widths in CSS pixels. A trailing HTML comment in the last header cell carries one integer per column, for example `<!-- meditor-widths: 160,240 -->`. MEditor uses the values for a fixed-layout table with a `colgroup`. Other GFM renderers can use their own layout. A drag previews the widths in the DOM. Releasing the pointer or applying a numeric width commits one source patch. Resetting the table removes the comment. The existing save, undo and redo paths carry these edits.

**Input and accessibility.** For ordinary text, the editor maps the browser selection to source offsets and translates cancelable `beforeinput` events and formatting commands into source patches. Selection direction is preserved. Grapheme-aware deletion handles text containing combining marks or emoji. During IME composition, the browser owns the transient text and candidate interaction. Repainting pauses until composition ends, then committed text becomes one source edit. Empty completion restores the source projection. Headings, column headers with scope, native checkboxes, image alt text, menu roles and status announcements provide the semantics WebView2 can expose to Windows accessibility clients. Validate the full operation with Narrator, including the column header, edit position, composition, and focus after undo. [Editing event handlers](../ui/editor.js) · [Accessible controls and status](../ui/window.html)

**Find in document.** The search index groups the projected text runs in reading order. Joining adjacent runs within a block or table cell lets a literal, case-insensitive query match across emphasis or link text. Block boundaries, cells and embedded objects separate searchable text. The editor creates DOM ranges for matches as needed. CSS custom highlights paint all occurrences for up to 1,000 matches and only the active occurrence for larger result sets. When focus returns from Find to a match, the existing position map translates its endpoints into a source selection. Typing over a selection that crosses inline styles accounts for their delimiters in the same undoable edit. A changed projection refreshes the results against current edits. New and Open clear the search state. [Rendered-text search](../ui/find.js) · [Application commands](../ui/app.js) · [CSS Custom Highlight API](https://www.w3.org/TR/css-highlight-api-1/)

## Data model

| Entity | Representation and invariant <!-- meditor-widths: 104,630 --> |
| --- | --- |
| Live document | A JavaScript string holds Markdown, with a monotonically increasing edit revision. The application stores the last saved string and displays **Unsaved changes** when they differ. Rust reads and writes UTF-8. It preserves an optional BOM, original line endings, and final-newline state. New paragraph breaks follow the surrounding LF or CRLF convention. Invalid UTF-8 leaves the existing session intact. |
| Selection and history | A selection consists of UTF-16 anchor and focus positions. An edit records a start offset, removed and inserted text, and selections before and after the edit. Adjacent typing can coalesce. Undo and redo replay deltas and restore their corresponding selections. New edits clear redo. |
| Projection | The renderer builds a temporary index of matched parser events, reference definitions and source offsets. The browser tracks the painted revision and active text run or table cell. The next parse can replace the DOM. Persistent selection positions refer to the source string. |
| Storage session | The open path, UTF-8 BOM flag, saved SHA-256 digest and, where the volume supports it, file identity establish the base for a save. Imported image bytes are held in session temporary files. File reads use validated PNG/JPEG headers and dimensions. Previously authored relative parent-directory image references are tracked separately for approved local access. |

## Internal APIs

The editor sends JSON requests of the form `{id, action, data}`. The event loop routes each action and resolves its matching request with a payload or error. Typical actions are `render`, `open`, `save`, `pickImage` and `image`. A file picker cancellation returns an empty result and leaves the current document open. [IPC dispatcher](../src/desktop.rs)

```rust
pub fn render(source: &str) -> String;

impl Storage {
    pub fn open(&mut self, path: &Path) -> Result<String, String>;
    pub fn import_image(&mut self, path: &Path) -> Result<String, String>;
    pub fn image_url(&self, reference: &str) -> Option<String>;
    pub fn save_with_history(&mut self, path: &Path, source: &str, history: &SaveHistory)
        -> Result<SaveResult, String>;
}
```

A save request includes undo and redo steps in traversal order from the current source. Each step contains `start`, `remove` and `insert` in the same UTF-16 coordinate system. The receipt contains the exact committed source and optional relocation patches for the current and historical states. The editor uses these patches to translate selections and rebuild undo/redo entries. Document-changing commands and file dialogs temporarily disable editing while their operations finish. [Storage contracts](../src/storage.rs) · [Save command](../ui/app.js)

## Portable files and publication

1. **Bind new images.** The image picker captures bytes immediately. An image under the guide folder can keep its relative path. Other imports use a content-derived filename in an adjacent `assets` folder. Untitled guides retain imported bytes until they acquire a location. An authored `../` PNG or JPEG reference may be read locally when it was identified as an image use in the document. Arbitrary absolute paths, UNC destinations, and redirected child paths are excluded from automatic image lookup.
2. **Prepare the new location.** On a change of folder, resolve known images using the previous document base. Copy referenced images into the new bundle, using a fresh name on a content collision. Rewriting an inline destination preserves the surrounding Markdown. A reference-style image that needs a new path becomes an inline use, preserving its shared definition for other links. Missing references retain their spelling. A previously accessible image used only by undo or redo is staged privately and can be published when its restored state is saved.
3. **Publish images first.** Write required new assets through temporary files on the destination volume, flush their contents, and publish without overwriting existing files. Identical images can share a destination. Only then write and flush the candidate Markdown.
4. **Commit and verify.** Recheck the target against the expected disk version. Use `ReplaceFileW` with a separate backup for an existing target and a non-overwriting same-directory publish for a new file. Verify the resulting Markdown digest. If the contents of the old backup differ from the expected version, retain the recovery files and report their location. This protects the external writer's bytes when the precheck races with another save. Reconcile the session and install the receipt after success. [Windows file replacement](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) · [File flushing](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)

## Failure modes

| Failure | Observable behavior and recovery <!-- meditor-widths: 138,583 --> |
| --- | --- |
| Disk full, locked target, access denied or external edit | Keep the working text and staged imports. Report the affected path and offer Retry or Save As. A failed close-with-save leaves the document open. |
| Partial replacement or interruption | A failed Windows replacement may move the previous document to the backup name. Inspect the files and restore the old file if the original name is free and the backup matches. Otherwise retain recovery copies. An interruption between publishing an image and the Markdown can leave an unused image. Power-loss durability depends on the filesystem and storage. |
| Missing, remote, oversized or unsupported image | Preserve the Markdown reference. Show alt text or the reference and offer the image-editing flow to choose a local file. Encoded image reads are limited to 32 MiB and checked against a pixel budget before browser decoding. |
| Stale or failed projection | Discard obsolete render responses. A render request error falls back to displaying escaped source text with source coordinates. Keep the current selection in source coordinates for the next projection. |
| Missing runtime or unexpected process exit | Startup reports the WebView2 requirement if the host cannot initialize. The last completed save and any retained recovery files form the recovery boundary. Unsaved typing lives in memory. |

## Scaling and performance

The main costs are full-source transfer, Markdown parsing, full DOM layout, history traversal during relocation, and image decoding. The renderer avoids building a UTF-16 lookup table for ASCII-only documents and limits recursion on deeply nested input. For eligible plain typing in a large document, the editor updates the active text run immediately and schedules a full parse after a short idle period. Structural edits and edits to mapped or ambiguous text use the full projection. The current surface lays out the document in WebView2. Large tables and frequent reparsing need measurements on representative Windows hardware.

Undo pruning considers an 8 MiB text-delta budget and 2,000 groups, retaining at least the newest edit. These thresholds exclude object overhead, the document string, transient render snapshots, the DOM and images. The UI requests images near the viewport and evicts resolved data URLs above a 24 Mi-character cache budget. Browser-resident images and staged temporary files can still grow with the number of pictures visited or imported. Cross-folder saves may reparse successive undo/redo states and carry their images, so test long edit histories as well as large guides.

**Engineering targets for evaluation.** On a recorded Windows reference machine, target p95 key-to-painted-caret latency at or below 50 ms for a 1 MiB guide and an editable viewport within 1 second on a warm local open. Stress a 10 MiB guide, a 1,000-row table, and a guide with 100 images. Record hardware, WebView2 version, input sequence, memory across processes, and time to install the final projection. These targets require benchmark results before a release claim. Viewport-only layout or an incremental parser would be follow-up decisions if the measurements justify their complexity.

**Measured release build.** On an Intel Core Ultra 7 155H with WebView2 158.0.4370.33, a generated 1 MiB guide containing a 1,000-row table took 417–553 ms to reach a focused, editable paragraph over four warm opens. Timing began at native picker confirmation. Across two 40-character plain-prose typing trials, p95 keydown-to-updated-frame times were 9.9 ms and 14.0 ms. These measurements end at the browser animation frame. Structural edits still require full projection. The 10 MiB and image-heavy stress cases and performance on other hardware remain open.

## Alternatives considered

| Alternative | Decision and trade-off |
| --- | --- |
| Custom DirectWrite/Direct2D surface, TSF text store and UI Automation providers | Direct control over shaping and viewport layout would also make the app responsible for IME composition, hit testing, selection and screen-reader text ranges. WebView2 supplies these platform integrations. The cost is a runtime dependency and careful reconciliation of DOM positions with the Markdown source. |
| Rich-text tree with Markdown import/export | Structural commands would be convenient, but a full serialization can change reference links, whitespace and unfamiliar markup. Targeted edits to source make fidelity testable at the byte level. |
| Piece table and incremental parser | They could reduce work on large files. The current string and full-parse design gives the team a correctness baseline. Changes to reference definitions, fence boundaries, and list nesting can affect distant text, so any future incremental implementation needs equivalence tests against the full parse. |

## Verification and engineering review

- **Editor and renderer peers.** Review mapping of escapes, entities, graphemes, reversed selections, ragged table rows and shared link definitions. Check that re-rendering cannot retarget an edit. Use existing Rust fixtures and the Windows workflow harness as regression inputs. [Renderer tests](../src/markdown.rs) · [Windows workflow harness](../tests/windows_workflow.py)
- **Persistence peers.** Review byte-identical ordinary saves, external changes, existing-file recovery, path confinement and image collisions. Exercise a cross-folder Save As, undo across an image path rewrite, edit the following cell and reopen the saved bundle in an independent GFM-capable editor. Extend failure injection to interruption at every publish step. [Storage tests](../src/storage.rs)
- **Accessibility and principal engineers.** Review the actual keyboard, Narrator and IME workflows, observed performance, and behavior on supported Windows volumes. Verify the six-writer usability decision separately. Content loss, incorrect source targeting or an inaccessible primary editing task blocks release. Record reviewer names, evidence, decisions and open issues when the review occurs. [PRD release criteria](Product-Requirements.md#success-metrics)
