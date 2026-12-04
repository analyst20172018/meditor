# MEditor UX design

**Status** · The Windows application implements the editing workflow. The paper frames below remain available for moderated walkthroughs. The usability study is planned.

A writer who sees the wrong shortcut in a guide can click that value and correct it. The caret, the visible table cell, and the saved Markdown all refer to the same piece of text. This also applies when the writer reaches the value by keyboard or with Windows Narrator. [Product vision](Vision.md) · [Requirements and release criteria](Product-Requirements.md)

## The editing surface

Opening a file puts keyboard focus in the document. A new file opens as a blank paragraph with a visible caret. The title shows the file name and save state. The menu exposes **File**, **Edit**, **Format**, and **Insert** commands with their shortcuts. Selecting text, a cell, or an image makes its relevant commands available in the context menu, which also opens with Shift+F10. Closing a menu restores the selection.

Use the Windows UI font for controls and a readable proportional face for prose. Keep ordinary paragraphs within 40–80 characters per line at the default window size, with a line height of at least 1.5. At larger text sizes or narrower widths, wrap prose and let a wide table scroll within its own bounds. Keep the active cell in view. Use a visible outline for keyboard focus, a caret for text insertion, and a text label for save state. Respect Windows contrast themes. Target at least 4.5:1 contrast for body text and 3:1 for focus outlines against adjacent colors. [Text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) · [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html)

## Mockups and paper prototype

In the running application, **File**, **Edit**, **Format**, and **Insert** sit above the document. F10 opens the menus. The footer shows the filename, save state, and word count. Inserting a picture uses a Windows file picker followed by a dialog with a preview and an alt-text field. The editor remembers the insertion point across both steps. Opening an existing file or passing a path to the executable starts the walkthrough with that file.

These are three states of one window. For a paper walkthrough, show only the current frame. The writer points or names a key, and the facilitator follows the transitions below. The vertical stroke `▏` marks the caret.

### A. Open guide

```text
setup.md — Saved                                      MEditor
File     Edit     Format     Insert
─────────────────────────────────────────────────────────────
        Setup guide
        ▏Use these shortcuts when opening a project.

        Action                  Shortcut
        ──────────────────────────────────
        Open file               Ctrl+P
        Save file               Ctrl+S

        Step 1. Open Settings.

        Step 2. Choose a folder.
```

Give the writer the correction “Open file should say Ctrl+O.” Pointing at the value or navigating into its cell leads to [the active cell](#b-active-cell). The heading and table are already editable when this frame opens.

### B. Active cell

```text
setup.md — Unsaved changes                            MEditor
File     Edit     Format     Insert
─────────────────────────────────────────────────────────────
        Action                  Shortcut
        ──────────────────────────────────
                               ┌───────────┐
        Open file              │ Ctrl+O▏   │
                               └───────────┘
        Save file                Ctrl+S

        Step 1. Open Settings.

        Step 2. Choose a folder.
```

This frame shows the result after replacement. Entering the cell alone leaves the file saved. The outline identifies the active cell and the caret marks the exact insertion point. Next, ask for a settings screenshot between the steps. Placing the caret there and choosing **Insert → Image…** opens the Windows file picker. Choosing the supplied PNG leads to [image insertion](#c-image-insertion). Cancelling returns to the caret between the steps.

### C. Image insertion

```text
        Step 1. Open Settings.
        ┌─ Insert image ────────────────────────────┐
        │ settings.png                              │
        │ [preview of the selected screenshot]      │
        │ Alt text                                  │
        │ [Folder selection in Settings▏         ]  │
        │                       [Insert]   [Cancel] │
        └───────────────────────────────────────────┘
        Step 2. Choose a folder.
```

Focus starts in **Alt text**. **Insert** replaces the panel with the picture at the remembered position and puts the caret after it. **Cancel** or Escape returns to that position with the table correction intact. For the walkthrough, cover the panel with an image card on Insert and remove it on Undo. Ask the writer to point to where typing will resume before revealing the caret.

## Editing interactions

| Writer's action | Visible result and keyboard behavior |
| --- | --- |
| Type Markdown or use a formatting command | At the start of a paragraph, type `## ` and then `Shortcuts`. The words appear as a heading. Enter starts a body paragraph. A closing delimiter completes inline emphasis. An unmatched delimiter stays visible and editable. In code, typed punctuation stays literal. **Format** offers the same common text styles and preserves the selected words. |
| Edit a list, task, or link | Enter at the end of a numbered item adds the next number. Press Enter on the empty item to remove its marker and place the caret at the left margin. Type there to start a paragraph, or press Enter again to move down another blank line. The page scrolls to keep the caret in view. Bulleted lists use the same keys. A task checkbox can be toggled by click or Space when focused. Clicking link text places the caret. **Edit link…** changes its destination and **Open link** follows it. Both commands are available by keyboard. |
| Create, edit, or leave a table | **Insert → Table…** asks for rows and columns and focuses the first header cell. A click places the caret at the clicked character. Arrowing down from the preceding paragraph can enter the table. Tab and Shift+Tab traverse cells in reading order. At either end they move to the document position just outside the table. **Insert row below** in the cell menu adds a row and keeps the writer in the same column. |
| Resize a table column | Drag the right edge of any header, including the last one. The column follows the pointer while the others keep their widths. Release to apply or press Escape to cancel. From any cell, Shift+F10 → **Column width…** lets the writer enter a width in pixels. A wide table scrolls horizontally within the page. Undo reverses a resize in one step. **Reset table widths** in the cell menu restores automatic sizing for the whole table. |
| Edit or repair an image | Use the arrow keys to reach the inline image. Its context menu offers **Edit image…** for alt text and file selection. A missing image occupies its original position and shows its alt text, stored path, and **Locate image…**. Undo reverses an insertion or repair in one step and restores the caret. Redo restores the edit. The original image file stays on disk. |
| Work with unfamiliar syntax | Display an unsupported block as literal, editable text at its document position. Editing a nearby paragraph preserves that block, including its delimiters. |

### Find in document

Press Ctrl+F or choose **Edit → Find…**. The Find field opens above the page. If a single line of text is selected, it fills the field. Type the phrase as it appears in the document, including any punctuation. Matching ignores case and follows text through inline formatting within a paragraph or table cell. The current occurrence scrolls into view, and the count beside the field shows its position, such as **2 of 5**. If the phrase is absent, the field stays available and the count reads **No matches**.

Choose **Next** or **Previous**, or press Enter or Shift+Enter in the Find field. Moving past either end wraps to the other. Press Escape while a Find control has focus to return to the document with the current match selected for editing. Find includes unsaved edits. Opening another file or creating a new document clears the search.

### Save and recovery

- **Save.** Ctrl+S saves to the current file. An untitled guide first asks for a destination. Reuse an image already under the document folder through a relative reference. For a newly inserted image elsewhere, the insertion panel explains that MEditor will copy it into an adjacent assets folder on save. For an untitled guide, keep the pending image available until the writer chooses where to save.
- **Save failure.** Keep the document open and marked **Unsaved changes**. Name the affected file and the cause when known, for example “Couldn’t save setup.md. The folder is read-only.” Offer **Retry** and **Save As…**. Preserve the previous file and pending edits, including pictures. Announce success only after the document and its required image files are saved.
- **Close with edits.** Ask “Save changes to setup.md?” with **Save**, **Discard**, and **Cancel**. Cancel returns to the original caret. A failed save keeps the guide open for recovery.

## Usability test

The packaged workflow check covers the primary editing sequence and portable save. A Windows UI Automation client identified the heading level, the table cell's row, column and associated header, the image alt text, and the File menu commands. A separate Markdown renderer displayed the moved guide with its image between the intended steps. A listening session with Narrator, a physical Windows IME session, and the six-writer comparison below remain pending.

**Prototype fidelity.** Use the paper frames to find unclear actions and labels. For the timed study, use a working Windows prototype that accepts real typing, exposes editable cells to Narrator, inserts a supplied image, and writes a real Markdown file and relative image reference. Paper transitions cannot establish editing speed or saved-file fidelity.

**Participants and setup.** Recruit six Windows writers who use a split-pane Markdown editor. Give each two equivalent guides with different shortcut values and matching local screenshots. Start each guide at the same document position. Three participants use MEditor first and three use their usual editor first. Rotate guide assignments across editors. Use supplied files and record anonymized task observations and timings with consent.

| Phase | Moderator prompt or check |
| --- | --- |
| Correct the table | “The shortcut for Open file should be Ctrl+O. Update the guide.” Start timing when the prompt ends. Stop at the first caret placement in the correct value or its corresponding Markdown source. Observe wrong-cell edits and attempts to find an editing mode. |
| Place an image | “Put the supplied settings screenshot immediately under Step 1. Describe it for a reader who can’t see it, then save the guide.” Score the actual placement and cell contents. Record hints, incomplete tasks, and any loss of place. |
| Verify the file | Move the saved guide and its assets together. Reopen in an independent GFM-capable editor. Check the corrected cell, neighboring cells, image location, alt text, and relative path. Inspect the saved Markdown for changes to unrelated content. |
| Exercise recovery and accessibility | After timing, repeat the table-to-image path using the keyboard. With Narrator, verify the heading level, active column header and row, image description, and save failure message. Cancel the picker, undo and redo an insertion, repair a missing image, and recover from a read-only destination. Record where focus lands. |

**Decision.** Advance when at least five of six writers complete both prototype edits unaided, the median paired time to reach the correct cell improves over the usual editor, and every saved guide preserves the edits. Report comparable timing pairs and failed attempts together. Treat content loss as a blocker. If a criterion fails, revise the observed interaction and repeat the study. [PRD success metrics](Product-Requirements.md#success-metrics)
