"""Exercise the built Windows app. Requires Python and the playwright package."""

import base64
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time
import urllib.request

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[1]
GUI = ctypes.WinDLL("user32", use_last_error=True)
ENUM = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
GUI.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
GUI.PostMessageW.argtypes = GUI.SendMessageW.argtypes


def windows(parent=None):
    found = []
    callback = ENUM(lambda hwnd, _: found.append(hwnd) is None)
    if parent is None:
        GUI.EnumWindows(callback, 0)
    else:
        GUI.EnumChildWindows(parent, callback, 0)
    return found


def class_name(hwnd):
    buf = ctypes.create_unicode_buffer(256)
    GUI.GetClassNameW(hwnd, buf, len(buf))
    return buf.value


def choose_file(pid, path):
    """Fill the filename field in this test process's native file picker."""
    for _ in range(120):
        for hwnd in windows():
            owner = wintypes.DWORD()
            GUI.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value != pid or class_name(hwnd) != "#32770":
                continue
            edits = [child for child in windows(hwnd) if class_name(child) == "Edit" and GUI.IsWindowVisible(child)]
            if edits:
                text = ctypes.create_unicode_buffer(str(path))
                GUI.SendMessageW(edits[-1], 0x000C, 0, ctypes.addressof(text))
                GUI.PostMessageW(hwnd, 0x0111, 1, 0)
                return
        time.sleep(0.1)
    raise AssertionError("Native file picker did not open")


def expect_column_widths(page, widths):
    """Wait for the header and body, including a possible asynchronous repaint."""
    page.wait_for_function("""widths => {
        const table = document.querySelector('#editor table');
        return table && [...table.rows].every(row => widths.every((width, i) =>
            Math.abs(row.cells[i].getBoundingClientRect().width - width) <= 1));
    }""", arg=widths)


def find_text(page, pid, path):
    source = (
        "# Field notes\r\n\r\nFirst **Blue** bird sighting.\r\n\r\n"
        "| Location | Species |\r\n| --- | --- |\r\n| Lake | BLUE BIRD |\r\n\r\n"
        + "Water level steady.\r\n\r\n" * 60
        + "Another blue bird by the [lake](https://example.test/ghost-path). Fish &amp; frogs.\r\n"
    ).encode()
    path.write_bytes(source)
    page.keyboard.press("Control+o")
    choose_file(pid, path)
    editor = page.locator("#editor")
    expect(editor.get_by_role("heading", name="Field notes")).to_be_visible()
    expect(editor).to_be_focused()
    query = page.locator("#find-query")
    count = page.locator("#find-count")
    state = page.locator("#state")
    paragraph = editor.locator("p").filter(has_text="Another blue bird")

    page.get_by_role("menuitem", name="Edit", exact=True).click()
    page.get_by_role("menuitem", name=re.compile(r"^Find…")).click()
    expect(query).to_be_focused()
    query.fill("blue bird")
    expect(count).to_have_text("1 of 3")
    assert paragraph.evaluate("""p => p.getBoundingClientRect().top >
        document.querySelector('#workspace').getBoundingClientRect().bottom""")
    query.press("Shift+Enter")
    expect(count).to_have_text("3 of 3")
    page.wait_for_function("""() => {
        const range = CSS.highlights.get('find-current')?.values().next().value;
        if (range?.toString() !== 'blue bird') return false;
        const rect = range.getBoundingClientRect();
        const viewport = document.querySelector('#workspace').getBoundingClientRect();
        const style = getComputedStyle(range.startContainer.parentElement, '::highlight(find-current)');
        return rect.height > 0 && rect.top >= viewport.top && rect.bottom <= viewport.bottom &&
            style.backgroundColor !== 'rgba(0, 0, 0, 0)' && style.backgroundColor !== 'transparent';
    }""")
    query.press("Enter")
    expect(count).to_have_text("1 of 3")
    page.locator("#find-next").click()
    expect(count).to_have_text("2 of 3")
    page.locator("#find-previous").click()
    expect(count).to_have_text("1 of 3")
    page.keyboard.press("Escape")
    expect(query).to_be_hidden()
    expect(editor).to_be_focused()
    assert page.evaluate("getSelection().toString()") == "Blue bird"

    page.keyboard.press("Control+f")
    expect(query).to_be_focused()
    expect(query).to_have_value("Blue bird")
    query.fill(".*")
    expect(count).to_have_text("No matches")
    query.press("Control+a")
    page.keyboard.insert_text("ghost-path")
    expect(count).to_have_text("No matches")
    expect(page.locator("#find-next")).to_be_disabled()
    query.press("Escape")
    expect(editor).to_be_focused()
    assert page.evaluate("getSelection().toString()") == "Blue bird"
    expect(state).to_have_text("Saved")

    page.keyboard.insert_text("heron")
    expect(editor.get_by_text("First heron sighting.", exact=True)).to_be_visible()
    assert page.evaluate("editorAPI.getSource()") == source.decode().replace("**Blue** bird", "heron")
    page.keyboard.press("Control+z")
    expect(state).to_have_text("Saved")

    page.keyboard.press("Control+f")
    query.fill("blue bird")
    expect(count).to_have_text("1 of 3")
    paragraph.click()
    page.keyboard.press("End")
    page.keyboard.insert_text(" One more blue bird.")
    expect(count).to_have_text(re.compile(r"[1-4] of 4"))
    page.keyboard.press("Control+z")
    expect(count).to_have_text(re.compile(r"[1-3] of 3"))
    expect(state).to_have_text("Saved")
    assert path.read_bytes() == source

    page.keyboard.press("Control+f")
    query.fill("&")
    expect(count).to_have_text("1 of 1")
    query.press("Escape")
    assert page.evaluate("getSelection().toString()") == "&"
    page.keyboard.insert_text("and")
    expect(paragraph).to_contain_text("Fish and frogs.")
    page.keyboard.press("Control+s")
    expect(state).to_have_text("Saved")
    assert path.read_bytes() == source.replace(b"&amp;", b"and")

    page.keyboard.press("Control+f")
    expect(query).to_be_focused()
    page.keyboard.press("Control+n")
    expect(page.locator("#filename")).to_have_text("Untitled")
    expect(query).to_be_hidden()
    page.keyboard.press("Control+f")
    expect(query).to_have_value("")
    query.fill("blue bird")
    expect(count).to_have_text("No matches")
    query.press("Escape")
    expect(editor).to_be_focused()
    print("Find across inline formatting and table cells, wrapping, focus and live edits passed", flush=True)


def resize_columns(page, guide):
    table = page.locator("#editor table").first
    headers = table.locator("th")
    original = headers.evaluate_all("cells => cells.map(cell => cell.getBoundingClientRect().width)")
    original_file = guide.read_bytes()
    state = page.locator("#state")

    def drag(column, distance):
        header = headers.nth(column)
        header.evaluate("h => h.scrollIntoView({block: 'nearest', inline: 'end'})")
        box = header.bounding_box()
        x, y = box["x"] + box["width"] - 5, box["y"] + box["height"] / 2
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + distance, y, steps=4)

    def cell_menu(label):
        page.keyboard.press("Shift+F10")
        items = page.locator("#popup").get_by_role("menuitem")
        target = page.locator("#popup").get_by_role("menuitem", name=label, exact=True)
        expect(target).to_be_enabled()
        for _ in range(items.count()):
            if target.evaluate("item => item === document.activeElement"):
                page.keyboard.press("Enter")
                return
            page.keyboard.press("ArrowDown")
        raise AssertionError(f"Keyboard focus did not reach {label}")

    drag(0, -64)
    dragged = [original[0] - 64, original[1]]
    expect_column_widths(page, dragged)
    page.keyboard.press("Escape")
    page.mouse.up()
    expect_column_widths(page, original)
    expect(state).to_have_text("Saved")

    drag(0, -64)
    page.mouse.up()
    expect(state).to_have_text("Unsaved changes")
    expect_column_widths(page, dragged)
    page.keyboard.press("Control+z")
    expect(state).to_have_text("Saved")
    expect_column_widths(page, original)
    page.keyboard.press("Control+y")
    expect_column_widths(page, dragged)

    headers.first.get_by_text("Action", exact=True).click()
    page.keyboard.press("End")
    page.keyboard.press("ArrowRight")
    assert headers.last.evaluate("""cell => {
        const caret = getSelection();
        return caret.isCollapsed && cell.contains(caret.focusNode) && caret.focusOffset === 0;
    }"""), "ArrowRight should move directly from the first header's end to the next header's start"

    drag(1, -24)
    page.mouse.up()
    expect_column_widths(page, [dragged[0], dragged[1] - 24])
    table.get_by_role("cell", name="Ctrl+O").click()
    cell_menu("Column width…")
    width = page.get_by_label("Width (px)", exact=True)
    expect(width).to_be_focused()
    width.fill("1200")
    width.press("Enter")
    final = [dragged[0], 1200]
    expect_column_widths(page, final)
    assert table.evaluate("t => t.parentElement.scrollWidth > t.parentElement.clientWidth")
    assert page.locator("#workspace").evaluate("w => w.scrollWidth <= w.clientWidth + 1")
    cell_menu("Reset table widths")
    expect_column_widths(page, original)
    expect(state).to_have_text("Saved")
    page.keyboard.press("Control+z")
    expect_column_widths(page, final)

    headers.last.get_by_text("Shortcut", exact=True).click()
    page.keyboard.press("End")
    page.keyboard.type("\\")
    headers.last.get_by_text("Shortcut\\", exact=True).wait_for()
    expect_column_widths(page, final)
    page.keyboard.press("Control+z")
    headers.last.get_by_text("Shortcut", exact=True).wait_for()
    page.keyboard.press("Control+s")
    expect(state).to_have_text("Saved")
    resized_file = guide.read_bytes()
    annotation = rb"(?<=Shortcut) <!-- meditor-widths: [0-9]+,1200 -->"
    restored, count = re.subn(annotation, b"", resized_file)
    assert count == 1 and restored == original_file
    print("Live column resizing, Escape, keyboard sizing, table reset and history passed", flush=True)
    return final


def leave_numbered_list(page, pid, path):
    def wait_for_caret_below(previous_top):
        return page.wait_for_function("""previousTop => {
            const editor = document.querySelector('#editor');
            const caret = getSelection();
            if (!caret.isCollapsed || !editor.contains(caret.focusNode)) return false;
            const node = caret.focusNode;
            const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
            const range = caret.getRangeAt(0).getBoundingClientRect();
            // A collapsed range beside a placeholder <br> can have no rectangle.
            const rect = range.height ? range : element.getBoundingClientRect();
            const workspace = document.querySelector('#workspace');
            const visible = workspace.getBoundingClientRect();
            const margin = editor.getBoundingClientRect().left + parseFloat(getComputedStyle(editor).paddingLeft);
            if (Math.abs(rect.left - margin) > 1 || rect.top < visible.top - 1 || rect.bottom > visible.bottom + 1)
                return false;
            const top = rect.top + workspace.scrollTop;
            return top > previousTop && top;
        }""", arg=previous_top).json_value()

    def exit_after(text):
        items.filter(has_text=text).click()
        page.keyboard.press("End")
        page.keyboard.press("Enter")
        expect(items).to_have_count(3)
        page.keyboard.press("Enter")
        expect(items).to_have_text(["First step", "Last step"])
        wait_for_caret_below(0)

    initial = b"1. First step\r\n2. Last step"
    path.write_bytes(initial)
    page.keyboard.press("Control+o")
    choose_file(pid, path)
    items = page.locator("#editor > ol > li")
    expect(items).to_have_text(["First step", "Last step"])
    exit_after("Last step")
    page.keyboard.press("Control+z")
    expect(items).to_have_text(["First step", "Last step", ""])
    assert items.last.evaluate("li => getSelection().isCollapsed && li.contains(getSelection().focusNode)")
    page.keyboard.press("Control+y")
    expect(items).to_have_count(2)
    top = wait_for_caret_below(0)

    sentence = "The steps are complete."
    paragraph = page.locator("#editor > p").filter(has_text=sentence)
    page.keyboard.insert_text(sentence)
    expect(paragraph).to_be_visible()
    page.keyboard.press("Control+s")
    expect(page.locator("#state")).to_have_text("Saved")
    assert path.read_bytes() == initial + b"\r\n\r\n" + sentence.encode()

    page.keyboard.press("Control+z")
    expect(paragraph).to_have_count(0)
    page.keyboard.press("Enter")
    wait_for_caret_below(top)
    page.keyboard.insert_text(sentence)
    expect(paragraph).to_be_visible()
    page.keyboard.press("Control+s")
    expect(page.locator("#state")).to_have_text("Saved")
    assert path.read_bytes() == initial + b"\r\n\r\n\r\n" + sentence.encode()

    for step, text in [("First step", "Between the steps."), ("Last step", "After the list.")]:
        exit_after(step)
        page.keyboard.insert_text(text)
        expect(page.locator("#editor > p").filter(has_text=text)).to_have_text(text)
    page.keyboard.press("Control+s")
    expect(page.locator("#state")).to_have_text("Saved")
    assert [line for line in path.read_bytes().split(b"\r\n") if line] == [
        b"1. First step", b"Between the steps.", b"2. Last step", b"After the list.", sentence.encode(),
    ]
    page.keyboard.press("Control+n")
    expect(page.locator("#filename")).to_have_text("Untitled")
    page.keyboard.press("Control+o")
    choose_file(pid, path)
    expect(page.locator("#editor > ol, #editor > p:not(.blank)")).to_have_text([
        "First step", "Between the steps.", "Last step", "After the list.", sentence,
    ])

    page.keyboard.press("Control+a")
    page.keyboard.insert_text("\n".join(f"{n}. Step {n}" for n in range(1, 81)))
    expect(items).to_have_count(80)
    page.keyboard.press("Control+End")
    items.last.evaluate("li => li.scrollIntoView({block: 'end'})")
    workspace = page.locator("#workspace")
    before = workspace.evaluate("w => w.scrollTop")
    page.keyboard.press("Enter")
    expect(items).to_have_count(81)
    page.keyboard.press("Enter")
    expect(items).to_have_count(80)
    top = wait_for_caret_below(0)
    for _ in range(3):
        page.keyboard.press("Enter")
        top = wait_for_caret_below(top)
    assert workspace.evaluate("w => w.scrollTop") > before
    print("Numbered list exit, caret scrolling, undo/redo, save and reopen passed", flush=True)


def workflow(folder):
    guide = folder / "guide" / "Guide.md"
    guide.parent.mkdir()
    initial = "# Setup guide\r\n\r\n| Action | Shortcut |\r\n| :--- | :---: |\r\n| Open file | Ctrl+P |\r\n\r\nStep 1. Open Settings.\r\n\r\nStep 2. Choose a folder.\r\n\r\n<custom data-value='keep'/>\r\n"
    guide.write_bytes(b"\xef\xbb\xbf" + initial.encode())
    picture = folder / "external" / "settings.png"
    picture.parent.mkdir()
    picture.write_bytes(base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aez8AAAAASUVORK5CYII="))
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(os.environ, WEBVIEW2_USER_DATA_FOLDER=str(folder / "profile"),
               WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-address=127.0.0.1 --remote-debugging-port={port}")
    exe = ROOT / "target/release/meditor.exe"
    proc = subprocess.Popen([exe, guide], env=env)
    try:
        endpoint = f"http://127.0.0.1:{port}"
        for _ in range(150):
            try:
                with urllib.request.urlopen(endpoint + "/json/version", timeout=1):
                    break
            except OSError:
                time.sleep(0.1)
        with sync_playwright() as pw:
            page = pw.chromium.connect_over_cdp(endpoint).contexts[0].pages[0]
            page.set_default_timeout(10000)
            errors = []
            page.on("pageerror", lambda exc: errors.append(str(exc)))
            page.get_by_role("heading", name="Setup guide").wait_for()
            cell = page.get_by_role("cell", name="Ctrl+P")
            cell.click()
            page.keyboard.press("End")
            page.keyboard.press("Backspace")
            page.keyboard.type("O")
            page.get_by_role("cell", name="Ctrl+O").wait_for()
            page.keyboard.press("Control+s")
            expect(page.locator("#state")).to_have_text("Saved")
            assert guide.read_bytes() == b"\xef\xbb\xbf" + initial.replace("Ctrl+P","Ctrl+O").encode()
            print("Table edit, BOM, CRLF and unrelated source preserved", flush=True)
            saved_widths = resize_columns(page, guide)

            def menu(group, item):
                page.locator("#menus").get_by_role("menuitem", name=group, exact=True).click()
                page.locator("#popup").get_by_role("menuitem", name=item, exact=True).click()

            page.get_by_text("Step 1. Open Settings.", exact=True).click()
            page.keyboard.press("End")
            page.keyboard.press("Enter")
            menu("Insert", "Image…")
            choose_file(proc.pid, picture)
            page.get_by_label("Alt text", exact=True).fill("Settings folder")
            page.locator("dialog").get_by_role("button", name="Insert", exact=True).click()
            pic = page.locator('#editor img[alt="Settings folder"]')
            pic.wait_for()
            expect(pic).to_have_js_property("naturalWidth", 1)
            page.keyboard.press("Control+z")
            pic.wait_for(state="detached")
            page.keyboard.press("Control+y")
            pic.wait_for()
            print("Native image picker, alt text, inline display and undo/redo passed", flush=True)

            bundle = folder / "bundle"
            bundle.mkdir()
            old_ref = pic.get_attribute("data-image")
            collision = bundle / old_ref
            collision.parent.mkdir(parents=True, exist_ok=True)
            collision.write_bytes(b"existing file")
            image_bytes = picture.read_bytes()
            picture.unlink()
            output = bundle / "Portable.md"
            page.keyboard.press("Control+Shift+s")
            choose_file(proc.pid, output)
            expect(page.locator("#filename")).to_have_text("Portable.md")
            source = output.read_text(encoding="utf-8-sig")
            assert source.index("Step 1.") < source.index("![Settings folder]") < source.index("Step 2.")
            reference = pic.get_attribute("data-image")
            assert (bundle / reference).read_bytes() == image_bytes
            assert collision.read_bytes() == b"existing file"
            assert "<custom data-value='keep'/>" in source
            page.keyboard.press("Control+z")
            pic.wait_for(state="detached")
            page.keyboard.press("Control+y")
            expect(pic).to_have_js_property("naturalWidth", 1)
            assert pic.get_attribute("data-image") == reference
            print("Save As preserved an existing asset and rebased image undo/redo", flush=True)

            page.keyboard.press("Control+n")
            expect(page.locator("#filename")).to_have_text("Untitled")
            page.keyboard.type("## Shortcuts")
            page.get_by_role("heading", name="Shortcuts").wait_for()
            page.keyboard.press("Control+n")
            page.locator("dialog").get_by_role("button", name="Cancel").click()
            expect(page.locator("#editor")).to_be_focused()
            page.get_by_role("heading", name="Shortcuts").wait_for()
            page.keyboard.press("Control+o")
            page.locator("dialog").get_by_role("button", name="Discard").click()
            choose_file(proc.pid, output)
            page.get_by_role("cell", name="Ctrl+O").wait_for()
            expect_column_widths(page, saved_widths)
            expect(pic).to_have_js_property("naturalWidth", 1)
            assert not errors, errors
            print("Markdown typing, unsaved prompt, reopen, image and table passed", flush=True)

            page.keyboard.press("Control+n")
            expect(page.locator("#filename")).to_have_text("Untitled")
            moved = bundle / "relocated.png"
            (bundle / reference).rename(moved)
            page.keyboard.press("Control+o")
            choose_file(proc.pid, output)
            page.get_by_role("button", name="Locate image…").click()
            choose_file(proc.pid, moved)
            page.locator("dialog").get_by_role("button", name="Apply").click()
            expect(pic).to_have_js_property("naturalWidth", 1)
            page.keyboard.press("Control+s")
            expect(page.locator("#state")).to_have_text("Saved")
            assert "relocated.png" in output.read_text(encoding="utf-8-sig")
            find_text(page, proc.pid, folder / "Find.md")
            leave_numbered_list(page, proc.pid, folder / "Steps.md")
            page.keyboard.press("Control+n")
            page.locator("dialog").get_by_role("button", name="Discard").click()
            expect(page.locator("#filename")).to_have_text("Untitled")
            menu("Insert", "Table…")
            page.get_by_label("Body rows").fill("1")
            page.locator("dialog").get_by_role("button", name="Insert", exact=True).click()
            expect(page.locator("#editor table tr")).to_have_count(2)
            page.keyboard.press("Tab")
            page.keyboard.press("Shift+F10")
            page.get_by_role("menuitem", name="Insert row below").click()
            expect(page.locator("#editor table tr")).to_have_count(3)
            assert not errors, errors
            print("Missing-image repair, table creation and keyboard row insertion passed", flush=True)
            page.evaluate("() => { window.requestClose(); }")
            discard = page.locator("dialog").get_by_role("button", name="Discard")
            expect(discard).to_be_visible()
            # The native window can close before a Playwright click finishes.
            discard.evaluate("button => { requestAnimationFrame(() => button.click()); }")
            assert proc.wait(timeout=10) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=10)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="meditor-workflow-", ignore_cleanup_errors=True) as temp:
        workflow(Path(temp))
