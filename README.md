# MEditor

MEditor is a Windows desktop app for editing Markdown directly on the rendered page. Type a heading, correct a table cell, or insert a PNG or JPEG at the caret. MEditor saves ordinary UTF-8 Markdown. When sharing a guide, include its referenced image files so the pictures open in another editor.

![MEditor displaying a Markdown guide with the Ctrl+F table cell selected and a checklist below it](docs/meditor-screenshot.png)

## Build and run on Windows

Building from source requires the stable Rust MSVC toolchain and Visual Studio C++ Build Tools with a Windows SDK. Running the app requires the Microsoft Edge WebView2 Runtime. The executable bundles the editor interface and works offline.

From the repository root in PowerShell, build and launch MEditor. Pass a Markdown file as the first argument to open it, or omit the path to start a blank document.

```powershell
cargo build --locked --release
.\target\release\meditor.exe ".\docs\Vision.md"
```

[Rust toolchain installer](https://rustup.rs/) · [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) · [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)

## Tests

Run the Rust tests for Markdown rendering and local file handling.

```powershell
cargo test --locked
```

The Windows workflow test drives the release executable and its native file dialogs. After building the release above, run these commands from the repository root in an interactive Windows session with Python installed.

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install playwright
.\.venv\Scripts\python.exe tests\windows_workflow.py
```

## Editing

| Action | Control |
| --- | --- |
| New, open, save, save as | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S |
| Find text in the open document | Ctrl+F or **Edit → Find…** |
| Move between matches | In the Find field, Enter for the next match or Shift+Enter for the previous one. Escape closes Find and selects the current match in the document. |
| Bold, italic, edit a link | Ctrl+B, Ctrl+I, Ctrl+K |
| Undo, redo | Ctrl+Z, Ctrl+Y |
| Move between table cells | Tab or Shift+Tab |
| Resize a column | Drag the right edge of its header, or press Shift+F10 in a cell and choose **Column width…** |
| Restore automatic column widths | Shift+F10 in the resized table, then **Reset table widths** |
| Insert a row below the current cell | Shift+F10, then **Insert row below** |
| Insert an image or table | **Insert** menu |
| Edit an existing image or its alt text | Double-click the image or use **Edit image…** in its context menu |

## Project documentation

The [product vision](docs/Vision.md) and [requirements](docs/Product-Requirements.md) describe the guide-editing workflow and its GitHub Flavored Markdown compatibility target. The [UX design](docs/UX_Design.md) covers keyboard and pointer interactions. The [technical design](docs/Technical-Design.md) explains how the Rust host and embedded editor preserve Markdown source during edits and saves.
