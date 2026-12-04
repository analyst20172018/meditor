# MEditor product vision

## 1. Problem definition

A writer updating a Windows setup guide spots an error in the rendered table. The *Open file* row lists the wrong shortcut. In a split-pane editor, the writer can see exactly which cell needs fixing, but must find the matching row and column in the Markdown source, change the text, then look back to check it. The same problem arises when placing a screenshot between two steps. The writer already knows where the edit belongs.

The initial audience is Windows users who write and share Markdown guides, READMEs, and notes. The product brief gives us one firsthand preference for editing the rendered page. How often other writers lose their place, how much time that costs, and whether it changes their choice of editor are open questions. The product manager owns this problem. The reason to test it now is that the choice of editing surface will shape every later feature, and a single guide is enough to test the idea.

## 2. Vision one-pager

**In MEditor, the page you read is the page you edit.** MEditor is envisioned as a Windows desktop application written in Rust. A writer can open an ordinary `.md` file, type familiar Markdown, and edit the formatted result directly on one surface.

Imagine updating that setup guide. Type `## Shortcuts` and the heading takes shape where you typed it. Search for *Open file* to bring its row into view. Click the shortcut cell, or reach it with the keyboard, and change its value to `Ctrl+O`. Widen the shortcut column so longer key combinations fit on one line. Place the caret below the relevant step, insert a screenshot, and give it a description. The picture appears between the steps. Undo removes the insertion and returns you to the same spot. Save the guide and open it in another Markdown editor with its image files alongside it. The heading, corrected shortcut, and screenshot are all there.

The ambition is broad Markdown coverage, with the same care given to editing a list, link, quotation, or code block as to typing a paragraph. GitHub Flavored Markdown is a proposed first compatibility target because it specifies both ordinary prose formatting and tables. When a file uses an extension MEditor cannot render yet, its original text should remain available to edit and survive saving. [GitHub Flavored Markdown specification](https://github.github.com/gfm/)

**What would justify building it?** Give six Windows Markdown writers equivalent guides to update in a prototype and in their usual split-pane editor. Alternate which editor they try first. Ask them to correct a cell and insert a screenshot under a named step. Record unaided completion, time to reach the intended cell, and whether each saved guide reopens correctly in another editor.

Proceed to a fuller editor if at least five of six writers complete both prototype edits unaided, the median time to reach the correct cell improves, and every saved guide preserves the edits. These are proposed decision criteria. If writers still hunt for the cell or a saved edit is lost, revisit the interaction before expanding Markdown coverage.

The Windows build now supports the guide-editing task. The [packaged workflow test](../tests/windows_workflow.py) checks file fidelity. The six-writer comparison remains the evidence needed to judge whether the editor saves writers time.
