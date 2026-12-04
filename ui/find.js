// Match the displayed spelling. Source positions for a chosen result are
// resolved by the editor using the same DOM endpoints as a mouse selection.
window.findTextRanges = function findTextRanges(editor, query) {
  const nodes = [];
  const nodeEnds = [];
  const matchOffsets = [];
  let length = 0;

  function literalMatcher() {
    const escape = text => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    if (query.length <= 512) {
      const literal = new RegExp(escape(query), "igu");
      return (text, record) => {
        let hit;
        while ((hit = literal.exec(text))) record(hit.index, literal.lastIndex);
      };
    }

    // Very long regex literals can exceed the engine's compilation limit.
    // KMP scans pasted selections in linear time with the same Unicode case
    // rules. Its prefix table tracks the longest prefix after a mismatch.
    const letters = Array.from(query);
    const variants = new Map();
    const patterns = letters.map(letter => {
      if (!variants.has(letter)) variants.set(letter, new RegExp(escape(letter), "iu"));
      return variants.get(letter);
    });
    const prefix = new Uint32Array(letters.length);
    function advance(matched, letter) {
      while (letters[matched] !== letter && !patterns[matched].test(letter)) {
        if (!matched) return 0;
        matched = prefix[matched - 1];
      }
      return matched + 1;
    }
    for (let i = 1; i < letters.length; i++) prefix[i] = advance(prefix[i - 1], letters[i]);
    const offsets = new Uint32Array(letters.length);
    return (text, record) => {
      let matched = 0, end = 0, next = 0;
      for (const letter of text) {
        offsets[next] = end;
        next = (next + 1) % offsets.length;
        end += letter.length;
        matched = advance(matched, letter);
        if (matched === letters.length) {
          record(offsets[next], end);
          matched = 0;
        }
      }
    };
  }

  if (query) {
    const search = literalMatcher();
    let block = null;
    let text = "";

    function searchGroup() {
      const base = length - text.length;
      if (text) search(text, (start, end) => matchOffsets.push(base + start, base + end));
      text = "";
    }

    for (const run of editor.querySelectorAll("[data-s][data-e]")) {
      const node = run.firstChild;
      if (node?.nodeType !== Node.TEXT_NODE || run.hasAttribute("data-image")) {
        searchGroup(); // Images, task controls and hard breaks divide text.
        continue;
      }
      const nextBlock = run.closest("p,h1,h2,h3,h4,h5,h6,li,pre,td,th,blockquote");
      if (block !== nextBlock) searchGroup();
      block = nextBlock;
      if (!node.length) continue;
      text += node.data;
      length += node.length;
      nodes.push(node);
      nodeEnds.push(length);
    }
    searchGroup();
  }

  // Keep numerical offsets for all hits. Allocate live DOM ranges only for
  // the results the caller needs to paint or navigate to.
  function nodeAt(offset) {
    let low = 0, high = nodes.length - 1;
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      if (offset < nodeEnds[middle]) high = middle;
      else low = middle + 1;
    }
    return low;
  }

  return {
    length: matchOffsets.length / 2,
    rangeAt(index) {
      const start = matchOffsets[index * 2], end = matchOffsets[index * 2 + 1];
      if (start === undefined) return null;
      const first = nodeAt(start), last = nodeAt(end - 1);
      const range = editor.ownerDocument.createRange();
      range.setStart(nodes[first], start - (nodeEnds[first - 1] ?? 0));
      range.setEnd(nodes[last], end - (nodeEnds[last - 1] ?? 0));
      return range;
    }
  };
};
