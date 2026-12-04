# MEditor product requirements

## 3. Product Requirements Document

**Owner** · Product management  
**Status** · Implemented in a Windows desktop build. The usability decision and cross-functional release review remain open.

MEditor is a Windows desktop Markdown editor written in Rust. Its primary users are people who write guides, READMEs, and notes. A writer who spots an error in a rendered table should be able to put the caret in that cell, correct it, and keep reading. The same principle applies to text, links, and images. The saved document is an ordinary Markdown file the writer can take to another editor. [MEditor product vision](Vision.md)

### Scope and release decision

**Prototype.** Test one complete workflow on a setup guide. Open the guide, type a heading using Markdown, correct a shortcut in a rendered table, insert a local screenshot under a named step, then save and reopen the result. The success criteria below determine whether to invest in the first release.

**First release.** Deliver the single-surface editor, local file handling, and keyboard-accessible workflows described below. Use GitHub Flavored Markdown (GFM) as the initial compatibility target. Cover headings, paragraphs, emphasis, links, images, lists including task lists, quotations, code, thematic breaks, strikethrough, autolinks, and tables. Preserve raw HTML and unfamiliar extensions as editable text in place. Broadening rendered coverage beyond this target is a later release decision. [GitHub Flavored Markdown specification](https://github.github.com/gfm/)

### User stories and acceptance criteria

| As a writer, I want to… | How we will verify it |
| --- | --- |
| **Find a phrase in the open guide** so I can resume editing where it appears. | Search for `open file` in a guide containing “Open **file**” in a paragraph and “Open file” in a table cell. Verify that both matches count, move through them in each direction past the ends, and return to the selected occurrence with the keyboard. Add a third occurrence and find it before saving. Search alone preserves the guide’s save state and undo history. |
| **Write Markdown where I read it** so I can use syntax I already know. | Type a heading, bold phrase, and list using Markdown. Each takes shape in the document as its syntax becomes complete. Press Enter twice at the end of a numbered item, type a sentence, and reopen the saved file. The sentence appears as a separate paragraph and surrounding list items keep their text and markers. Continue typing at the intended position, edit the formatted text directly, and undo the change in place. Incomplete markup remains editable. |
| **Correct a table by its row and column** so I can act on the cell I see. | Create a table, reach a named cell by mouse and by keyboard, replace its value, and add a row. The caret stays in the intended cell while typing. After save and reopen, the headers, cell contents, and alignment match the edited table. |
| **Give a column more room** so its contents are easier to read. | Widen one column by dragging its header edge or by setting its width from the keyboard. Neighboring columns keep their widths. Undo the resize, redo it, save, and reopen in MEditor. Verify that the chosen widths return and that another GFM renderer displays the original headers, cell contents, and alignment. |
| **Place a picture beside the step it explains** so readers see it in context. | Insert a local PNG or JPEG at the caret and edit its alt text. The image appears there immediately. Save the document, move it together with its referenced image folder, and open it in a second editor. The picture and alt text resolve. A missing image exposes its reference for repair. |
| **Make and reverse edits from the keyboard** so I can keep my place. | With the keyboard alone, select text, apply emphasis, edit a link destination, insert an image, and undo and redo the insertion. Focus is visible throughout. After undo, the caret returns to the insertion point. With Windows Narrator, a writer can identify the heading, table cell, and image description in the sample guide. |
| **Trust a save** so I can keep working on files shared with other tools. | Create, open, edit, save, and reopen a local `.md` file. Closing a modified file offers save, discard, or cancel. If saving fails, the previous file remains readable, pending edits remain available, and the writer can retry or save elsewhere. Editing one paragraph preserves unrelated content, including unfamiliar markup and image references. |

### Success metrics

The [Windows workflow test](../tests/windows_workflow.py) exercises opening a guide, correcting a rendered cell, choosing a local image, undoing and redoing its insertion, and reopening the saved bundle. Rust tests cover source mapping, image references, and recoverable file failures. These checks supply reproducible engineering evidence for the stories above. Participant outcomes must be collected separately.

Run the vision's proposed paired study with six Windows writers who use a split-pane Markdown editor. Give each writer two equivalent guides, one per editor. Alternate editor order. Start each task from the same document position. Use test files supplied for the study.

| Measure | Proposed prototype decision criterion |
| --- | --- |
| **Unaided completion** | At least five of six writers correct the named cell and place the screenshot under the named step in MEditor without a hint. Score the actual cell and image location. |
| **Time to find the editable cell** | Time from the task prompt to the first caret placement in the correct cell, or its corresponding source text in the usual editor. The median paired time is lower in MEditor. Report the number of comparable pairs and every failed attempt alongside the median. |
| **Saved-file fidelity** | Every saved study guide opens in an independent GFM-capable editor with the edits the writer made, the intended cell structure, and a working relative image reference. Any content lost during saving blocks advancement. |

Proceed when all three criteria pass. If a criterion fails, revisit the observed interaction or file-handling failure and repeat the study before expanding scope. The six-person study informs a prototype decision. Broader demand and typical time savings remain open questions.

**First-release acceptance.** Each story must pass on Windows. Use a set of Markdown files that exercises every in-scope construct, including a list inside a quotation, a link inside a table cell, and unfamiliar markup beside an edited paragraph. Check the rendered result and the saved source after reopening. An edit that damages another part of the document blocks release.

### Non-goals for the first release

- **A split view or separate source-editing mode.** Typing Markdown and correcting individual references must work in the rendered document itself.
- **Universal dialect and publishing support.** Custom directives, diagram rendering, math typesetting, and rendering embedded HTML are outside the first release. Their source must survive editing and saving.
- **Word-processing layout.** Pagination, precise print layout, and PDF or Word export can wait. Portability is tested with the saved Markdown and referenced assets.
- **A shared writing service.** Accounts, cloud sync, real-time collaboration, and image hosting are outside scope. The core workflow must work offline with local files.
- **Other platforms.** Browser, macOS, Linux, and mobile editions are deferred while the team validates the Windows editing experience.

### Review before release commitment

| Review partner | Decision to review with the PM |
| --- | --- |
| Engineering | Can the editor preserve unrelated source text, resolve portable image paths, and recover from failed saves on Windows? Verify with round-trip fixtures and a failed-save test. |
| Design | Can writers discover direct editing, keep track of the caret, and recover from a mistaken edit? Review the prototype with pointer, keyboard, and Narrator. |
| Data science | Are the two tasks comparable, and do the timing rules and treatment of failed attempts support the proposed decision? Agree on scoring before sessions begin. |
| Legal/privacy | Review consent and retention for study observations. The proposed study records task outcomes and timings using supplied guides, without collecting participants' personal documents, paths, or screenshots. |
