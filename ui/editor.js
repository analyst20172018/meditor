// The Markdown is authoritative. The DOM is a revision-specific view with
// source coordinates on its text runs, including escaped and folded text.
(() => {
  "use strict";
  const editor = document.querySelector("#editor");
  const workspace = document.querySelector("#workspace");
  const runSelector = "[data-s][data-e]";
  const cellSelector = "td,th";
  const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  let source = "";
  let caret = { anchor: 0, focus: 0 };
  let revision = 0;
  let paintedRevision = -1;
  let parsedRevision = -1;
  let renderJob = null;
  let idlePaint = null;
  let editedRun = null;
  let painting = false;
  let composing = null;
  let lastDOM = null;
  let activeRun = null;
  let lastCell = null;
  let columnDrag = null;
  let resizeRevision = -1;
  let tableExit = null;
  let taskFocus = null;
  let groupEdits = false;
  const undo = [];
  const redo = [];
  const historyBudget = 8 * 1024 * 1024;
  let historyBytes = 0;

  function emit(name, detail) {
    window.dispatchEvent(new CustomEvent(name, { detail }));
  }
  function bounds(selection = caret) {
    return [Math.min(selection.anchor, selection.focus), Math.max(selection.anchor, selection.focus)];
  }
  function rangeOf(el) {
    const s = Number(el.dataset.s ?? el.dataset.bs), e = Number(el.dataset.e ?? el.dataset.be);
    if (el === editedRun?.element) return [s, editedRun.end];
    return [shifted(s), shifted(e)];
  }
  function shifted(pos) {
    if (!editedRun || pos <= editedRun.start) return pos;
    if (pos >= editedRun.originalEnd) return pos + editedRun.end - editedRun.originalEnd;
    return Math.min(pos, editedRun.end);
  }
  function clamp(n, low, high) {
    return Math.max(low, Math.min(high, n));
  }
  function asElement(node) {
    return node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
  }
  function leafInside(node, last = false) {
    if (!node) return null;
    const el = asElement(node);
    if (el?.matches(runSelector)) return el;
    if (!last) return el?.querySelector(runSelector);
    const elements = el?.querySelectorAll(runSelector);
    return elements?.[elements.length - 1];
  }
  function isObject(el) {
    return el.matches("img,input,[data-image],[contenteditable=false]");
  }
  function mapOf(el) {
    if (!el.hasAttribute("data-map")) return null;
    const map = el.sourceBoundaries ??= JSON.parse(el.dataset.map);
    return editedRun ? map.map(shifted) : map;
  }
  function boundary(el, offset) {
    const [s, e] = rangeOf(el);
    const map = mapOf(el);
    return map ? map[clamp(offset, 0, map.length - 1)] : clamp(s + offset, s, e);
  }
  function fromDOM(node, offset) {
    if (!node || !editor.contains(node)) return null;
    const el = asElement(node);
    const run = el.closest(runSelector);
    if (run) {
      if (isObject(run)) return rangeOf(run)[offset ? 1 : 0];
      if (node.nodeType === Node.TEXT_NODE && node.parentElement === run) return boundary(run, offset);
      const measure = document.createRange();
      measure.selectNodeContents(run);
      measure.setEnd(node, offset);
      return boundary(run, measure.toString().length);
    }
    if (node.nodeType === Node.ELEMENT_NODE) {
      // An element offset denotes the gap between its children. The previous
      // leaf is the useful side immediately after an inline image.
      const left = offset && leafInside(node.childNodes[offset - 1], true);
      if (left) return rangeOf(left)[1];
      const right = leafInside(node.childNodes[offset]);
      if (right) return rangeOf(right)[0];
    }
    const block = el.closest("[data-bs]");
    return block ? rangeOf(block)[0] : offset ? source.length : 0;
  }
  function domSignature(selection) {
    return [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
  }
  function capture() {
    if (paintedRevision !== revision || composing || painting) return;
    const selection = document.getSelection();
    if (!selection?.rangeCount || !editor.contains(selection.anchorNode) || !editor.contains(selection.focusNode)) return;
    const signature = domSignature(selection);
    if (lastDOM && signature.every((v, i) => v === lastDOM[i])) return;
    const anchor = fromDOM(selection.anchorNode, selection.anchorOffset);
    const focus = fromDOM(selection.focusNode, selection.focusOffset);
    if (anchor === null || focus === null) return;
    caret = { anchor, focus };
    lastDOM = signature;
    activeRun = asElement(selection.focusNode).closest(runSelector);
    lastCell = asElement(selection.focusNode).closest(cellSelector);
    if (tableExit && !tableExit.node.contains(selection.focusNode)) tableExit = null;
    groupEdits = false;
    emit("editorselection");
  }
  function nativePoint(el, local) {
    if (isObject(el)) {
      const siblings = el.parentNode.childNodes;
      return [el.parentNode, Array.prototype.indexOf.call(siblings, el) + (local > 0 ? 1 : 0)];
    }
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walker.nextNode())) {
      if (local <= node.length) return [node, local];
      local -= node.length;
    }
    return [el, 0];
  }
  function pointFor(pos, preferred) {
    let closest = null;
    let distance = Infinity;
    const runs = preferred ? [preferred] : editor.querySelectorAll(runSelector);
    for (const el of runs) {
      const [s, e] = rangeOf(el);
      const gap = Math.max(s - pos, pos - e, 0);
      if (gap < distance) {
        closest = el;
        distance = gap;
      }
      if (!gap) break;
    }
    if (!closest) return [editor, 0];
    const [s, e] = rangeOf(closest);
    if (isObject(closest)) return nativePoint(closest, pos - s < e - pos ? 0 : 1);
    const map = mapOf(closest);
    let local = clamp(pos - s, 0, e - s);
    if (map) {
      let i = 0;
      while (i + 1 < map.length && Math.abs(map[i + 1] - pos) <= Math.abs(map[i] - pos)) i++;
      local = i;
    }
    return nativePoint(closest, local);
  }
  function restore(preferred, scroll = false) {
    if (composing || paintedRevision !== revision) return;
    const selection = document.getSelection();
    const a = pointFor(caret.anchor, preferred);
    const b = caret.anchor === caret.focus ? a : pointFor(caret.focus);
    selection.setBaseAndExtent(a[0], a[1], b[0], b[1]);
    lastDOM = domSignature(selection);
    activeRun = asElement(b[0]).closest(runSelector);
    lastCell = asElement(b[0]).closest(cellSelector);
    if (scroll) {
      const range = selection.getRangeAt(0).cloneRange();
      range.collapse(false);
      const focusElement = asElement(b[0]);
      const caretRect = range.getBoundingClientRect();
      // At an empty line's <br>, a collapsed range has no layout rectangle.
      const rect = caretRect.height ? caretRect : focusElement.getBoundingClientRect();
      revealRect(rect, focusElement);
    }
  }
  function revealRect(rect, element) {
    if (!rect?.height) return;
    const visible = workspace.getBoundingClientRect();
    if (rect.bottom > visible.bottom) workspace.scrollTop += Math.ceil(rect.bottom - visible.bottom);
    else if (rect.top < visible.top) workspace.scrollTop -= Math.ceil(visible.top - rect.top);
    const scroller = element.closest(".table-scroll");
    if (scroller) {
      const bounds = scroller.getBoundingClientRect();
      if (rect.left < bounds.left) scroller.scrollLeft -= Math.ceil(bounds.left - rect.left);
      else if (rect.right > bounds.right) scroller.scrollLeft += Math.ceil(rect.right - bounds.right);
    }
  }
  function canRestore() {
    return !editor.inert && (editor.contains(document.activeElement) || document.activeElement === document.body);
  }
  function paint() {
    clearTimeout(idlePaint);
    idlePaint = null;
    if (renderJob) return renderJob;
    renderJob = (async () => {
      while (parsedRevision !== revision && !composing) {
        const id = revision;
        const snapshot = source;
        let html;
        try {
          html = await window.host("render", { source: snapshot });
        } catch (error) {
          if (id !== revision || composing) continue;
          const literal = document.createElement("span");
          literal.dataset.s = 0;
          literal.dataset.e = snapshot.length;
          literal.style.whiteSpace = "pre-wrap";
          literal.textContent = snapshot;
          html = literal.outerHTML;
          emit("editorerror", String(error));
        }
        // A delayed parse after typing can finish in the middle of a drag.
        // Keep its captured handle and live column layout until release.
        if (columnDrag && id === revision) await new Promise(resolve => { columnDrag.resumePaint = resolve; });
        if (id !== revision || composing) {
          if (idlePaint !== null) break;
          continue;
        }
        capture();
        painting = true;
        try {
          const tableScroll = new Map();
          if (paintedRevision >= 0) {
            for (const wrapper of editor.querySelectorAll(".table-scroll")) {
              if (wrapper.scrollLeft) tableScroll.set(rangeOf(wrapper.firstElementChild)[0], wrapper.scrollLeft);
            }
          }
          editor.innerHTML = html;
          editedRun = null;
          paintedRevision = parsedRevision = id;
          tableExit = null;
          for (const [start, left] of tableScroll) {
            const table = editor.querySelector('table[data-bs="' + start + '"]');
            if (table) table.parentElement.scrollLeft = left;
          }
          if (canRestore()) restore(null, id !== resizeRevision);
          if (taskFocus !== null) {
            const checkbox = editor.querySelector('input[type="checkbox"][data-s="' + taskFocus + '"]');
            checkbox?.focus({ preventScroll: true });
            taskFocus = null;
          }
          emit("editorrender");
          emit("editorselection");
        } finally {
          painting = false;
        }
      }
    })().finally(() => {
      renderJob = null;
      if (!composing && parsedRevision !== revision && idlePaint === null) paint();
    });
    return renderJob;
  }
  function newLineAt(pos) {
    const next = source.indexOf("\n", pos);
    const prev = source.lastIndexOf("\n", pos - 1);
    const eol = next === -1 ? prev : next;
    return eol > 0 && source[eol - 1] === "\r" ? "\r\n" : "\n";
  }
  function lineAt(pos) {
    const start = pos === 0 ? 0 : source.lastIndexOf("\n", pos - 1) + 1;
    const next = source.indexOf("\n", pos);
    const end = next < 0 ? source.length : (source[next - 1] === "\r" ? next - 1 : next);
    return { start, end, text: source.slice(start, end) };
  }
  function notifyEdit() {
    revision++;
    emit("editorchange");
    paint();
  }
  function canPaintText(start, end, text, kind) {
    // For ordinary typing in a large guide, paint the active plain-text run
    // now, then validate the projection after typing pauses. All caret and
    // command reads translate old coordinates through this single changed run.
    if (source.length < 65536 || kind !== "type" || !/^[\p{L}\p{N} ]+$/u.test(text)) return false;
    if (paintedRevision !== revision || !activeRun?.isConnected || activeRun.dataset.map ||
        activeRun.childNodes.length !== 1 || activeRun.firstChild.nodeType !== Node.TEXT_NODE ||
        (editedRun && editedRun.element !== activeRun)) return false;
    if (activeRun.closest("a,code,pre,.literal")) return false;
    const [s, e] = rangeOf(activeRun);
    return start >= s && end <= e && (end === start || !/[\r\n]/.test(source.slice(start, end)));
  }
  function patch(start, end, text, after, kind = "") {
    if (start > end || start < 0 || end > source.length) return;
    const removed = source.slice(start, end);
    if (text === removed) {
      if (after) {
        caret = after;
        restore();
      }
      return;
    }
    const liveText = canPaintText(start, end, text, kind);
    const before = { ...caret };
    const place = start + text.length;
    caret = after ?? { anchor: place, focus: place };
    const now = performance.now();
    const prev = undo[undo.length - 1];
    const merge = groupEdits && kind === "type" && !removed && prev?.kind === kind &&
      now - prev.time < 900 && prev.start + prev.text.length === start;
    if (merge) {
      prev.text += text;
      prev.after = caret;
      prev.time = now;
    } else {
      undo.push({ start, removed, text, before, after: caret, kind, time: now });
    }
    historyBytes += (removed.length + text.length) * 2;
    while ((historyBytes > historyBudget || undo.length > 2000) && undo.length > 1) {
      const old = undo.shift();
      historyBytes -= (old.removed.length + old.text.length) * 2;
    }
    groupEdits = kind === "type";
    redo.length = 0;
    source = source.slice(0, start) + text + source.slice(end);
    tableExit = null;
    if (liveText) {
      const el = activeRun;
      const [oldStart, oldEnd] = rangeOf(el);
      editedRun ??= { element: el, start: oldStart, originalEnd: oldEnd, end: oldEnd };
      el.firstChild.replaceData(start - oldStart, end - start, text);
      editedRun.end += text.length - removed.length;
      paintedRevision = ++revision;
      restore(el, true);
      clearTimeout(idlePaint);
      idlePaint = setTimeout(paint, 180);
      emit("editorchange");
      return;
    }
    notifyEdit();
  }
  function moveHistory(backward) {
    const entry = (backward ? undo : redo).pop();
    if (!entry) return;
    const from = backward ? entry.text : entry.removed;
    const to = backward ? entry.removed : entry.text;
    source = source.slice(0, entry.start) + to + source.slice(entry.start + from.length);
    caret = backward ? entry.before : entry.after;
    (backward ? redo : undo).push(entry);
    historyBytes += (backward ? -2 : 2) * (entry.removed.length + entry.text.length);
    groupEdits = false;
    lastCell = null;
    notifyEdit();
  }
  function outsideTable() {
    if (tableExit) return tableExit;
    const blank = activeRun?.closest("p.blank");
    const prev = blank?.previousElementSibling;
    if (!prev || !prev.matches("table,.table-wrap") || paintedRevision !== revision) return null;
    const table = prev.matches("table") ? prev : prev.querySelector("table");
    const previousRow = table?.rows[table.rows.length - 1];
    if (!previousRow) return null;
    const line = lineAt(rangeOf(previousRow)[0]);
    const breaks = source.slice(line.end, caret.focus).match(/\n/g)?.length || 0;
    if (breaks !== 1) return null;
    const nl = newLineAt(caret.focus);
    return { before: nl, after: caret.focus < source.length ? nl : "" };
  }
  function replaceAcrossRuns(value, kind = "") {
    const [s, e] = bounds();
    if (s === e || (s === 0 && e === source.length) || paintedRevision !== revision) return false;
    const selection = document.getSelection();
    const anchor = asElement(selection?.anchorNode), focus = asElement(selection?.focusNode);
    const first = anchor?.closest(cellSelector), last = focus?.closest(cellSelector);
    let roots;
    if (first !== last) {
      if (!first || !last || first.closest("table") !== last.closest("table")) return false;
      // Preserve the grid and the source between selected cell contents.
      const cells = Array.from(first.closest("table").querySelectorAll(cellSelector));
      const a = cells.indexOf(first), b = cells.indexOf(last);
      roots = cells.slice(Math.min(a, b), Math.max(a, b) + 1);
      kind = "";
    } else {
      const a = anchor?.closest(runSelector), b = focus?.closest(runSelector);
      if (!a || !b || a === b) return false;
      const selector = "p,h1,h2,h3,h4,h5,h6,li,pre,th,td";
      const block = a.closest(selector);
      if (!block || block !== b.closest(selector)) return false;
      // Replacing words inside a shared inline style keeps that style.
      // Deletion also removes any enclosing styles left completely empty.
      const common = asElement(selection.getRangeAt(0).commonAncestorContainer);
      roots = value ? common.children : [block];
    }
    if (first) value = value.replace(/\|/g, "\\|").replace(/\r\n|\r|\n/g, " ");
    const changes = [];
    function collect(el) {
      if (el.matches(runSelector)) {
        const [start, end] = rangeOf(el);
        if (end > s && start < e) changes.push([Math.max(start, s), Math.min(end, e)]);
        return;
      }
      if (el.matches("strong,em,del,a,code") && el.hasAttribute("data-bs")) {
        const left = leafInside(el), right = leafInside(el, true);
        if (left && right && s <= rangeOf(left)[0] && e >= rangeOf(right)[1]) {
          changes.push(rangeOf(el));
          return;
        }
      }
      for (const child of el.children) collect(child);
    }
    for (const root of roots) collect(root);
    if (!changes.length) return false;
    const start = changes[0][0];
    let cursor = start;
    let text = value;
    for (const [left, right] of changes) {
      text += source.slice(cursor, left);
      cursor = right;
    }
    const pos = start + value.length;
    patch(start, cursor, text, { anchor: pos, focus: pos }, kind);
    return true;
  }
  function insert(text, kind = "") {
    const [s, e] = bounds();
    const nl = newLineAt(s);
    text = text.replace(/\r\n|\r|\n/g, nl);
    if (s !== e && replaceAcrossRuns(text, kind)) return;
    const outside = outsideTable();
    if (outside) {
      const { before, after } = outside;
      const end = s + before.length + text.length;
      return patch(s, e, before + text + after, { anchor: end, focus: end });
    }
    if (lastCell && s === e && paintedRevision === revision && lastCell.dataset.pad) {
      text = String(lastCell.dataset.prefix ?? "") + "| ".repeat(Number(lastCell.dataset.extra || 0)) +
        text.replace(/\|/g, "\\|");
    } else if (lastCell && lineAt(s).start === lineAt(e).start) {
      text = text.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
    }
    patch(s, e, text, null, kind);
  }
  function keyEnter(soft) {
    const [s, e] = bounds();
    if (tableExit) return insert("");
    if (lastCell) return moveCell(1);
    const line = lineAt(s);
    const nl = newLineAt(s);
    if (activeRun?.closest("pre") || soft) return patch(s, e, soft && !activeRun?.closest("pre") ? "  " + nl : nl);
    const item = /^(\s*(?:>\s*)*)([-+*]|\d+[.)])([ \t]+|$)(\[[ xX]\][ \t]+)?/.exec(line.text);
    if (item) {
      const prefix = item[0];
      if (!line.text.slice(prefix.length).trim()) {
        // Separate the new paragraph on both sides so typing here also
        // preserves any later list item and its original marker.
        const before = line.start && lineAt(line.start - 1).text.trim() ? nl : "";
        const end = Math.max(line.end, e);
        const rest = source.slice(end);
        let after = "";
        if (rest && !/^\r?\n/.test(rest)) after = nl + nl;
        else if (/^\r?\n[ \t]*\S/.test(rest)) after = nl;
        const pos = line.start + before.length;
        return patch(line.start, end, before + after, { anchor: pos, focus: pos });
      }
      const marker = /^\d/.test(item[2]) ? String(parseInt(item[2], 10) + 1) + item[2].slice(-1) : item[2];
      return patch(s, e, nl + item[1] + marker + item[3] + (item[4] ? "[ ] " : ""));
    }
    const quote = /^(\s*(?:>\s*)+)/.exec(line.text);
    if (quote) {
      if (!line.text.slice(quote[0].length).trim()) return patch(line.start, e, "");
      return patch(s, e, nl + quote[0]);
    }
    // At a heading boundary a single newline begins a normal paragraph.
    const sep = !line.text || /^ {0,3}#{1,6}\s/.test(line.text) ? nl : nl + nl;
    patch(s, e, sep);
  }
  function segmentBoundary(pos, backwards, word) {
    const chunk = backwards ? source.slice(0, pos) : source.slice(pos);
    if (!chunk) return pos;
    if (word) {
      const match = backwards ? chunk.match(/(?:[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]|\s+)$/u)
        : chunk.match(/^(?:[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]|\s+)/u);
      if (match) return pos + (backwards ? -1 : 1) * match[0].length;
    }
    const segments = graphemes.segment(chunk);
    const part = segments.containing(backwards ? chunk.length - 1 : 0);
    return pos + (backwards ? -1 : 1) * part.segment.length;
  }
  function deleteText(backwards, word = false, targetRange = null) {
    let [s, e] = bounds();
    if (s !== e && replaceAcrossRuns("")) return;
    if (s !== e) return patch(s, e, "");
    if (tableExit) return;
    if (paintedRevision === revision && targetRange &&
        editor.contains(targetRange.startContainer) && editor.contains(targetRange.endContainer)) {
      const a = fromDOM(targetRange.startContainer, targetRange.startOffset);
      const b = fromDOM(targetRange.endContainer, targetRange.endOffset);
      const startCell = asElement(targetRange.startContainer).closest(cellSelector);
      const endCell = asElement(targetRange.endContainer).closest(cellSelector);
      if (lastCell && (startCell !== lastCell || endCell !== lastCell)) return;
      if (a !== null && b !== null && a < b && (!lastCell || startCell === endCell)) return patch(a, b, "");
    }
    if (lastCell && paintedRevision === revision) {
      const first = leafInside(lastCell);
      const last = leafInside(lastCell, true);
      if ((backwards && first && s <= rangeOf(first)[0]) || (!backwards && last && e >= rangeOf(last)[1])) return;
    }
    if (backwards) s = segmentBoundary(s, true, word);
    else e = segmentBoundary(e, false, word);
    if (s < e) patch(s, e, "");
  }
  function selectRun(run, end) {
    if (!run) return;
    const pos = rangeOf(run)[end ? 1 : 0];
    caret = { anchor: pos, focus: pos };
    groupEdits = false;
    restore(run, true);
    emit("editorselection");
  }
  function moveCell(direction) {
    const cell = lastCell;
    if (!cell || !cell.isConnected || paintedRevision !== revision) return;
    const table = cell.closest("table");
    const cells = Array.from(table.querySelectorAll(cellSelector));
    const target = cells[cells.indexOf(cell) + direction];
    if (target) return selectRun(leafInside(target), false);
    const runs = Array.from(editor.querySelectorAll(runSelector));
    const idx = runs.indexOf(direction > 0 ? leafInside(table, true) : leafInside(table));
    const outside = runs[idx + direction];
    if (outside) return selectRun(outside, direction < 0);
    // A table at the very start/end has no surrounding block yet. Create a
    // visual insertion point; moving the caret alone must leave the file clean.
    const afterTable = direction > 0;
    const nl = newLineAt(afterTable ? source.length : 0);
    const pos = afterTable ? source.length : 0;
    const paragraph = document.createElement("p");
    const empty = document.createElement("span");
    empty.dataset.s = empty.dataset.e = String(afterTable && editedRun ? pos - editedRun.end + editedRun.originalEnd : pos);
    empty.append(document.createElement("br"));
    paragraph.append(empty);
    const container = table.closest(".table-wrap") || table;
    if (afterTable) container.after(paragraph); else container.before(paragraph);
    tableExit = {
      node: paragraph,
      before: afterTable ? (source.endsWith("\n") ? nl : nl + nl) : "",
      after: afterTable ? "" : nl + nl
    };
    selectRun(empty, false);
  }
  function wrap(mark, options = {}) {
    const [s, e] = bounds();
    const selected = source.slice(s, e);
    const parent = activeRun?.closest(options.tag || "never-match");
    const word = options.empty ?? "";
    const n = mark.length;
    // Inspect the projected element as well as its delimiters. A star next to
    // a selection in strong text is not an existing italic style.
    if (parent?.hasAttribute("data-bs")) {
      const [a, b] = rangeOf(parent);
      const opening = source.slice(a, a + n);
      if ((opening === mark || (mark.startsWith("*") && opening === "_".repeat(n))) &&
          source.slice(b - n, b) === opening &&
          (s === e || (s === a + n && e === b - n))) {
        return patch(a, b, source.slice(a + n, b - n), {
          anchor: clamp(s - n, a, b - 2 * n), focus: clamp(e - n, a, b - 2 * n)
        });
      }
    }
    const content = selected || word;
    patch(s, e, mark + content + mark, { anchor: s + n, focus: s + n + content.length });
  }
  function changeLines(prefix, replacing) {
    const [s, e] = bounds();
    const first = lineAt(s);
    const last = lineAt(e > s && source[e - 1] === "\n" ? e - 1 : e);
    const original = source.slice(first.start, last.end);
    const matches = text => replacing?.exec(text)?.[0] || "";
    const nl = /(\r\n|\n|\r)/;
    const parts = original.split(nl);
    let shiftFirst = 0;
    for (let i = 0; i < parts.length; i += 2) {
      const old = matches(parts[i]);
      const next = typeof prefix === "function" ? prefix(i / 2) : prefix;
      parts[i] = next + parts[i].slice(old.length);
      if (!i) shiftFirst = next.length - old.length;
    }
    const result = parts.join("");
    const start = Math.max(first.start, s + shiftFirst);
    const finish = s === e ? start : Math.max(start, e + result.length - original.length);
    patch(first.start, last.end, result, { anchor: start, focus: finish });
  }
  function block(text, anchorOffset, focusOffset = anchorOffset) {
    const [s, e] = bounds();
    const nl = newLineAt(s);
    const prefix = s && !source.slice(0, s).endsWith(nl + nl)
      ? (source.slice(0, s).endsWith(nl) ? nl : nl + nl) : "";
    const suffix = e < source.length && !source.slice(e).startsWith(nl + nl)
      ? (source.slice(e).startsWith(nl) ? nl : nl + nl) : "";
    patch(s, e, prefix + text + suffix, {
      anchor: s + prefix.length + anchorOffset,
      focus: s + prefix.length + focusOffset
    });
  }
  function addTable(rows, cols) {
    rows = clamp(Math.trunc(Number(rows)) || 2, 1, 100);
    cols = clamp(Math.trunc(Number(cols)) || 2, 1, 32);
    const row = value => "| " + Array.from({ length: cols }, (_, i) => value(i)).join(" | ") + " |";
    const headings = row(i => "Column " + (i + 1));
    const lines = [headings, row(() => "---")];
    for (let i = 0; i < rows; i++) lines.push(row(() => ""));
    block(lines.join(newLineAt(caret.focus)), 2, 10);
  }
  function addRow() {
    const cell = lastCell;
    if (!cell?.isConnected || paintedRevision !== revision) return;
    const tr = cell.closest("tr");
    const table = cell.closest("table");
    const cols = table.rows[0].cells.length;
    const rowStart = rangeOf(tr)[0];
    const originalLine = lineAt(rowStart);
    const delimiterLine = tr.querySelector("th") ? lineAt(source.indexOf("\n", originalLine.end) + 1) : originalLine;
    const nl = newLineAt(delimiterLine.end);
    const indentation = originalLine.text.match(/^\s*(?:>\s*)*/)[0];
    const text = indentation + "| " + Array(cols).fill("").join(" | ") + " |";
    const target = delimiterLine.end + nl.length + indentation.length + 2 + cell.cellIndex * 3;
    patch(delimiterLine.end, delimiterLine.end, nl + text, { anchor: target, focus: target });
  }
  function columnWidths(table) {
    // Round absolute boundaries so a fractional pixel per column cannot
    // accumulate into a large shift at the far end of a wide table.
    const cells = table.rows[0].cells;
    const left = cells[0].getBoundingClientRect().left;
    let previous = 0;
    return Array.from(cells, cell => {
      const edge = Math.round(cell.getBoundingClientRect().right - left);
      const width = edge - previous;
      previous = edge;
      return width;
    });
  }
  function writeWidths(table, widths) {
    const start = shifted(Number(table.dataset.widthStart));
    const end = shifted(Number(table.dataset.widthEnd));
    const marker = widths ? " <!-- meditor-widths: " + widths.join(",") + " -->" : "";
    const after = remapSelection(caret, [{ start, remove: end - start, insert: marker }]);
    resizeRevision = revision + 1;
    patch(start, end, marker, after);
  }
  function changeColumn(column, width) {
    if (!column || column.revision !== revision || paintedRevision !== revision) return;
    // A parse can replace the menu's original cell while the dialog is open.
    const table = Array.from(editor.querySelectorAll("table")).find(t => rangeOf(t)[0] === column.start);
    if (!table) return;
    if (width === null) return writeWidths(table, null);
    if (!Number.isInteger(width)) return;
    const widths = columnWidths(table);
    width = clamp(width, 48, 4096);
    if (width === widths[column.index]) return;
    widths[column.index] = width;
    writeWidths(table, widths);
  }
  function setTableLayout(table, widths) {
    table.classList.toggle("sized", !!widths);
    const cols = table.querySelectorAll("col");
    cols.forEach((col, i) => { col.style.width = widths ? widths[i] + "px" : ""; });
    // The outer table has a one-pixel border on each side.
    table.style.width = widths ? (widths.reduce((sum, w) => sum + w, 2)) + "px" : "";
  }
  function startColumnDrag(event) {
    groupEdits = false;
    const cell = event.target;
    if (!cell.matches("th") || event.button !== 0 || !event.isPrimary) return;
    const edge = cell.getBoundingClientRect().right - event.clientX;
    if (edge < 0 || edge > parseFloat(getComputedStyle(cell).getPropertyValue("--resize-hit-width"))) return;
    event.preventDefault();
    if (columnDrag || composing || paintedRevision !== revision || editor.inert) return;
    capture();
    const table = cell.closest("table");
    const widths = columnWidths(table);
    const index = cell.cellIndex;
    columnDrag = {
      table, index, widths, cell, pointer: event.pointerId, x: event.clientX,
      scroll: table.parentElement.scrollLeft, wasSized: table.classList.contains("sized"),
      col: table.querySelectorAll("col")[index], width: widths[index],
      total: widths.reduce((sum, w) => sum + w, 2), preview: false
    };
    editor.setPointerCapture(event.pointerId);
    if (event.pointerType === "touch") {
      // The generated grip shares its header's touch target. Suppress panning
      // for this gesture while leaving the rest of the header scrollable.
      cell.addEventListener("touchstart", touch => touch.preventDefault(), { once: true, passive: false });
    }
    cell.classList.add("resizing");
    editor.classList.add("resizing-column");
  }
  function previewColumnDrag(event) {
    const drag = columnDrag;
    if (!drag || drag.pointer !== event.pointerId) return;
    const delta = event.clientX - drag.x;
    if (!drag.preview && Math.abs(delta) < 3) return;
    const initial = drag.widths[drag.index];
    const width = clamp(Math.round(initial + delta), 48, 4096);
    if (width === drag.width) return;
    if (!drag.preview) setTableLayout(drag.table, drag.widths);
    drag.preview = true;
    drag.width = width;
    drag.col.style.width = width + "px";
    drag.table.style.width = (drag.total + width - initial) + "px";
  }
  function finishColumnDrag(commit) {
    const drag = columnDrag;
    if (!drag) return;
    columnDrag = null;
    drag.resumePaint?.();
    if (editor.hasPointerCapture(drag.pointer)) editor.releasePointerCapture(drag.pointer);
    drag.cell.classList.remove("resizing");
    editor.classList.remove("resizing-column");
    if (!drag.preview) return;
    if (commit && drag.width !== drag.widths[drag.index] && paintedRevision === revision) {
      drag.widths[drag.index] = drag.width;
      writeWidths(drag.table, drag.widths);
    } else {
      setTableLayout(drag.table, drag.wasSized ? drag.widths : null);
      drag.table.parentElement.scrollLeft = drag.scroll;
    }
  }
  function linkText(value) {
    return value.replace(/[\\[\]]/g, c => "\\" + c).replace(/\r?\n/g, " ");
  }
  function destination(value) {
    return String(value || "").replace(/[\s()<>\u0000-\u001f]/g, c =>
      "%" + c.codePointAt(0).toString(16).padStart(2, "0").toUpperCase());
  }
  function markdownObject(kind, opts) {
    const [s, e] = bounds();
    const start = opts.start ?? s;
    const end = opts.end ?? e;
    const url = destination(kind === "image" ? opts.src : opts.url);
    const label = linkText(String(kind === "image" ? opts.alt || "" : opts.text ?? source.slice(start, end)));
    let syntax = (kind === "image" ? "!" : "") + "[" + label + "](" + url + ")";
    if (lastCell) syntax = syntax.replace(/\|/g, "\\|");
    const outside = outsideTable();
    if (outside && start === end) {
      const pos = start + outside.before.length + syntax.length;
      return patch(start, end, outside.before + syntax + outside.after, { anchor: pos, focus: pos });
    }
    patch(start, end, syntax);
  }
  function context(targetCell) {
    capture();
    const [s, e] = bounds();
    function find(selector, atomic) {
      const active = activeRun?.closest(selector);
      if (active && active.isConnected) return active;
      return Array.from(editor.querySelectorAll(selector)).find(el => {
        const [from, to] = rangeOf(el);
        return atomic ? s === from && e === to : s >= from && e <= to;
      });
    }
    const a = find("a[data-href]", false);
    const img = find("[data-image]", true);
    const selected = paintedRevision === revision && editor.contains(document.getSelection()?.anchorNode)
      ? document.getSelection().toString() : source.slice(s, e);
    const cell = targetCell ?? lastCell;
    const table = cell?.isConnected && paintedRevision === revision ? cell.closest("table") : null;
    return {
      inTable: !!table, selectedText: selected, canUndo: !!undo.length, canRedo: !!redo.length,
      column: table ? { start: rangeOf(table)[0], revision, index: cell.cellIndex,
        width: columnWidths(table)[cell.cellIndex], sized: table.classList.contains("sized") } : null,
      link: a ? { text: a.textContent, url: a.dataset.href, start: rangeOf(a)[0], end: rangeOf(a)[1] } : null,
      image: img ? { alt: img.getAttribute("alt") || "", src: img.dataset.image, start: rangeOf(img)[0], end: rangeOf(img)[1] } : null
    };
  }
  function command(name, opts = {}) {
    // The shell intentionally keeps the surface inert while a confirmed
    // dialog command is being applied, so only UI events are blocked there.
    if (composing) return;
    capture();
    groupEdits = false;
    switch (name) {
      case "undo": return moveHistory(true);
      case "redo": return moveHistory(false);
      case "selectAll": return setSelection(0, source.length);
      case "bold": return wrap("**", { empty: "bold", tag: "strong" });
      case "italic": return wrap("*", { empty: "italic", tag: "em" });
      case "strike": return wrap("~~", { empty: "text", tag: "del" });
      case "code": return wrap("\x60", { empty: "code", tag: "code" });
      case "heading": return changeLines("#".repeat(clamp(Number(opts.level) || 1, 1, 6)) + " ", /^ {0,3}#{1,6}\s+/);
      case "paragraph": return changeLines("", /^ {0,3}(?:#{1,6}|>|[-+*]|\d+[.)])\s+/);
      case "quote": return changeLines("> ", /^> ?/);
      case "bulletList": return changeLines("- ", /^ {0,3}(?:[-+*]|\d+[.)])\s+(?:\[[ xX]\] )?/);
      case "orderedList": return changeLines(i => i + 1 + ". ", /^ {0,3}(?:[-+*]|\d+[.)])\s+(?:\[[ xX]\] )?/);
      case "taskList": return changeLines("- [ ] ", /^ {0,3}(?:[-+*]|\d+[.)])\s+(?:\[[ xX]\] )?/);
      case "codeBlock": {
        const [s, e] = bounds();
        const content = source.slice(s, e);
        const marks = content.match(/\x60+/g) || [];
        const fence = "\x60".repeat(Math.max(3, ...marks.map(mark => mark.length + 1)));
        const nl = newLineAt(s);
        return block(fence + nl + content + nl + fence, fence.length + nl.length, fence.length + nl.length + content.length);
      }
      case "rule": return block("---", 3);
      case "table": return addTable(opts.rows, opts.cols);
      case "rowBelow": return addRow();
      case "columnWidth": return changeColumn(opts.column, opts.width);
      case "resetTableWidths": return changeColumn(opts.column, null);
      case "link": case "image": return markdownObject(name, opts);
      case "insertText": return insert(String(opts.text ?? ""));
    }
  }
  function setSelection(anchor, focus = anchor) {
    const same = caret.anchor === anchor && caret.focus === focus;
    caret = { anchor: clamp(anchor, 0, source.length), focus: clamp(focus, 0, source.length) };
    groupEdits = false;
    restore(same && caret.anchor === caret.focus && activeRun?.isConnected ? activeRun : null, true);
    emit("editorselection");
  }
  function load(value) {
    finishColumnDrag(false);
    composing = null;
    editedRun = null;
    paintedRevision = -1;
    source = String(value ?? "");
    undo.length = redo.length = 0;
    historyBytes = 0;
    groupEdits = false;
    caret = { anchor: 0, focus: 0 };
    lastDOM = activeRun = lastCell = tableExit = null;
    taskFocus = null;
    editor.scrollTop = 0;
    revision++;
    return paint();
  }
  function getSaveHistory() {
    function steps(stack, backward) {
      return [...stack].reverse().map(entry => ({
        start: entry.start,
        remove: (backward ? entry.text : entry.removed).length,
        insert: backward ? entry.removed : entry.text
      }));
    }
    return { undo: steps(undo, true), redo: steps(redo, false) };
  }
  function replaceSpans(original, patches) {
    let start = 0;
    const pieces = [];
    for (const patch of patches) {
      if (patch.start < start || patch.start + patch.remove > original.length) {
        throw new Error("Image path outside original document");
      }
      pieces.push(original.slice(start, patch.start), patch.insert);
      start = patch.start + patch.remove;
    }
    pieces.push(original.slice(start));
    return pieces.join("");
  }
  function remapSelection(original, patches) {
    function translate(pos) {
      let shift = 0;
      for (const patch of patches) {
        if (pos <= patch.start) break;
        if (pos < patch.start + patch.remove) {
          return patch.start + shift + Math.min(pos - patch.start, patch.insert.length);
        }
        shift += patch.insert.length - patch.remove;
      }
      return pos + shift;
    }
    return { anchor: translate(original.anchor), focus: translate(original.focus) };
  }
  function difference(from, to) {
    let start = 0;
    while (start < Math.min(from.length, to.length) && from[start] === to[start]) start++;
    let oldEnd = from.length, newEnd = to.length;
    while (oldEnd > start && newEnd > start && from[oldEnd - 1] === to[newEnd - 1]) {
      oldEnd--;
      newEnd--;
    }
    return { start, removed: from.slice(start, oldEnd), text: to.slice(start, newEnd) };
  }
  function rebaseHistory(stack, lists, currentPatches, saved, backward) {
    if (stack.length !== lists.length) throw new Error("History changed during save");
    let prior = source, relocated = saved, patches = currentPatches;
    const updated = [];
    for (let i = stack.length - 1; i >= 0; i--) {
      const old = stack[i];
      const from = backward ? old.text : old.removed;
      const to = backward ? old.removed : old.text;
      const next = prior.slice(0, old.start) + to + prior.slice(old.start + from.length);
      const nextPatches = lists[stack.length - 1 - i];
      const relocatedNext = replaceSpans(next, nextPatches);
      const delta = backward ? difference(relocatedNext, relocated) : difference(relocated, relocatedNext);
      updated.push({
        ...delta, kind: "", time: 0,
        before: remapSelection(old.before, backward ? nextPatches : patches),
        after: remapSelection(old.after, backward ? patches : nextPatches)
      });
      prior = next;
      relocated = relocatedNext;
      patches = nextPatches;
    }
    return updated.reverse();
  }
  function applySavedSource(value, rebase = null) {
    const saved = String(value);
    if (rebase) {
      capture();
      const previous = rebaseHistory(undo, rebase.undo, rebase.current, saved, true);
      const next = rebaseHistory(redo, rebase.redo, rebase.current, saved, false);
      caret = remapSelection(caret, rebase.current);
      undo.splice(0, undo.length, ...previous);
      redo.splice(0, redo.length, ...next);
      historyBytes = undo.reduce((sum, item) => sum + 2 * (item.removed.length + item.text.length), 0);
      groupEdits = false;
      source = saved;
      revision++;
      return paint();
    }
    if (source === saved) return paint();
    // A changed image destination is a source rewrite performed by storage.
    // Keep the caret on its line. Old positional inverses cannot safely be
    // replayed after such a rewrite; begin history from the committed bytes.
    capture();
    const current = source;
    function relocate(pos) {
      const before = current.slice(0, pos);
      const rows = before.split("\n");
      const oldLine = lineAt(pos);
      const nextLines = saved.split("\n");
      const lineIndex = Math.min(rows.length - 1, nextLines.length - 1);
      const nextLine = nextLines[lineIndex].replace(/\r$/, "");
      let head = 0;
      while (head < oldLine.text.length && head < nextLine.length &&
          oldLine.text[head] === nextLine[head]) head++;
      let tail = 0;
      while (tail < oldLine.text.length - head && tail < nextLine.length - head &&
          oldLine.text.at(-tail - 1) === nextLine.at(-tail - 1)) tail++;
      const col = pos - oldLine.start;
      const moved = col <= head ? col : col >= oldLine.text.length - tail
        ? nextLine.length - (oldLine.text.length - col) : head;
      return nextLines.slice(0, lineIndex).reduce((n, line) => n + line.length + 1, 0) +
        clamp(moved, 0, nextLine.length);
    }
    const selection = { anchor: relocate(caret.anchor), focus: relocate(caret.focus) };
    const done = load(saved);
    caret = selection;
    return done;
  }
  function focus() {
    editor.focus({ preventScroll: true });
    restore(caret.anchor === caret.focus && activeRun?.isConnected ? activeRun : null, true);
  }
  document.addEventListener("selectionchange", capture);
  editor.addEventListener("pointerdown", startColumnDrag);
  editor.addEventListener("pointermove", previewColumnDrag);
  editor.addEventListener("pointerup", event => {
    if (columnDrag?.pointer !== event.pointerId) return;
    previewColumnDrag(event);
    finishColumnDrag(true);
  });
  for (const name of ["pointercancel", "lostpointercapture"]) {
    editor.addEventListener(name, event => {
      if (columnDrag?.pointer === event.pointerId) finishColumnDrag(false);
    });
  }
  window.addEventListener("blur", () => finishColumnDrag(false));
  document.addEventListener("keydown", event => {
    if (!columnDrag) return;
    finishColumnDrag(false);
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
    }
  }, true);
  editor.addEventListener("pointerup", capture);
  editor.addEventListener("contextmenu", event => {
    const img = event.target.closest("[data-image]");
    if (img) return setSelection(...rangeOf(img));
    const cell = event.target.closest(cellSelector);
    if (!cell || !event.clientX || !event.clientY || paintedRevision !== revision) return;
    const selection = document.getSelection();
    if (!selection.isCollapsed && selection.containsNode(event.target, true)) return;
    const range = document.caretRangeFromPoint(event.clientX, event.clientY);
    if (range && cell.contains(range.startContainer)) {
      selection.removeAllRanges();
      selection.addRange(range);
      capture();
    }
  });
  editor.addEventListener("click", event => {
    const task = event.target.closest("input[type=checkbox][data-s]");
    if (task) {
      event.preventDefault();
      const [s, e] = rangeOf(task);
      const checked = /\[[xX]\]/.test(source.slice(s, e));
      if (event.detail === 0) taskFocus = s;
      patch(s, e, checked ? "[ ]" : "[x]", { ...caret });
      return;
    }
    const img = event.target.closest("[data-image]");
    if (img) {
      const [s, e] = rangeOf(img);
      setSelection(s, e);
    }
    if (event.target.closest("a")) event.preventDefault();
  });
  editor.addEventListener("dblclick", event => {
    if (event.target.closest("[data-image]")) {
      const img = event.target.closest("[data-image]");
      setSelection(...rangeOf(img));
      emit("editorrequest", { action: "editImage" });
    }
  });
  editor.addEventListener("keydown", event => {
    if (event.isComposing || composing) return;
    capture();
    if (event.key === "Tab" && lastCell) {
      event.preventDefault();
      if (paintedRevision === revision) moveCell(event.shiftKey ? -1 : 1);
      else paint().then(() => moveCell(event.shiftKey ? -1 : 1));
    }
    if (paintedRevision === revision && !event.altKey && !event.ctrlKey && !event.metaKey &&
        !event.shiftKey && (event.key === "ArrowRight" || event.key === "ArrowLeft")) {
      const right = event.key === "ArrowRight";
      const [s, e] = bounds();
      const images = editor.querySelectorAll("[data-image]");
      for (const image of images) {
        const [start, end] = rangeOf(image);
        if (s === start && e === end) {
          event.preventDefault();
          setSelection(right ? end : start);
          return;
        }
        if (s === e && (right ? s === start : s === end)) {
          event.preventDefault();
          setSelection(start, end);
          return;
        }
      }
    }
  });
  editor.addEventListener("beforeinput", event => {
    if (composing || event.isComposing) return;
    if (!event.cancelable) return;
    capture();
    event.preventDefault();
    switch (event.inputType) {
      case "insertText": case "insertReplacementText": {
        if (event.inputType === "insertReplacementText") {
          const r = event.getTargetRanges()[0];
          if (r && paintedRevision === revision) {
            const a = fromDOM(r.startContainer, r.startOffset);
            const b = fromDOM(r.endContainer, r.endOffset);
            if (a !== null && b !== null) caret = { anchor: a, focus: b };
          }
        }
        return insert(event.data ?? event.dataTransfer?.getData("text/plain") ?? "", "type");
      }
      case "insertParagraph": return keyEnter(false);
      case "insertLineBreak": return keyEnter(true);
      case "historyUndo": return moveHistory(true);
      case "historyRedo": return moveHistory(false);
      case "formatBold": return command("bold");
      case "formatItalic": return command("italic");
      case "formatStrikeThrough": return command("strike");
      default:
        if (event.inputType.startsWith("delete")) {
          return deleteText(event.inputType.endsWith("Backward"), event.inputType.includes("Word"), event.getTargetRanges()[0]);
        }
    }
  });
  // Keep the OS preedit range and candidate window in the actual focused
  // control. Restore from the authoritative source after a cancel or commit.
  editor.addEventListener("compositionstart", () => {
    capture();
    composing = { ...caret };
  });
  editor.addEventListener("compositionend", event => {
    if (!composing) return;
    caret = composing;
    composing = null;
    paintedRevision = parsedRevision = -1;
    if (event.data) insert(event.data, "ime");
    paint();
  });
  editor.addEventListener("paste", event => {
    event.preventDefault();
    capture();
    const text = event.clipboardData?.getData("text/plain");
    if (text) insert(text);
  });
  editor.addEventListener("cut", event => {
    capture();
    const [s, e] = bounds();
    if (s === e || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", source.slice(s, e));
    if (!replaceAcrossRuns("")) patch(s, e, "");
  });
  editor.addEventListener("dragover", event => event.preventDefault());
  editor.addEventListener("drop", event => {
    event.preventDefault();
    const text = event.dataTransfer?.getData("text/plain");
    if (!text || event.dataTransfer.files.length) return;
    const range = document.caretRangeFromPoint(event.clientX, event.clientY);
    if (range && editor.contains(range.startContainer)) {
      const pos = fromDOM(range.startContainer, range.startOffset);
      if (pos !== null) setSelection(pos);
    }
    insert(text);
  });
  window.editorAPI = {
    load, applySavedSource, getSaveHistory, getSource: () => source, getContext: context, command, focus, setSelection,
    isPainted: () => paintedRevision === revision && !composing,
    sourceOffset: fromDOM,
    revealRange(range) { revealRect(range.getClientRects()[0], asElement(range.startContainer)); },
    getSelection() { capture(); return { ...caret }; },
    async whenRendered() {
      while (!composing && parsedRevision !== revision) await paint();
      if (renderJob) await renderJob;
    }
  };
})();
