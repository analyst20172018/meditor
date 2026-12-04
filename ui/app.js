(() => {
  "use strict";
  const $ = id => document.getElementById(id);
  const editor = window.editorAPI;
  const surface = $("editor"), popup = $("popup"), dialog = $("dialog");
  const findBar = $("find-bar"), findQuery = $("find-query");
  let saved = "", file = "", busy = false, menuName = "", menuButton = null;
  let currentTitle = "", noticeTimer;
  const images = new Map();
  let cachedChars = 0;
  const imageBudget = 24 * 1024 * 1024;
  const forgetImages = () => { images.clear(); cachedChars = 0; };
  const baseName = path => path.split(/[\\/]/).pop() || "Untitled";

  function updateState() {
    const source = editor.getSource();
    const dirty = source !== saved;
    const state = dirty ? "Unsaved changes" : file ? "Saved" : "New document";
    $("filename").textContent = baseName(file);
    $("filename").title = file;
    if ($("state").textContent !== state) $("state").textContent = state;
    surface.dataset.empty = String(!source);
    const title = baseName(file) + " — " + state + " — MEditor";
    if (currentTitle !== title) {
      currentTitle = document.title = title;
      window.host("title", {title}).catch(showNotice);
    }
  }
  function showNotice(message) {
    $("notice").textContent = message.message || String(message);
    $("notice").hidden = false;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => { $("notice").hidden = true; }, 6500);
  }
  function imageData(src) {
    if (images.has(src)) return images.get(src).promise;
    const entry = {size:0};
    entry.promise = window.host("image", {src}).catch(() => null).then(uri => {
      if (images.get(src) !== entry) return uri;
      entry.size = uri?.length || 0;
      cachedChars += entry.size;
      for (const [key, old] of images) {
        if (cachedChars <= imageBudget) break;
        if (old.size) { images.delete(key); cachedChars -= old.size; }
      }
      return uri;
    });
    images.set(src, entry); return entry.promise;
  }
  function missingImage(img) {
    if (!img.isConnected) return;
    const el = make("span");
    for (const attr of img.attributes) {
      if (["data-image","data-s","data-e","alt","contenteditable"].includes(attr.name)) el.setAttribute(attr.name,attr.value);
    }
    el.className = "missing"; el.setAttribute("role","group");
    el.setAttribute("aria-label",img.alt || "Unavailable image");
    const path = make("span",img.dataset.image);
    path.className = "missing-path";
    const locate = make("button","Locate image…"); locate.type = "button";
    locate.dataset.locate = "";
    el.append(make("strong",img.alt || "Unavailable image"),path,locate);
    img.replaceWith(el);
  }
  const visibleImages = new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const img = entry.target;
      visibleImages.unobserve(img);
      imageData(img.dataset.image).then(uri => {
        if (!img.isConnected) return;
        if (uri) { img.onerror = () => missingImage(img); img.src = uri; }
        else missingImage(img);
      });
    }
  }, {root:$("workspace"), rootMargin:"300px 0px"});
  function watchImages(refresh = false) {
    if (refresh) {
      for (const placeholder of surface.querySelectorAll(".missing[data-image]")) {
        const img = make("img");
        for (const name of ["data-image","data-s","data-e","alt","contenteditable"]) {
          img.setAttribute(name,placeholder.getAttribute(name) || "");
        }
        placeholder.replaceWith(img);
      }
    }
    visibleImages.disconnect();
    const selector = refresh ? "img[data-image]" : "img[data-image]:not([src])";
    for (const img of surface.querySelectorAll(selector)) visibleImages.observe(img);
  }
  window.addEventListener("editorrender", () => {
    const count = (surface.innerText.trim().match(/\S+/gu) || []).length;
    $("words").textContent = count.toLocaleString() + (count === 1 ? " word" : " words");
    watchImages();
  });
  window.addEventListener("editorchange", updateState);
  window.addEventListener("editorerror", e => showNotice(e.detail));
  window.addEventListener("editorselection", () => {
    surface.querySelector("[data-active-cell]")?.removeAttribute("data-active-cell");
    const node = getSelection().focusNode;
    const cell = (node?.nodeType === 1 ? node : node?.parentElement)?.closest("th,td");
    if (cell && surface.contains(cell)) cell.setAttribute("data-active-cell", "");
  });

  function make(tag, text) {
    const element = document.createElement(tag);
    if (text !== undefined) element.textContent = text;
    return element;
  }

  let matches = null, matchIndex = 0, matchPosition = 0;
  function currentMatch() {
    return matches?.length ? matches.rangeAt(matchIndex) : null;
  }
  function showMatch(scroll) {
    const range = currentMatch();
    const count = matches?.length || 0;
    const status = range ? (matchIndex + 1) + " of " + count : matches ? "No matches" : "";
    if ($("find-count").textContent !== status) $("find-count").textContent = status;
    $("find-previous").disabled = $("find-next").disabled = !count;
    if (range) {
      matchPosition = editor.sourceOffset(range.startContainer, range.startOffset);
      const current = new Highlight(range);
      current.priority = 1;
      CSS.highlights.set("find-current", current);
      if (scroll) editor.revealRange(range);
    } else {
      CSS.highlights.delete("find-current");
    }
  }
  function refreshFind(scroll = false) {
    if (findBar.hidden) return;
    matches = findQuery.value && editor.isPainted() ? window.findTextRanges(surface, findQuery.value) : null;
    CSS.highlights.delete("find-match");
    if (matches?.length) {
      // Start at the current source position, wrapping to the top if necessary.
      let low = 0, high = matches.length;
      while (low < high) {
        const mid = Math.floor((low + high) / 2);
        const range = matches.rangeAt(mid);
        if (editor.sourceOffset(range.startContainer, range.startOffset) < matchPosition) low = mid + 1;
        else high = mid;
      }
      matchIndex = low % matches.length;
      // Keep navigation and the total exact even for very common queries.
      if (matches.length <= 1000) {
        const highlights = new Highlight();
        for (let i = 0; i < matches.length; i++) highlights.add(matches.rangeAt(i));
        CSS.highlights.set("find-match", highlights);
      }
    }
    showMatch(scroll);
  }
  function openFind() {
    if (findBar.hidden || surface.contains(document.activeElement)) {
      const {anchor, focus} = editor.getSelection();
      matchPosition = Math.min(anchor, focus);
      if (anchor !== focus) {
        editor.focus();
        const selected = getSelection().toString();
        if (selected && !/[\r\n]/.test(selected)) findQuery.value = selected;
      }
    }
    findBar.hidden = false;
    findQuery.focus();
    findQuery.select();
    refreshFind(true);
  }
  function stepFind(direction) {
    if (!matches?.length) return;
    matchIndex = (matchIndex + direction + matches.length) % matches.length;
    showMatch(true);
  }
  function hideFind(selectMatch = false) {
    if (findBar.hidden) return;
    const range = selectMatch && currentMatch();
    findBar.hidden = true;
    matches = null;
    CSS.highlights.delete("find-match");
    CSS.highlights.delete("find-current");
    if (range) {
      surface.focus({preventScroll:true});
      editor.setSelection(editor.sourceOffset(range.startContainer, range.startOffset),
                          editor.sourceOffset(range.endContainer, range.endOffset));
    } else if (selectMatch) {
      editor.focus();
    }
  }
  findQuery.oninput = () => {
    const {anchor, focus} = editor.getSelection();
    matchPosition = Math.min(anchor, focus);
    refreshFind(true);
  };
  $("find-previous").onclick = () => stepFind(-1);
  $("find-next").onclick = () => stepFind(1);
  $("find-close").onclick = () => hideFind(true);
  window.addEventListener("editorrender", () => refreshFind(findBar.contains(document.activeElement)));
  window.addEventListener("editorchange", () => {
    if (findBar.hidden) return;
    // Drop ranges into a superseded projection. editorrender will rebuild them.
    matches = null;
    CSS.highlights.delete("find-match");
    showMatch(false);
  });

  function ask(title, {message, fields = [], buttons, preview, extra, focus} = {}) {
    const content = $("dialog-content"), actions = $("dialog-actions"), form = $("dialog-form");
    $("dialog-title").textContent = title;
    content.replaceChildren(); actions.replaceChildren();
    if (message) content.append(make("p", message));
    if (preview) {
      const image = make("img"); image.alt = "Selected image preview"; image.src = preview; content.append(image);
    }
    const inputs = {};
    for (const field of fields) {
      const label = make("label", field.label), input = make("input");
      Object.assign(input, {name: field.key, type:field.type || "text", value:field.value ?? "", required:!!field.required});
      if (field.min !== undefined) input.min = field.min;
      if (field.max !== undefined) input.max = field.max;
      inputs[field.key] = input; label.append(input); content.append(label);
    }
    if (extra) content.append(extra);
    for (const [value, label, primary] of buttons) {
      const button = make("button", label);
      button.value = value; button.type = "submit";
      if (primary) button.className = "primary";
      else button.formNoValidate = true;
      actions.append(button);
    }
    dialog.returnValue = "";
    return new Promise(resolve => {
      function finish(action) {
        const values = Object.fromEntries(Object.entries(inputs).map(([k, input]) => [k, input.value]));
        dialog.close(action);
        resolve({action, values});
      }
      form.onsubmit = event => {
        event.preventDefault();
        finish(event.submitter?.value || buttons.find(b => b[2])?.[0] || "");
      };
      dialog.oncancel = event => { event.preventDefault(); finish("cancel"); };
      dialog.showModal();
      (inputs[focus] || Object.values(inputs)[0] || actions.querySelector(".primary") || actions.firstChild).focus();
    });
  }
  const accept = label => [["ok",label,true],["cancel","Cancel"]];
  async function loadDoc(payload) {
    hideFind();
    findQuery.value = "";
    forgetImages();
    file = payload?.path || ""; saved = payload?.source || "";
    await editor.load(saved);
    $("workspace").scrollTop = 0;
    updateState(); editor.focus();
  }
  async function save(as = false) {
    for (;;) {
      const snapshot = editor.getSource();
      try {
        const result = await window.host("save", {source:snapshot, as, history:editor.getSaveHistory()});
        if (!result) return false;
        file = result.path;
        if (result.rebase || result.source !== snapshot) await editor.applySavedSource(result.source, result.rebase);
        saved = result.source; forgetImages(); watchImages(true); updateState();
        return true;
      } catch (error) {
        const answer = await ask("Couldn’t save " + baseName(file), {
          message:error.message, buttons:[["retry","Retry",true],["as","Save As…"],["cancel","Cancel"]]
        });
        if (answer.action !== "retry" && answer.action !== "as") return false;
        if (answer.action === "as") as = true;
      }
    }
  }
  async function canLeave() {
    if (editor.getSource() === saved) return true;
    const answer = await ask("Save changes to " + baseName(file) + "?", {
      buttons:[["save","Save",true],["discard","Discard"],["cancel","Cancel"]]
    });
    if (answer.action === "save") return save();
    return answer.action === "discard";
  }
  async function imageDialog(edit, locate) {
    const original = edit ? editor.getContext().image : null;
    let ref = original?.src, label = original?.alt || "", displayName = ref;
    if (!original || locate) {
      const picked = await window.host("pickImage");
      if (!picked) return;
      ref = picked.src; displayName = picked.name; forgetImages();
    }
    for (;;) {
      const preview = await imageData(ref);
      const importing = !original && ref.startsWith("assets/");
      const answer = await ask(original ? "Edit image" : "Insert image", {
        message: preview ? displayName + (importing ? " · A copy will be saved with the document." : "") : "Image unavailable · " + displayName,
        preview, fields:[{key:"alt", label:"Alt text", value:label}],
        buttons:[["ok",original ? "Apply" : "Insert",true],["locate","Choose file…"],["cancel","Cancel"]]
      });
      label = answer.values.alt;
      if (answer.action === "locate") {
        const picked = await window.host("pickImage");
        if (picked) { ref = picked.src; displayName = picked.name; forgetImages(); }
      } else {
        if (answer.action === "ok") {
          editor.command("image", {...(original || {}), src:ref, alt:label});
        }
        return;
      }
    }
  }
  async function linkDialog() {
    const ctx = editor.getContext(), original = ctx.link;
    const answer = await ask(original ? "Edit link" : "Insert link", {
      fields:[{key:"text",label:"Link text",value:original?.text || ctx.selectedText},
              {key:"url",label:"Destination",value:original?.url,required:true}],
      focus: original || ctx.selectedText ? "url" : "text",
      buttons:accept(original ? "Apply" : "Insert")
    });
    if (answer.action === "ok") editor.command("link", {...(original || {}), ...answer.values});
  }
  async function tableDialog() {
    const answer = await ask("Insert table", {
      fields:[{key:"rows",label:"Body rows",type:"number",min:1,max:100,value:2,required:true},
              {key:"cols",label:"Columns",type:"number",min:1,max:32,value:2,required:true}],
      buttons:accept("Insert")
    });
    if (answer.action === "ok") editor.command("table", {rows:Number(answer.values.rows),cols:Number(answer.values.cols)});
  }
  async function columnWidthDialog(column) {
    if (!column) return;
    const answer = await ask("Column width", {
      fields:[{key:"width",label:"Width (px)",type:"number",min:48,max:4096,value:column.width,required:true}],
      buttons:accept("Apply")
    });
    if (answer.action === "ok") editor.command("columnWidth", {column, width:Number(answer.values.width)});
  }

  const menus = {
    File:[["New","new","Ctrl+N"],["Open…","open","Ctrl+O"],null,["Save","save","Ctrl+S"],["Save As…","saveAs","Ctrl+Shift+S"],null,["Close","exit","Alt+F4"]],
    Edit:[["Undo","undo","Ctrl+Z"],["Redo","redo","Ctrl+Y"],null,["Cut","cut","Ctrl+X"],["Copy","copy","Ctrl+C"],["Paste","paste","Ctrl+V"],["Select all","selectAll","Ctrl+A"],null,["Find…","find","Ctrl+F"]],
    Format:[["Paragraph","paragraph"],["Heading 1","h1"],["Heading 2","h2"],["Heading 3","h3"],null,["Bold","bold","Ctrl+B"],["Italic","italic","Ctrl+I"],["Strikethrough","strike"],["Inline code","code"],null,["Bulleted list","bulletList"],["Numbered list","orderedList"],["Task list","taskList"],["Quotation","quote"]],
    Insert:[["Image…","image"],["Table…","table"],["Row below","rowBelow"],null,["Link…","link","Ctrl+K"],["Code block","codeBlock"],["Horizontal rule","rule"]],
  };
  function contextItems(ctx) {
    const rows = [];
    if (ctx.image) rows.push(["Edit image…","editImage"],null);
    if (ctx.link) rows.push(["Edit link…","link"],["Open link","openLink"],null);
    if (ctx.inTable) {
      rows.push(["Insert row below","rowBelow"],["Column width…","columnWidth"]);
      if (ctx.column.sized) rows.push(["Reset table widths","resetTableWidths"]);
      rows.push(null);
    }
    return [...rows, ...menus.Edit.slice(3,6),null,["Insert image…","image"],["Insert table…","table"]];
  }
  function closeMenu() {
    popup.hidden = true; menuName = "";
    menuButton?.setAttribute("aria-expanded","false"); menuButton = null;
  }
  function openMenu(name, x, y, button, cell = null) {
    closeMenu(); menuName = name;
    menuButton = button; button?.setAttribute("aria-expanded","true");
    popup.replaceChildren();
    const ctx = editor.getContext(cell);
    const rows = name === "Context" ? contextItems(ctx) : menus[name];
    for (const row of rows) {
      if (!row) { popup.append(make("hr")); continue; }
      const [label, action, shortcut] = row, item = make("button",label);
      item.setAttribute("role","menuitem");
      item.disabled = (action === "undo" && !ctx.canUndo) || (action === "redo" && !ctx.canRedo)
        || (action === "rowBelow" && !ctx.inTable);
      if (shortcut) item.append(make("kbd",shortcut));
      item.onclick = () => run(action, ctx.column); popup.append(item);
    }
    popup.style.left = "0"; popup.style.top = "0"; popup.hidden = false;
    popup.style.left = Math.max(4,Math.min(x,innerWidth-popup.offsetWidth-4)) + "px";
    popup.style.top = Math.max(4,Math.min(y,innerHeight-popup.offsetHeight-4)) + "px";
    popup.querySelector("button:enabled")?.focus();
  }
  function topMenu(button) {
    const rect = button.getBoundingClientRect();
    openMenu(button.dataset.menu, rect.left, rect.bottom + 5, button);
  }
  for (const btn of $("menus").children) {
    btn.onpointerdown = e => e.preventDefault();
    btn.onclick = () => menuName === btn.dataset.menu ? closeMenu() : topMenu(btn);
    btn.onpointerenter = () => { if (menuButton && menuButton !== btn) topMenu(btn); };
  }
  document.addEventListener("pointerdown", e => {
    if (!e.target.closest("#popup,#menus")) closeMenu();
  });
  surface.addEventListener("contextmenu", e => {
    e.preventDefault();
    const selection = getSelection();
    const rect = selection.rangeCount ? selection.getRangeAt(0).getBoundingClientRect() : surface.getBoundingClientRect();
    const focus = selection.focusNode;
    const target = e.target === surface ? (focus?.nodeType === Node.ELEMENT_NODE ? focus : focus?.parentElement) : e.target;
    openMenu("Context",e.clientX || rect.left,e.clientY || rect.bottom,null,target?.closest("th,td"));
  });
  window.addEventListener("editorrequest", e => run(e.detail.action));
  surface.addEventListener("click", e => {
    if (e.target.closest("[data-locate]")) run("locateImage");
  });
  $("save").onpointerdown = e => e.preventDefault();
  $("save").onclick = () => run("save");
  window.requestClose = () => run("exit");

  async function run(action, column = null) {
    if (busy) return;
    if (action === "find") { closeMenu(); openFind(); return; }
    const findControl = findBar.contains(document.activeElement) ? document.activeElement : null;
    const selection = editor.getSelection();
    closeMenu();
    if (!findControl) { editor.focus(); editor.setSelection(selection.anchor, selection.focus); }
    busy = true;
    const exclusive = ["new","open","save","saveAs","exit","image","editImage","locateImage","table","columnWidth","link","cut","paste"].includes(action);
    if (exclusive) { surface.inert = true; $("bar").inert = true; findBar.inert = true; }
    try {
      switch (action) {
        case "new":
          if (await canLeave()) { await window.host("new"); await loadDoc(null); }
          break;
        case "open":
          if (await canLeave()) {
            const doc = await window.host("open");
            if (doc) await loadDoc(doc);
          }
          break;
        case "exit":
          if (await canLeave()) window.host("exit");
          break;
        case "save": case "saveAs": await save(action === "saveAs"); break;
        case "table": await tableDialog(); break;
        case "columnWidth": await columnWidthDialog(column); break;
        case "resetTableWidths": editor.command(action, {column}); break;
        case "image": case "editImage": case "locateImage":
          await imageDialog(action !== "image", action === "locateImage"); break;
        case "link": await linkDialog(); break;
        case "openLink": await window.host("openLink",{url:editor.getContext().link?.url}); break;
        case "cut": case "copy": {
          if (selection.anchor === selection.focus) break;
          const text = editor.getContext().selectedText;
          await window.host("clipboardWrite",{text});
          if (action === "cut") editor.command("insertText",{text:""});
          break;
        }
        case "paste":
          editor.command("insertText",{text:await window.host("clipboardRead")}); break;
        case "h1": case "h2": case "h3": editor.command("heading",{level:Number(action[1])}); break;
        default: editor.command(action);
      }
    } catch (error) {
      await ask("MEditor", {message:error.message || String(error), buttons:[["ok","Close",true]]});
    } finally {
      surface.inert = false; $("bar").inert = false; findBar.inert = false; busy = false;
      await editor.whenRendered();
      if (findControl && !findBar.hidden && !findControl.disabled) findControl.focus();
      else editor.focus();
      updateState();
    }
  }
  document.addEventListener("keydown", event => {
    if (dialog.open || busy || event.isComposing) return;
    const key = event.key.toLowerCase();
    if (!popup.hidden) {
      const items = [...popup.querySelectorAll("button:enabled")], i = items.indexOf(document.activeElement);
      if (["arrowdown","arrowup","home","end"].includes(key)) {
        event.preventDefault();
        const next = key === "home" ? 0 : key === "end" ? items.length-1 : (i+(key==="arrowup"?-1:1)+items.length)%items.length;
        items[next]?.focus(); return;
      }
      if ((key==="arrowleft" || key==="arrowright") && menuButton) {
        event.preventDefault(); const btns = [...$("menus").children];
        topMenu(btns[(btns.indexOf(menuButton)+(key==="arrowright"?1:btns.length-1))%btns.length]); return;
      }
      if (key==="escape" || key==="tab") { event.preventDefault(); closeMenu(); editor.focus(); return; }
    }
    const inFind = findBar.contains(event.target);
    if (!findBar.hidden) {
      if (key === "escape") {
        event.preventDefault(); hideFind(inFind); return;
      }
      if (key === "enter" && event.target === findQuery) {
        event.preventDefault(); stepFind(event.shiftKey ? -1 : 1); return;
      }
    }
    const shortcuts = {n:"new",o:"open",s:event.shiftKey?"saveAs":"save",f:"find"};
    if (!inFind) Object.assign(shortcuts, {b:"bold",i:"italic",k:"link",z:event.shiftKey?"redo":"undo",y:"redo",a:"selectAll"});
    if (event.ctrlKey && !event.altKey && shortcuts[key]) {
      event.preventDefault(); run(shortcuts[key]); return;
    }
    if (key==="f10" && event.shiftKey) {
      if (inFind) return;
      event.preventDefault(); surface.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true})); return;
    }
    const mnemonics = {f:"File",e:"Edit",o:"Format",i:"Insert"};
    if (key==="f10" || (event.altKey && mnemonics[key])) {
      event.preventDefault(); topMenu($("menus").querySelector('[data-menu="'+(mnemonics[key] || "File")+'"]'));
    }
  });
  window.host("ready").then(loadDoc).catch(async error => {
    await loadDoc(null); showNotice(error);
  });
})();
