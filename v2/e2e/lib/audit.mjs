// Mechanical UI audit run at every recorded step, desktop and mobile alike.
// It reports faults a reviewer can see on the current screen:
//
//   page-overflow    the page (or its <main> pane) scrolls sideways
//   clipped-text     text cut by a box that neither scrolls nor ends in an ellipsis
//   control-overlap  two controls in the same layer partly cover each other
//   control-cut      a control partly outside the window or a non-scrolling box
//   unnamed-control  a control with no accessible name (from Chromium's own AX tree)
//   broken-image     an <img> that finished loading with no picture
//   literal-value    "undefined", "null", "NaN" or "[object Object]" in visible text
//   broken-word      a plain word split across two lines ("Diagnostic / s")
//
// Precision over recall: anything that could be deliberate (text inside a
// scroller, content slid fully out of view, visually hidden labels, code and
// log output, package ids and paths split mid-segment) is skipped. Accepted
// findings live in audit-allowlist.json, each with its reason.
//
// No npm imports: v2/mobile loads this file with only its own node_modules.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ALLOWLIST = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "audit-allowlist.json"), "utf8"));

const INTERACTIVE_ROLES = new Set([
  "button", "link", "textbox", "searchbox", "checkbox", "radio", "switch", "combobox",
  "listbox", "menuitem", "menuitemcheckbox", "menuitemradio", "tab", "slider", "spinbutton",
  // Chromium's own names for <summary>.
  "DisclosureTriangle", "DisclosureTriangleGrouped",
]);

// Runs in the page. Everything but unnamed-control.
const COLLECT = () => {
  const TOL = 2;
  const out = [];
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;
  const sx = window.scrollX;
  const sy = window.scrollY;
  const own = (el) => el.id?.startsWith("__e2e");
  const describe = (el) => {
    const id = el.id ? `#${el.id}` : "";
    const cls = [...el.classList].filter((c) => !/^svelte-|^s-[\w-]{10,}$/.test(c)).slice(0, 3).map((c) => `.${c}`).join("");
    const parent = el.parentElement?.closest("[id], [class]");
    const pid = parent && parent !== document.body ? ` in ${parent.tagName.toLowerCase()}${parent.id ? `#${parent.id}` : ""}${[...parent.classList].filter((c) => !/^svelte-|^s-[\w-]{10,}$/.test(c)).slice(0, 2).map((c) => `.${c}`).join("")}` : "";
    return `${el.tagName.toLowerCase()}${id}${cls}${pid}`;
  };
  const words = (el) => {
    const clone = el.cloneNode(true);
    for (const icon of clone.querySelectorAll(".msr, [aria-hidden=true]")) icon.remove();
    return (clone.textContent || el.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim().slice(0, 80);
  };
  const box = (r) => ({ x: Math.round(r.left + sx), y: Math.round(r.top + sy), w: Math.round(r.width), h: Math.round(r.height) });
  const add = (kind, el, detail, rect) => out.push({ kind, where: describe(el), text: words(el), detail, box: box(rect ?? el.getBoundingClientRect()) });
  const visible = (el) =>
    el.getClientRects().length > 0 &&
    el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true }) &&
    !el.closest("[inert]");

  // With a modal open only its contents are in front of the reader.
  const modals = [...document.querySelectorAll("dialog[open], [aria-modal=true]")].filter(visible);
  const scope = modals.length ? modals[modals.length - 1] : document.body;

  // Page-level sideways scroll: the document, or the app's <main> pane when
  // that is what scrolls. Tables and code blocks that scroll in their own
  // region do so by design.
  const panes = [document.documentElement, ...[...document.querySelectorAll("main")].filter(visible)];
  for (const pane of panes) {
    const s = getComputedStyle(pane);
    // `overflow-x: hidden` on the root still lets content stick out unseen.
    const over = pane.scrollWidth - pane.clientWidth;
    if (over <= 1) continue;
    if (pane !== document.documentElement && !/(auto|scroll)/.test(s.overflowX)) continue;
    // The outermost elements that stick out past the right edge.
    const edge = pane === document.documentElement ? vw : pane.getBoundingClientRect().left + pane.clientLeft + pane.clientWidth;
    const sticking = [...pane.querySelectorAll("*")].filter((el) =>
      !own(el) && visible(el) &&
      el.getBoundingClientRect().right > edge + 1 &&
      el.parentElement.getBoundingClientRect().right <= edge + 1).slice(0, 3);
    const where = sticking.length ? sticking : [pane];
    for (const el of where) add("page-overflow", el, `${pane === document.documentElement ? "page" : describe(pane)} scrolls sideways by ${over}px`);
  }

  const scrollsX = (a, s) => /(auto|scroll)/.test(s.overflowX) && a.scrollWidth > a.clientWidth + 1;
  const scrollsY = (a, s) => /(auto|scroll)/.test(s.overflowY) && a.scrollHeight > a.clientHeight + 1;
  // Per axis, every box up to the nearest scroller (which makes the content
  // reachable) that would cut `el` off. An inner box can be wider than the
  // one that really cuts, and `auto` with nothing to scroll cuts nothing.
  const clipBoxes = (el) => {
    const res = { x: [], y: [] };
    let doneX = false, doneY = false;
    for (let a = el; a && a !== document.documentElement && !(doneX && doneY); a = a.parentElement) {
      const s = getComputedStyle(a);
      const r = a.getBoundingClientRect();
      doneX ||= scrollsX(a, s);
      doneY ||= scrollsY(a, s);
      if (!doneX && /hidden|clip/.test(s.overflowX)) res.x.push({ a, lo: r.left + a.clientLeft, hi: r.left + a.clientLeft + a.clientWidth });
      if (!doneY && /hidden|clip/.test(s.overflowY)) res.y.push({ a, lo: r.top + a.clientTop, hi: r.top + a.clientTop + a.clientHeight });
      if (s.position === "fixed") break;
    }
    return res;
  };
  // Partly cut: overlaps the range but sticks out of it.
  const cut = (lo, hi, clo, chi) => hi > clo + TOL && lo < chi - TOL && (lo < clo - TOL || hi > chi + TOL);
  const fixedLayer = (el) => {
    for (let a = el; a; a = a.parentElement) {
      const p = getComputedStyle(a).position;
      if (p === "fixed" || p === "sticky") return a;
    }
    return null;
  };
  const ellipsized = (el, upTo) => {
    for (let a = el; a; a = a.parentElement) {
      const s = getComputedStyle(a);
      if (s.textOverflow === "ellipsis" || (s.webkitLineClamp && s.webkitLineClamp !== "none")) return true;
      if (a === upTo) break;
    }
    return false;
  };
  const tiny = (r) => r.width <= 2 || r.height <= 2;
  // A scroller inside a fixed sheet brings its controls into view.
  const scrollsBetween = (el, top, scrolls) => {
    for (let a = el.parentElement; a && a !== top.parentElement; a = a.parentElement) {
      if (scrolls(a, getComputedStyle(a))) return true;
    }
    return false;
  };

  // The first plain word laid out on two lines. Only words made of letters
  // count: an id, path, number or address may be wider than its box with no
  // better place to break, and a break after a hyphen is a normal one. Scripts
  // written without spaces break anywhere.
  const PLAIN = /^[^\p{L}\p{N}]*\p{L}+(?:['’-]\p{L}+)*[^\p{L}\p{N}]*$/u;
  const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u;
  const rangeOf = (node, from, to) => {
    const range = document.createRange();
    range.setStart(node, from);
    range.setEnd(node, to);
    return range;
  };
  const linesOf = (range) => [...range.getClientRects()].filter((r) => r.width > 0)
    .reduce((lines, r) => (lines.length && r.top < lines[lines.length - 1].bottom - r.height / 2 ? lines : [...lines, r]), []);
  const splitWord = (el, nodes) => {
    if (el.querySelector("wbr") || getComputedStyle(el).hyphens === "auto") return null;
    for (const node of nodes) {
      if (linesOf(rangeOf(node, 0, node.length)).length < 2) continue;
      for (const { 0: token, index } of node.data.matchAll(/\S+/g)) {
        if (!PLAIN.test(token) || UNSPACED.test(token)) continue;
        for (const { 0: word, index: at } of token.matchAll(/\p{L}+(?:['’]\p{L}+)*/gu)) {
          const start = index + at;
          const [first, ...rest] = linesOf(rangeOf(node, start, start + word.length));
          if (!rest.length) continue;
          let cut = 1;
          while (cut < word.length && linesOf(rangeOf(node, start, start + cut + 1)).length < 2) cut++;
          return { text: word, split: `${word.slice(0, cut)} / ${word.slice(cut)}`, rect: first };
        }
      }
    }
    return null;
  };

  // Clipped text, literal values and split words.
  const SKIP_TEXT = "pre, code, textarea, input, select, script, style, svg, [contenteditable], .msr";
  const LITERAL = /(?:^|[^\w.-])(undefined|null|NaN)(?![\w-])|\[object Object\]/;
  const texts = new Map();
  const walker = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.data.trim()) continue;
    const el = n.parentElement;
    if (!el || own(el) || el.closest(SKIP_TEXT)) continue;
    if (!texts.has(el)) texts.set(el, []);
    texts.get(el).push(n);
  }
  for (const [el, nodes] of texts) {
    if (!visible(el)) continue;
    const literal = nodes.map((n) => n.data.match(LITERAL)).find(Boolean);
    if (literal) add("literal-value", el, `shows "${literal[1] ?? literal[0]}"`);
    const word = splitWord(el, nodes);
    if (word) add("broken-word", el, `"${word.text}" splits as "${word.split}"`, word.rect);
    const range = document.createRange();
    range.setStartBefore(nodes[0]);
    range.setEndAfter(nodes[nodes.length - 1]);
    const r = range.getBoundingClientRect();
    if (tiny(r)) continue;
    const clip = clipBoxes(el);
    for (const axis of ["x", "y"]) {
      const [lo, hi] = axis === "x" ? [r.left, r.right] : [r.top, r.bottom];
      const c = clip[axis].find((b) => b.hi - b.lo > 2 && cut(lo, hi, b.lo, b.hi) && !ellipsized(el, b.a));
      if (!c) continue;
      add("clipped-text", el, `${axis === "x" ? "width" : "height"} cut by ${describe(c.a)} (${Math.round(Math.max(c.lo - lo, hi - c.hi))}px)`, r);
      break;
    }
  }

  // Controls.
  const CONTROL = "button, a[href], input:not([type=hidden]), select, textarea, summary, [role=button], [role=link], [role=tab], [role=checkbox], [role=switch], [role=radio], [role=menuitem]";
  // The part of a control its scrolling and clipping ancestors let through.
  const shown = (el, r) => {
    let { left, right, top, bottom } = r;
    for (let a = el.parentElement; a && a !== document.documentElement; a = a.parentElement) {
      const s = getComputedStyle(a);
      const b = a.getBoundingClientRect();
      if (s.overflowX !== "visible") { left = Math.max(left, b.left + a.clientLeft); right = Math.min(right, b.left + a.clientLeft + a.clientWidth); }
      if (s.overflowY !== "visible") { top = Math.max(top, b.top + a.clientTop); bottom = Math.min(bottom, b.top + a.clientTop + a.clientHeight); }
      if (s.position === "fixed") break;
    }
    return { left, right, top, bottom };
  };
  const controls = [...scope.querySelectorAll(CONTROL)].filter((el) => !own(el) && visible(el)).map((el) => {
    const r = el.getBoundingClientRect();
    return { el, r, seen: shown(el, r), layer: fixedLayer(el) };
  });
  for (const { el, r, layer } of controls) {
    if (tiny(r)) continue;
    // Outside the window sideways: the page cannot scroll there (that would
    // already be page-overflow). A fixed control cannot scroll into view at all.
    let detail = null;
    if (cut(r.left, r.right, 0, vw) && !scrollsBetween(el, document.body, scrollsX)) detail = "partly outside the window";
    else if (layer && getComputedStyle(layer).position === "fixed" && !scrollsBetween(el, layer, scrollsY) && cut(r.top, r.bottom, 0, vh)) detail = "partly below or above the window";
    else {
      const clip = clipBoxes(el);
      const by = clip.x.find((b) => cut(r.left, r.right, b.lo, b.hi)) ?? clip.y.find((b) => cut(r.top, r.bottom, b.lo, b.hi));
      if (by) detail = `cut by ${describe(by.a)}`;
    }
    if (detail) add("control-cut", el, detail);
  }
  for (let i = 0; i < controls.length; i++) {
    for (let j = i + 1; j < controls.length; j++) {
      const a = controls[i], b = controls[j];
      if (a.layer !== b.layer || a.el.contains(b.el) || b.el.contains(a.el)) continue;
      // Compare what is on screen: a row scrolled out of its list sits under
      // the list's header without covering anything.
      const w = Math.min(a.seen.right, b.seen.right) - Math.max(a.seen.left, b.seen.left);
      const h = Math.min(a.seen.bottom, b.seen.bottom) - Math.max(a.seen.top, b.seen.top);
      if (w <= 4 || h <= 4) continue;
      const inside = (p, q) => p.left >= q.left - 1 && p.right <= q.right + 1 && p.top >= q.top - 1 && p.bottom <= q.bottom + 1;
      // A small control on top of a bigger one sits there on purpose (a clear
      // button in a search field, a star on a card). Underneath, it is lost.
      const under = (p, q) => {
        const hit = document.elementFromPoint((p.r.left + p.r.right) / 2, (p.r.top + p.r.bottom) / 2);
        return hit && q.el.contains(hit);
      };
      const [aIn, bIn] = [inside(a.r, b.r), inside(b.r, a.r)];
      if ((aIn || bIn) && !(aIn && under(a, b)) && !(bIn && under(b, a))) continue;
      add("control-overlap", a.el, `overlaps ${describe(b.el)} "${words(b.el)}" by ${Math.round(w)}x${Math.round(h)}px`);
    }
  }

  for (const img of scope.querySelectorAll("img")) {
    if (img.getAttribute("src") && img.complete && img.naturalWidth === 0 && visible(img)) add("broken-image", img, img.getAttribute("src").slice(0, 120));
  }
  return out;
};

// Runs on one element: where it is, whether a reader can see it.
function DESCRIBE_NODE() {
  const el = this.nodeType === 1 ? this : this.parentElement;
  if (!el || el.id?.startsWith("__e2e") || el.getClientRects().length === 0) return null;
  if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return null;
  const r = el.getBoundingClientRect();
  if (r.width <= 2 || r.height <= 2) return null;
  const id = el.id ? `#${el.id}` : "";
  const cls = [...el.classList].filter((c) => !/^svelte-|^s-[\w-]{10,}$/.test(c)).slice(0, 3).map((c) => `.${c}`).join("");
  const parent = el.parentElement?.closest("[id], [class]");
  const pid = parent && parent !== document.body ? ` in ${parent.tagName.toLowerCase()}${parent.id ? `#${parent.id}` : ""}${[...parent.classList].filter((c) => !/^svelte-|^s-[\w-]{10,}$/.test(c)).slice(0, 2).map((c) => `.${c}`).join("")}` : "";
  return {
    where: `${el.tagName.toLowerCase()}${id}${cls}${pid}`,
    text: (el.outerHTML.match(/^<[^>]*>/)?.[0] ?? "").slice(0, 120),
    box: { x: Math.round(r.left + scrollX), y: Math.round(r.top + scrollY), w: Math.round(r.width), h: Math.round(r.height) },
  };
}

const cdpSessions = new WeakMap();

async function unnamedControls(page) {
  let cdp = cdpSessions.get(page);
  if (!cdp) {
    cdp = await page.context().newCDPSession(page);
    cdpSessions.set(page, cdp);
  }
  const { nodes } = await cdp.send("Accessibility.getFullAXTree");
  const out = [];
  for (const node of nodes) {
    if (node.ignored || !INTERACTIVE_ROLES.has(node.role?.value) || node.backendDOMNodeId === undefined) continue;
    if (String(node.name?.value ?? "").trim()) continue;
    try {
      const { object } = await cdp.send("DOM.resolveNode", { backendNodeId: node.backendDOMNodeId });
      const { result } = await cdp.send("Runtime.callFunctionOn", {
        objectId: object.objectId,
        functionDeclaration: DESCRIBE_NODE.toString(),
        returnByValue: true,
      });
      await cdp.send("Runtime.releaseObject", { objectId: object.objectId });
      if (result.value) out.push({ kind: "unnamed-control", detail: `${node.role.value} with no accessible name`, ...result.value });
    } catch {
      // The node went away between the tree read and the lookup.
    }
  }
  return out;
}

/// Every finding on the current screen of `page`, each marked `allowed` with
/// its allowlist reason when one matches. `app` is "desktop" or "mobile";
/// `step` is the step's label, which an allowlist entry can narrow to.
export async function auditPage(page, app, step = "") {
  const findings = [...(await page.evaluate(COLLECT)), ...(await unnamedControls(page))];
  for (const f of findings) {
    const entry = ALLOWLIST.find((a) =>
      a.app === app && a.kind === f.kind && f.where.includes(a.where) &&
      (!a.text || f.text.includes(a.text)) && (!a.step || step.includes(a.step)));
    if (entry) f.allowed = entry.reason;
  }
  return findings;
}

/// The findings that fail a run, as one message, or null.
export function auditFailure(findings) {
  const flagged = findings.filter((f) => !f.allowed);
  if (!flagged.length) return null;
  return `UI audit: ${flagged.map((f) => `step ${f.step} ${f.kind} ${f.where} "${f.text}" ${f.detail ?? ""}`).join("; ")}`;
}

/// One finding per distinct fault: the same control seen on ten steps is one finding.
export function findingKey(f) {
  return `${f.kind}|${f.where}|${f.text}`;
}
