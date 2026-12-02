// Runs ui/voice.js under node against the hand-made DOM, events and clock of ../live_js/harness.js,
// with a fake fetch standing in for the voice routes and a fake sessionStorage, and checks one
// scenario of the AI button, its pie and its chat (R1-R3, R5, R6, R10, R12 of task 351; task
// 347's scenarios are kept where they still hold, rewritten or replaced otherwise: see the note
// above each scenario).
//
//   node harness.js <path of voice.js> <scenario>
//   node harness.js <path of voice.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/voice_js_tests.rs, which skips when node is missing. No packages needed.
//
// The page is the frame's voice markup (ui/voice.rs) as the plan of task 351 fixes it:
//
//   <div id="voice" class="voice" data-activity="idle">       data-open while the chat is open
//     <a id="voice-button" class="voice-button" href="/" aria-haspopup="menu"
//        aria-expanded="false" aria-controls="voice-pie" draggable="false">
//       <span class="voice-icon" data-voice-icon="ai"><svg class="i"></span>   task 403 (R4): one per
//       ... "mic", "send", "stop"                                              mode, the CSS shows one
//       <span class="voice-badge" hidden></span></a>
//     <div id="voice-pie" class="voice-pie" role="menu" hidden>   data-place="top|bottom|cursor"
//       <button class="voice-dot" role="menuitem" type="button" data-voice-feature="chat">
//       ... "talk", "open"
//     </div>
//     <section id="voice-chat" class="voice-chat" aria-label="Chat" hidden>   data-expanded
//       <button type="button" data-voice-close>          round 3 (R23): no collapse control; the
//                                                         chat's first control, top left (R29)
//       <a href="/" data-voice-maximize>                  round 3 (R32): the full chat page (358: /)
//       <div class="voice-core">                          round 2: the opaque core (R13, R16)
//         <ol class="voice-list" data-voice-list></ol>    .voice-bubble.iter / .voice-bubble.user
//         <form class="voice-compose" data-voice-compose method="post" action="/voice/send">
//           <textarea id="voice-text" rows="1"></textarea></form>   round 3 (R29): no send button,
//                                                         the AI button sends
//         (round 8, R61: no status line: the button's icon tells listen's state, an error is a
//         toast through window.iterToast)
//       </div>
//     </section>
//
//   </div>
//
// With `world.pageKind = "voice"` the page is the chat page instead (voicePageDom, R14; task 358:
// `/`, the newest day; `world.pageKind = "olderDay"`: an older day, `/chat/2026-11-28`): no bottom chat,
// `#voice[data-page="voice"]` and, since round 3 (R19), no site footer. With `world.inert` a
// pop-up form is open (R25): the bar, <main> and #voice are inert and a .modal-box[role=dialog] is
// on the page, as frame.rs renders it.
//
// What the script is held to:
// - `#voice[data-open]` while the chat is open; `#voice[data-activity]` is /voice/now's
//   `activity`; `.voice-badge` shows /voice/now's `waiting` while the chat is closed.
// - The pie says where it opened in `data-place`: "top" round the resting button (top right),
//   "bottom" round the button inside the open chat, "cursor" at the mouse (Q). At the mouse the
//   script places the pie with its `style.left`/`style.top` (px, in the window) or the custom
//   properties `--voice-x`/`--voice-y` (style.setProperty).
// - `#voice-chat[data-expanded]` while scrolled back to half the page.
// - Round 3 (R20): while Q's pie is open `#voice` says `data-place="cursor"` and the CSS puts the
//   button itself at the pie's centre; the mouse's place may be on #voice or on the pie
//   (`style.left/top` or `--voice-x/--voice-y`).
// - The chat's state is in sessionStorage `iter.voice` (JSON, with at least `open` and `mode`).
// - Round 3, second part (R28-R31): `#voice[data-draft]` while the composer holds text (the button
//   shows send); `#voice[data-activity]` may be "paused". One composer in chat and talk mode. In
//   the open chat a click on the button sends the draft, pauses (talking or listening), resumes
//   (paused) or focuses the composer, and never opens the pie. Typing while listen runs posts
//   /voice/listen/pause once; sending posts /voice/send then /voice/listen/resume; clearing the
//   draft posts resume. `world.pauseRefused` makes /voice/listen/pause answer 409 (listen off).
// - A click on a link that the script does not prevent follows its href (world.navigated), as a
//   browser does (R32: the maximize link).
// - Round 4: close and maximize sit in `.voice-tools` (R41: on the row of the latest user
//   message); /voice's composer has no Send button (R36: the AI button sends there and never opens
//   the pie); the badge is a dot with no number, the count in the button's aria-label (R43);
//   the script sets no `--halo` (R45: the sheet frosts the messages).
//
// The stub does no layout, so the harness plays the CSS: the button is at the top right of a
// 1280x800 window while the chat is closed (24px, the mark's size: R26), at the bottom right inside
// it while open and at the mouse while Q's pie is open (48px both), and the
// dots sit 80 px from the pie's centre: "top" fans down-left (Chat left, Talk down-left, Open
// below), "bottom" fans up-left (Chat left, Talk up-left, Open above), "cursor" all round (Chat
// left, Talk above, Open right). A scenario that cares whether the chat's list overflows sets
// `scrollHeight`/`clientHeight` itself. The DOM has no HTML parser: the script builds what it
// shows with createElement/textContent from the routes' JSON.
//
// A browser drags a link (and an image or icon in it) natively: after pointerdown and a move it
// fires `dragstart`, and unless that is prevented it takes the pointer over: `pointercancel`, then
// no pointerup and no click (347, R12 round 2). `nativeDrag` plays that.
"use strict";
const fs = require("fs");
const path = require("path");
const vm = require("vm");
const live = require("../live_js/harness.js");
const { advance, flush, EventStub, CustomEventStub, Listening, DocumentStub, h, world, check, describe } = live;

// ---- events --------------------------------------------------------------------------------------

class PointerEventStub extends EventStub {
  constructor(type, init) {
    super(type, init);
    init = init || {};
    this.clientX = init.clientX || 0;
    this.clientY = init.clientY || 0;
    this.pointerId = init.pointerId || 1;
    this.pointerType = init.pointerType || "mouse";
    this.button = init.button || 0;
    this.buttons = init.buttons || 0;
    this.isPrimary = true;
    this.detail = init.detail;
    this.deltaY = init.deltaY || 0;
    this.deltaX = 0;
    this.deltaMode = 0;
    this.touches = init.touches || [];
    this.changedTouches = init.touches || [];
  }
}

class KeyEventStub extends EventStub {
  constructor(type, init) {
    super(type, init);
    init = init || {};
    this.code = init.code || "";
    this.repeat = !!init.repeat;
    this.ctrlKey = !!init.ctrlKey;
    this.metaKey = !!init.metaKey;
    this.altKey = !!init.altKey;
    this.shiftKey = !!init.shiftKey;
    this.isComposing = false;
  }
}

// ---- the page --------------------------------------------------------------------------------------

// Round 3 (R26): 24px at rest (was 40), 48px in the chat and at the Q pie's centre (was 40).
const RESTING = { left: 1232, top: 14, width: 24, height: 24 }; // centre (1244, 26): top right
const IN_CHAT = { left: 1220, top: 740, width: 48, height: 48 }; // centre (1244, 764): in the chat
const FULL = 48;
const DOT = 36;
const D = 80 / Math.SQRT2;
// The dots' centres from the pie's centre, by data-place.
const FAN = {
  top: { chat: [-80, 0], talk: [-D, D], open: [0, 80] },
  bottom: { chat: [-80, 0], talk: [-D, -D], open: [0, -80] },
  cursor: { chat: [-80, 0], talk: [0, -80], open: [80, 0] },
};

function rect(cx, cy, w, hgt) {
  const left = cx - w / 2;
  const top = cy - hgt / 2;
  return { left, top, width: w, height: hgt, right: left + w, bottom: top + hgt, x: left, y: top };
}

function chatOpen() {
  return world.document.getElementById("voice").hasAttribute("data-open");
}

function buttonRect() {
  const v = world.document.getElementById("voice");
  if (v.getAttribute("data-place") === "cursor") {
    // R20: Q's pie has the button itself in its middle, at the mouse
    const a = cursorAnchor(v) || cursorAnchor(world.document.getElementById("voice-pie"));
    if (a) return rect(a.x, a.y, FULL, FULL);
  }
  const r = chatOpen() ? IN_CHAT : RESTING;
  return rect(r.left + r.width / 2, r.top + r.height / 2, r.width, r.height);
}

// Where the script placed the pie at the mouse, if it did.
function cursorAnchor(pie) {
  const s = pie.style || {};
  const num = (v) => (v == null || v === "" ? NaN : parseFloat(v));
  let x = num(s.left);
  let y = num(s.top);
  if (isNaN(x) || isNaN(y)) {
    x = num(s["--voice-x"]);
    y = num(s["--voice-y"]);
  }
  return isNaN(x) || isNaN(y) ? null : { x, y };
}

function place(pie) {
  return pie.getAttribute("data-place") || (chatOpen() ? "bottom" : "top");
}

function dotRect(pie, feature) {
  const where = place(pie);
  let centre;
  if (where === "cursor") {
    centre = cursorAnchor(pie) || cursorAnchor(world.document.getElementById("voice"));
    if (!centre) return rect(-1000, -1000, 0, 0);
  } else {
    const b = buttonRect();
    centre = { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  }
  const [dx, dy] = (FAN[where] || FAN.top)[feature];
  return rect(centre.x + dx, centre.y + dy, DOT, DOT);
}

// A style that also answers setProperty/getPropertyValue/removeProperty, as a browser's does.
// Round 6 (R53, R58): every write of a property is logged in `world.styleWrites` with its element,
// so a scenario can tell whether the script moved the button (a FLIP transform, a top or bottom).
function styleStub(owner) {
  const s = {};
  const log = (k, v) => world.styleWrites && world.styleWrites.push({ el: owner, prop: k, value: String(v) });
  Object.defineProperty(s, "setProperty", { value: (k, v) => (log(k, v), (s[k] = String(v))), enumerable: false });
  Object.defineProperty(s, "getPropertyValue", { value: (k) => (s[k] == null ? "" : String(s[k])), enumerable: false });
  Object.defineProperty(s, "removeProperty", { value: (k) => delete s[k], enumerable: false });
  return new Proxy(s, {
    set(t, k, v) {
      if (typeof k === "string") log(k, v);
      t[k] = typeof v === "string" ? v : String(v);
      return true;
    },
  });
}

function page(doc) {
  const e = (...a) => h(doc, ...a);
  const button = e(
    "a#voice-button.voice-button",
    { href: "/", "aria-haspopup": "menu", "aria-expanded": "false", "aria-controls": "voice-pie", draggable: "false" },
    // R28, task 403 (R4): one icon per mode; the CSS shows the one #voice's data-mode / data-draft
    // names (351's seven, one per state, went)
    ...["ai", "mic", "send", "stop"].map((role) =>
      e("span.voice-icon", { "data-voice-icon": role }, e("svg.i", { "aria-hidden": "true", draggable: "false" }))
    ),
    e("span.voice-badge", { hidden: "" })
  );
  button._placed = true;
  button.getBoundingClientRect = buttonRect;
  const pie = e("div#voice-pie.voice-pie", { role: "menu", "aria-label": "AI", hidden: "" });
  const dot = (feature, label) => {
    const d = e("button.voice-dot", { type: "button", role: "menuitem", "data-voice-feature": feature, "aria-label": label }, label);
    d._placed = true;
    d.getBoundingClientRect = () => dotRect(pie, feature);
    return d;
  };
  pie.append(dot("chat", "Chat"), dot("talk", "Talk"), dot("open", "Open chat"));
  if (world.pageKind === "voice" || world.pageKind === "olderDay") return voicePageDom(doc, e, button, pie);
  // Round 2 (R13, R16): the list, the composer and the status sit in the chat's opaque core
  // (`.voice-core`), which takes the wheel and the touch as a whole.
  const chat = e(
    "section#voice-chat.voice-chat",
    { "aria-label": "Chat", hidden: "" },
    // round 4 (R41): the two tools sit in their own .voice-tools, as voice.rs renders them, so
    // the script can put them on the row of the latest user message
    e(
      "div.voice-tools",
      null,
      e("button.voice-tool.voice-close", { type: "button", "data-voice-close": "" }, "Close"),
      e("a.voice-tool.voice-maximize", { href: "/", "data-voice-maximize": "" }, "Open the full chat")
    ),
    e(
      "div.voice-core",
      null,
      e("ol.voice-list", { "data-voice-list": "" }),
      e(
        "form.voice-compose",
        { "data-voice-compose": "", method: "post", action: "/voice/send" },
        e("textarea#voice-text", { rows: "1" }),
        // task 358, round 3 (R27): mic mode's state word, hidden in text mode (R34: no meter)
        ...micParts(e)
      )
      // round 8 (R61): no status line (it was `p.voice-status[data-voice-status]` here)
    )
  );
  // R25: under a pop-up form the frame makes the bar, <main> and #voice inert
  const covered = (attrs) => (world.inert ? { ...attrs, inert: "" } : attrs);
  const html = e(
    "html",
    null,
    e("head", null, e("title", null, "Page")),
    e(
      "body",
      null,
      e("header.bar", covered({}), e("a#home", { href: "/" }, "Home"), e("input#search", { type: "search" }), ...barEnd(e)),
      e(
        "main#main",
        covered({ "data-live": "", tabindex: "-1" }),
        e("h1", null, "v1"),
        e("textarea#note", { name: "text" }),
        e("div#editor", { contenteditable: "true" }, "words")
      ),
      ...paletteDom(e),
      e("div#voice.voice", covered({ "data-activity": "idle" }), button, pie, chat),
      e("div#toasts.toasts", { "aria-live": "polite" }),
      ...(world.inert ? [e("div.modal-box", { role: "dialog", "aria-modal": "true" }, e("input#note-title", { type: "text" }))] : [])
    )
  );
  doc.appendChild(html);
  return doc;
}

// Round 6: the end of the bar as frame.rs renders it: the search button (search.js unhides it),
// then (R58) the AI button's slot, `[data-voice-slot]`, where the resting button sits in the bar's
// own row. The button is rendered in #voice (without script it is a fixed link at the top right);
// voice.js puts it in the slot while the chat is closed and takes it to #voice when it opens.
function barEnd(e) {
  return [
    e("button.search-btn", { type: "button", "data-palette-open": "", "aria-keyshortcuts": "/", hidden: "" }, "Search"),
    e("span.voice-slot", { "data-voice-slot": "" }),
  ];
}

// Round 6 (R52): the search palette (ui/search.rs), which the real search.js drives: `/` or the
// search button opens it, Esc closes it; it puts `palette-open` on <html> and makes the bar and
// <main> inert.
function paletteDom(e) {
  return [
    e(
      "div#palette.palette",
      { hidden: "" },
      e("div.palette-backdrop", { "data-palette-close": "" }),
      e(
        "div.palette-box",
        { role: "dialog", "aria-modal": "true", "aria-label": "Search" },
        e("input.palette-input", { type: "text", role: "combobox" }),
        e("ul#palette-list.palette-list", { role: "listbox" }),
        e("iframe.palette-frame", { title: "Preview" }),
        e("p#palette-status.sr", { "aria-live": "polite" })
      )
    ),
  ];
}

// The chat page (R7, R14; task 358, R11: `/` and `/chat/<day>`, a day of conversations): the full
// chat in <main>, the log (the conversation of 11:30 and the open one, oldest first, each heading
// anchored `id="s-HHMM"` and `.chat-session` for chat.js), the composer band; the AI button without
// the bottom chat, marked data-page="voice". No Older link: the days replace 351's paging. An
// older day (`world.pageKind = "olderDay"`) is marked `data-voice-before` (not the newest page).
// The document is 3000 px tall in an 800 px window. Round 3 (R19) took the site footer out.
// Task 372 (R1): the section says the day it shows in `data-voice-day` (chat.rs): the newest
// page's is 2026-11-29 (its conversations' day), the older day's 2026-11-28; `world.day` sets
// another; `world.day = null` is the empty `/` (no conversations at all): no day, an empty log.
function voicePageDom(doc, e, button, pie) {
  const html = e(
    "html",
    null,
    e("head", null, e("title", null, "Chat")),
    e(
      "body",
      null,
      e("header.bar", null, e("a#home", { href: "/" }, "Home"), e("input#search", { type: "search" }), ...barEnd(e)),
      e("main#main", { "data-live": "", tabindex: "-1" }, voicePageSection(e)),
      ...paletteDom(e),
      e("div#voice.voice", { "data-activity": "idle", "data-page": "voice" }, button, pie),
      e("div#toasts.toasts", { "aria-live": "polite" })
    )
  );
  html.scrollHeight = 3000;
  html.clientHeight = 800;
  doc.appendChild(html);
  return doc;
}

// What <main> holds on the chat page, as the server renders it: the section with its log and its
// composer. Task 424: a live swap puts a fresh copy of it in place (swapChatPage).
function voicePageSection(e) {
  const said = (l) => e("li.voice-bubble." + (l.who === "iter" ? "iter" : "user"), null, l.text);
  const older = conversation("2026-11-29/1130", "d");
  const day = world.day !== undefined ? world.day : world.pageKind === "olderDay" ? "2026-11-28" : "2026-11-29";
  const log = e(
    "ol.voice-list.voice-log",
    { "data-voice-log": "" },
    ...(day === null
      ? []
      : [
          // task 358, round 3 (R23): a divider is the session's time only
          e("li.voice-started.chat-session", { id: "s-1130", "data-voice-conversation": older.id }, older.started.slice(11)),
          ...older.lines.map(said),
          e("li.voice-started.chat-session", { id: "s-1405", "data-voice-conversation": OPEN.id }, OPEN.started.slice(11)),
          ...OPEN.lines.map(said),
        ])
  );
  const section = { "data-voice-page": "" };
  if (world.pageKind === "olderDay") section["data-voice-before"] = "";
  if (day !== null) section["data-voice-day"] = day;
  return e(
    "section.voice-page",
    section,
    log,
    e(
      "form.voice-page-send.voice-dock",
      { "data-voice-page-send": "", method: "post", action: "/voice/send" },
      // round 4 (R36): no Send button, the AI button sends
      e("textarea#text", { name: "text" }),
      // task 358, round 3 (R27)
      ...micParts(e)
    )
  );
}

// Task 358, round 3 (R27): what each composer holds after its field, as voice.rs and chat.rs
// render it: the state word (`Listening`, `Thinking`, `Reading`, `Ingesting`), hidden until
// voice.js puts the chat in mic mode (and hides the field). Round 5 (R34): no level meter.
function micParts(e) {
  return [e("span.voice-state", { "data-voice-state": "", hidden: "" })];
}

// ---- the server ----------------------------------------------------------------------------------

function conversation(id, words) {
  return {
    id,
    started: id.replace("/", " "),
    session: "s-" + id,
    lines: [
      { at: "10:00:00", who: "user", text: "words " + words },
      { at: "10:00:03", who: "iter", text: "reply " + words },
    ],
  };
}

const HISTORY = {
  "": { conversations: [conversation("2026-11-29/1405", "e"), conversation("2026-11-29/1130", "d")], before: "c1" },
  c1: { conversations: [conversation("2026-11-28/1745", "c"), conversation("2026-11-28/0900", "b")], before: null },
};

// The open conversation: the newest of the history, gone on since.
const OPEN = {
  id: "2026-11-29/1405",
  started: "2026-11-29 14:05",
  lines: [
    { at: "14:05:00", who: "user", text: "words e" },
    { at: "14:05:03", who: "iter", text: "reply e" },
    { at: "14:06:00", who: "user", text: "List my tasks." },
    { at: "14:06:04", who: "iter", text: "You have three tasks." },
  ],
};

function quiet() {
  return { listening: false, starting: false, thinking: false, activity: "idle", waiting: 0, conversation: null, log: null, error: null };
}

class StorageStub {
  constructor(map) {
    this.map = map;
  }
  getItem(k) {
    return this.map.has(k) ? this.map.get(k) : null;
  }
  setItem(k, v) {
    this.map.set(k, String(v));
  }
  removeItem(k) {
    this.map.delete(k);
  }
  clear() {
    this.map.clear();
  }
  key(i) {
    return [...this.map.keys()][i] ?? null;
  }
  get length() {
    return this.map.size;
  }
}

function build() {
  const document = new DocumentStub();
  document.createElement = function (tag) {
    const el = DocumentStub.prototype.createElement.call(this, tag);
    el.style = styleStub(el);
    return el;
  };
  page(document);
  const window = new Listening();
  world.window = window;
  world.document = document;
  world.navigated = world.navigated || [];
  const path = world.pageKind === "voice" ? "/" : world.pageKind === "olderDay" ? "/chat/2026-11-28" : "/task/1";
  const loc = { origin: "http://127.0.0.1:3000", pathname: path, search: "", hash: "" };
  let href = "http://127.0.0.1:3000" + path;
  // Task 372 (R3, R4): a reload of this page (location.reload(), or a navigation to its own URL
  // by replace, assign or href) is recorded in `world.reloads`; a navigation is still in
  // `world.navigated` too. The harness does not load the next page itself: a scenario calls
  // navigate() to play it.
  world.reloads = [];
  const go = (how) => (v) => {
    const to = new URL(String(v), href);
    world.navigated.push(to.pathname);
    if (to.pathname + to.search === path) world.reloads.push(how);
  };
  Object.defineProperty(loc, "href", { get: () => href, set: go("href"), enumerable: true });
  loc.assign = go("assign");
  loc.replace = go("replace");
  loc.reload = () => world.reloads.push("reload");
  loc.toString = () => href;
  world.location = loc;
  world.fetches = [];
  world.toasts = [];
  world.pauseRefused = world.pauseRefused || false;
  world.captured = null;
  world.now = world.now || quiet();
  world.heard = world.heard || "";
  world.session = world.session || new Map();
  world.animated = [];
  world.styleWrites = [];
  world.reducedMotion = world.reducedMotion || false;
  live.ElementStub.prototype.select = function () {};

  live.ElementStub.prototype.setPointerCapture = function () {
    world.captured = this;
  };
  live.ElementStub.prototype.releasePointerCapture = function () {
    if (world.captured === this) world.captured = null;
  };
  live.ElementStub.prototype.hasPointerCapture = function () {
    return world.captured === this;
  };
  // Scrolls (R14): what was scrolled into view, and where the window was scrolled to.
  world.intoView = [];
  world.windowScrolls = [];
  live.ElementStub.prototype.scrollIntoView = function () {
    world.intoView.push(this);
  };
  live.ElementStub.prototype.animate = function () {
    world.animated.push(this);
    return { finished: Promise.resolve(), cancel() {}, onfinish: null };
  };

  function answer(status, body) {
    const text = typeof body === "string" ? body : JSON.stringify(body);
    return Promise.resolve({
      ok: status >= 200 && status < 300,
      status,
      redirected: false,
      headers: { get: (n) => (/content-type/i.test(n) ? "application/json" : null) },
      json: () => Promise.resolve(JSON.parse(text)),
      text: () => Promise.resolve(text),
    });
  }

  function fetch(input, init) {
    const url = new URL(String(input && input.url ? input.url : input), world.location.href);
    const method = ((init && init.method) || "GET").toUpperCase();
    world.fetches.push({ path: url.pathname, query: url.search, method, body: init && init.body });
    if (method === "GET" && url.pathname === "/voice/history") {
      return answer(200, HISTORY[url.searchParams.get("before") || ""] || { conversations: [], before: null });
    }
    if (method === "GET" && url.pathname === "/voice/now") return answer(200, world.now);
    // task 357 (R5): the loop's draft of what the user is saying
    if (method === "GET" && url.pathname === "/voice/heard") return answer(200, { text: world.heard });
    // the palette's query (search.js): no page matches
    if (method === "GET" && url.pathname === "/search") return answer(200, []);
    if (method === "POST" && url.pathname === "/voice/send") return answer(202, { ok: true });
    if (method === "POST" && url.pathname === "/voice/listen/start") {
      world.now = { ...world.now, listening: true, activity: "listening" };
      return answer(202, { ok: true });
    }
    if (method === "POST" && url.pathname === "/voice/listen/stop") {
      world.now = { ...world.now, listening: false, activity: "idle" };
      return answer(202, { ok: true });
    }
    // R30: pause and resume the whole loop; a pause with listen off is a 409
    if (method === "POST" && url.pathname === "/voice/listen/pause") {
      if (world.pauseRefused || !world.now.listening) return answer(409, "iter listen is not running.");
      world.now = { ...world.now, activity: "paused" };
      return answer(200, { paused: true });
    }
    if (method === "POST" && url.pathname === "/voice/listen/resume") {
      if (world.now.listening) world.now = { ...world.now, activity: "listening" };
      return answer(200, { paused: false });
    }
    return answer(404, "not found");
  }

  // What `new FormData(form)` gives: the named fields' values.
  class FormDataStub {
    constructor(form) {
      this.pairs = [];
      if (form) form.querySelectorAll("input, textarea, select").forEach((el) => el.name && this.pairs.push([el.name, el.value]));
    }
    get(name) {
      const p = this.pairs.find(([k]) => k === name);
      return p ? p[1] : null;
    }
    append(k, v) {
      this.pairs.push([k, String(v)]);
    }
    set(k, v) {
      this.pairs = this.pairs.filter(([n]) => n !== k);
      this.pairs.push([k, String(v)]);
    }
    has(k) {
      return this.pairs.some(([n]) => n === k);
    }
    entries() {
      return this.pairs[Symbol.iterator]();
    }
    [Symbol.iterator]() {
      return this.pairs[Symbol.iterator]();
    }
  }

  Object.assign(window, {
    window,
    self: window,
    document,
    location: world.location,
    navigator: { userAgent: "node" },
    fetch,
    URL,
    URLSearchParams,
    FormData: FormDataStub,
    Event: EventStub,
    CustomEvent: CustomEventStub,
    KeyboardEvent: KeyEventStub,
    MouseEvent: PointerEventStub,
    PointerEvent: PointerEventStub,
    WheelEvent: PointerEventStub,
    FocusEvent: EventStub,
    innerWidth: 1280,
    innerHeight: 800,
    scrollX: 0,
    scrollY: 0,
    pageYOffset: 0,
    scrollTo: (x, y) => world.windowScrolls.push({ to: x && typeof x === "object" ? x.top : y }),
    scroll: (x, y) => world.windowScrolls.push({ to: x && typeof x === "object" ? x.top : y }),
    scrollBy: (x, y) => world.windowScrolls.push({ by: x && typeof x === "object" ? x.top : y }),
    sessionStorage: new StorageStub(world.session),
    localStorage: new StorageStub(new Map()),
    // R58: `world.reducedMotion` makes (prefers-reduced-motion: reduce) match
    matchMedia: (q) => ({
      matches: !!world.reducedMotion && /prefers-reduced-motion\s*:\s*reduce/.test(String(q)),
      media: String(q),
      addEventListener() {},
      removeEventListener() {},
      addListener() {},
      removeListener() {},
    }),
    MutationObserver: MutationObserverStub,
    getComputedStyle: () => ({ getPropertyValue: () => "" }),
    CSS: { escape: (s) => String(s).replace(/["\\#.:\[\]()]/g, "\\$&") },
    setTimeout: (fn, ms) => live.setTimer(fn, ms, false),
    setInterval: (fn, ms) => live.setTimer(fn, ms, true),
    clearTimeout: live.clearTimer,
    clearInterval: live.clearTimer,
    requestAnimationFrame: (fn) => live.setTimer(() => fn(live.clock.now), 16, false),
    cancelAnimationFrame: live.clearTimer,
    queueMicrotask,
    console,
    JSON,
    iterToast: (kind, text) => world.toasts.push({ kind, text }),
  });
  window.top = window;
  window.parent = window;
  return window;
}

// ---- round 6: a MutationObserver that hears attribute changes (R52) ------------------------------
//
// What a script may watch to learn that the palette opened (`palette-open` on <html>, `inert` on
// the bar and <main>): attribute records, as a browser gives them, delivered in a microtask. Child
// list changes are not recorded.
const OBSERVERS = [];
class MutationObserverStub {
  constructor(fn) {
    this.fn = fn;
    this.targets = [];
    this.queue = [];
  }
  observe(target, options) {
    this.targets.push({ target, options: options || {} });
    if (!OBSERVERS.includes(this)) OBSERVERS.push(this);
  }
  disconnect() {
    this.targets = [];
    this.queue = [];
    const i = OBSERVERS.indexOf(this);
    if (i >= 0) OBSERVERS.splice(i, 1);
  }
  takeRecords() {
    const q = this.queue;
    this.queue = [];
    return q;
  }
}
function attributeChanged(node, name, oldValue) {
  OBSERVERS.forEach((o) => {
    const hears = o.targets.some(({ target, options }) => {
      const watches = options.attributes || options.attributeFilter || options.attributeOldValue;
      if (!watches) return false;
      if (options.attributeFilter && !options.attributeFilter.includes(name)) return false;
      return target === node || (options.subtree && target.contains && target.contains(node));
    });
    if (!hears) return;
    o.queue.push({ type: "attributes", target: node, attributeName: name, oldValue });
    if (o.queue.length === 1) {
      queueMicrotask(() => {
        const records = o.takeRecords();
        if (records.length && OBSERVERS.includes(o)) o.fn(records, o);
      });
    }
  });
}
(function hearAttributes() {
  const proto = live.ElementStub.prototype;
  const set = proto.setAttribute;
  const remove = proto.removeAttribute;
  proto.setAttribute = function (n, v) {
    const old = this.getAttribute(n);
    const r = set.call(this, n, v);
    if (old !== String(v)) attributeChanged(this, n, old);
    return r;
  };
  proto.removeAttribute = function (n) {
    const had = this.hasAttribute(n);
    const old = this.getAttribute(n);
    const r = remove.call(this, n);
    if (had) attributeChanged(this, n, old);
    return r;
  };
})();

// Task 424: the siblings a browser's nodes have (as chat_js's harness gives them): the chat page's
// render replaces the bubbles after the open conversation's heading by walking `nextSibling`, so
// without them a redraw (after a live swap) would only add a second copy.
for (const [name, step, elementsOnly] of [
  ["nextSibling", 1, false],
  ["previousSibling", -1, false],
  ["nextElementSibling", 1, true],
  ["previousElementSibling", -1, true],
]) {
  Object.defineProperty(live.NodeStub.prototype, name, {
    get() {
      const p = this.parentNode;
      if (!p) return null;
      for (let i = p.childNodes.indexOf(this) + step; i >= 0 && i < p.childNodes.length; i += step) {
        if (!elementsOnly || p.childNodes[i].nodeType === 1) return p.childNodes[i];
      }
      return null;
    },
    configurable: true,
  });
}

// Round 6 (R53): the early restore. Every page loads it synchronously at the top of <body>, before
// #voice exists, and it marks <html> from sessionStorage `iter.voice` before the first paint. The
// harness finds it as the scripts next to voice.js that read `iter.voice` (voice.js itself aside):
// its file name is the develop run's choice.
function earlyScripts() {
  const dir = path.dirname(SCRIPT);
  return fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".js") && f !== path.basename(SCRIPT) && f !== "search.js")
    .map((f) => path.join(dir, f))
    .filter((f) => /iter\.voice/.test(fs.readFileSync(f, "utf8")))
    .sort();
}

// Builds the page and runs its scripts in the order a browser does: search.js (loaded at the top of
// <body>, synchronously) and the early restore (R53), both while #voice is not parsed yet; then
// voice.js as a deferred script, up to DOMContentLoaded; then lets only promises settle (no timer
// runs: what shows now shows at the first paint). `world.early` records what <html> carried once
// the synchronous scripts ran, before voice.js.
let SCRIPT = null;
async function boot() {
  OBSERVERS.length = 0;
  const window = build();
  const context = vm.createContext(window);
  world.document.readyState = "loading";
  const v = world.document.getElementById("voice");
  const parent = v.parentNode;
  const after = parent.childNodes[parent.childNodes.indexOf(v) + 1] || null;
  parent.removeChild(v);
  const search = path.join(path.dirname(SCRIPT), "search.js");
  if (fs.existsSync(search)) vm.runInContext(fs.readFileSync(search, "utf8"), context, { filename: search });
  const early = earlyScripts();
  early.forEach((f) => vm.runInContext(fs.readFileSync(f, "utf8"), context, { filename: f }));
  const html = world.document.documentElement;
  world.early = { scripts: early, classes: html.className, attributes: [...html.attrs.keys()] };
  if (after) parent.insertBefore(v, after);
  else parent.appendChild(v);
  world.document.readyState = "interactive";
  vm.runInContext(fs.readFileSync(SCRIPT, "utf8"), context, { filename: SCRIPT });
  world.document.readyState = "complete";
  world.document.dispatchEvent(new EventStub("DOMContentLoaded", { bubbles: true }));
  await flush();
}

// A navigation to another page: `pagehide` on this one, its timers gone, then the next page with
// the same sessionStorage and the server as it is.
async function navigate() {
  world.window.dispatchEvent(new EventStub("pagehide"));
  await flush();
  live.clock.timers = [];
  await boot();
}

// ---- driving it ----------------------------------------------------------------------------------

const $ = (sel) => world.document.querySelector(sel);
const voice = () => $("#voice");
const button = () => $("#voice-button");
const pie = () => $("#voice-pie");
const chat = () => $("#voice-chat");
const list = () => $("[data-voice-list]");
const compose = () => $("[data-voice-compose]");
const field = () => $("[data-voice-compose] textarea, [data-voice-compose] input");
const status = () => $("[data-voice-status]");
const badge = () => $(".voice-badge");
const dot = (feature) => $('.voice-dot[data-voice-feature="' + feature + '"]');

function shown(el) {
  for (let x = el; x && x.nodeType === 1; x = x.parentNode) if (x.hasAttribute("hidden")) return false;
  return true;
}

function centre(el) {
  const r = el.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
}

// The element under (x, y): a shown dot or the button, else the body.
function at(x, y) {
  const hits = [...world.document.querySelectorAll(".voice-dot"), button()].filter((el) => {
    if (!shown(el)) return false;
    const r = el.getBoundingClientRect();
    return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
  });
  return hits[0] || world.document.body;
}

function pointer(type, x, y, target) {
  const to = target || world.captured || at(x, y);
  const ev = new PointerEventStub(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, buttons: type === "pointerup" ? 0 : 1 });
  to.dispatchEvent(ev);
  return { to, ev };
}

// The mouse moved to (x, y) with no button down: pointermove and mousemove on what is under it.
function hover(x, y) {
  const to = at(x, y);
  to.dispatchEvent(new PointerEventStub("pointermove", { bubbles: true, clientX: x, clientY: y }));
  to.dispatchEvent(new PointerEventStub("mousemove", { bubbles: true, clientX: x, clientY: y }));
}

function commonAncestor(a, b) {
  for (let x = a; x; x = x.parentNode) if (x.contains(b)) return x;
  return world.document.body;
}

// A press at `from`, moves through `path`, a release at the last point; then the click a browser
// fires on what the press and the release share. Returns the click event.
async function drag(from, ...path) {
  const down = pointer("pointerdown", from.x, from.y);
  world.document.dispatchEvent(new PointerEventStub("mousedown", { clientX: from.x, clientY: from.y }));
  let last = from;
  for (const p of path) {
    pointer("pointermove", p.x, p.y);
    last = p;
    await advance(16);
  }
  const up = pointer("pointerup", last.x, last.y);
  world.captured = null;
  const target = commonAncestor(down.to, up.to);
  const click = new PointerEventStub("click", { bubbles: true, cancelable: true, clientX: last.x, clientY: last.y, detail: 1 });
  target.dispatchEvent(click);
  await advance(50);
  return click;
}

// The browser's native drag of `el` (the link or its icon), started during a press: `dragstart`,
// and when nothing prevented it the pointer is cancelled. Returns whether the drag was prevented.
function nativeDrag(el) {
  const ev = new EventStub("dragstart", { bubbles: true, cancelable: true });
  el.dispatchEvent(ev);
  if (ev.defaultPrevented) return true;
  const to = world.captured || button();
  to.dispatchEvent(new PointerEventStub("pointercancel", { bubbles: true, cancelable: false }));
  world.captured = null;
  return false;
}

// The chat's scrollers (the chat and its list) laid out as `scrollHeight` of content in a
// `clientHeight` box, scrolled to `scrollTop`.
function layout(scrollHeight, clientHeight, scrollTop) {
  for (const el of [chat(), list()]) {
    el.scrollHeight = scrollHeight;
    el.clientHeight = clientHeight;
    el.scrollTop = scrollTop == null ? Math.max(0, scrollHeight - clientHeight) : scrollTop;
  }
}

// The chat's scrollers scrolled to `top`, with a scroll event on each.
async function scrollTo(top) {
  for (const el of [chat(), list()]) {
    el.scrollTop = top;
    el.dispatchEvent(new EventStub("scroll"));
  }
  await advance(300);
}

// A click on `el`: through the geometry for the button and the dots (placed), straight on it for
// the chat's own controls (the stub does no layout).
async function clickOn(el) {
  if (el._placed) return drag(centre(el));
  pointer("pointerdown", 0, 0, el);
  pointer("pointerup", 0, 0, el);
  world.captured = null;
  const click = new PointerEventStub("click", { bubbles: true, cancelable: true, detail: 1 });
  el.dispatchEvent(click);
  // a browser follows a link whose click nothing prevented
  if (el.tagName === "A" && !click.defaultPrevented && el.getAttribute("href")) {
    world.navigated.push(new URL(el.getAttribute("href"), world.location.href).pathname);
  }
  await advance(50);
  return click;
}

// A key pressed on the focused element; Enter on a link or a button (and Space on a button) then
// clicks it, as a browser does, unless the keydown was prevented. Returns the keydown.
async function press(key) {
  const el = world.document.activeElement;
  const ev = new KeyEventStub("keydown", { bubbles: true, cancelable: true, key });
  el.dispatchEvent(ev);
  const activates = (key === "Enter" && (el.tagName === "A" || el.tagName === "BUTTON")) || (key === " " && el.tagName === "BUTTON");
  if (activates && !ev.defaultPrevented) {
    el.dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true, detail: 0 }));
  }
  el.dispatchEvent(new KeyEventStub("keyup", { bubbles: true, cancelable: true, key }));
  await advance(50);
  return ev;
}

// Q down on the focused element (with the repeats a held key fires while `hold` ms pass), then
// Q up. `between` runs while it is down. Returns the first keydown.
async function holdQ(hold, between) {
  const el = () => world.document.activeElement;
  const down = new KeyEventStub("keydown", { bubbles: true, cancelable: true, key: "q", code: "KeyQ" });
  el().dispatchEvent(down);
  await advance(16);
  if (between) await between();
  let waited = 16;
  while (waited < hold) {
    const step = Math.min(50, hold - waited);
    await advance(step);
    waited += step;
    if (waited < hold) el().dispatchEvent(new KeyEventStub("keydown", { bubbles: true, cancelable: true, key: "q", code: "KeyQ", repeat: true }));
  }
  el().dispatchEvent(new KeyEventStub("keyup", { bubbles: true, cancelable: true, key: "q", code: "KeyQ" }));
  await advance(50);
  return down;
}

function pieOpen(why) {
  check(shown(pie()), why + ": the dots show");
  check(button().getAttribute("aria-expanded") === "true", why + ": the button says it is expanded (" + button().getAttribute("aria-expanded") + ")");
}

function pieClosed(why) {
  check(!shown(pie()), why + ": the dots are hidden");
  check(button().getAttribute("aria-expanded") !== "true", why + ": the button says it is collapsed");
}

// The chat is open (and `#voice` says so), in `mode`: chat shows the composer, talk the composer
// and the status. Round 3 (R29) adapted it: one composer, also in talk mode (it no longer gives
// its place to the status), and the status a small line beside it.
function chatOn(mode, why) {
  check(shown(chat()), why + ": the chat is open");
  check(voice().hasAttribute("data-open"), why + ": #voice has no data-open while the chat is open");
  if (mode === "chat") {
    check(shown(compose()), why + ": the composer shows in chat mode");
  } else if (mode === "talk") {
    // round 8 (R61): no status line shows in talk mode any more; the button's icon tells it
    check(!status(), why + ": a status line is in the chat (R61: the button's icon tells the state)");
    check(shown(compose()), why + ": the composer is hidden in talk mode (R29: the chat always has its write bar)");
  }
}

function chatClosed(why) {
  check(!shown(chat()), why + ": the chat is closed");
  check(!voice().hasAttribute("data-open"), why + ": #voice still says data-open");
}

function expanded() {
  return chat().hasAttribute("data-expanded");
}

function fetchesOf(path) {
  return world.fetches.filter((f) => f.path === path);
}

function bodyText(body) {
  if (body == null) return "";
  if (typeof body.get === "function") return "text=" + body.get("text");
  return String(body);
}

function textOf(el) {
  return el.textContent.replace(/\s+/g, " ");
}

function bubbles(who) {
  return list().querySelectorAll(".voice-bubble." + who);
}

function saved() {
  const raw = world.session.get("iter.voice");
  if (raw == null) return null;
  try {
    return JSON.parse(raw);
  } catch (e) {
    throw new Error("sessionStorage iter.voice is not JSON: " + raw);
  }
}

async function openChat() {
  await clickOn(button());
  await clickOn(dot("chat"));
  chatOn("chat", "opened the chat");
  await advance(1600);
}

async function scrollBack() {
  const ev = new PointerEventStub("wheel", { bubbles: true, cancelable: true, deltaY: -120, clientX: 640, clientY: 760 });
  list().dispatchEvent(ev);
  await advance(300);
}

// A press on the page outside #voice (the page's heading), as a mouse gives it.
async function pressOutside() {
  const target = $("#main h1");
  pointer("pointerdown", 200, 200, target);
  world.document.dispatchEvent(new PointerEventStub("mousedown", { clientX: 200, clientY: 200 }));
  pointer("pointerup", 200, 200, target);
  world.captured = null;
  target.dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true, clientX: 200, clientY: 200, detail: 1 }));
  await advance(50);
}

// Q held on the page at (600, 400), the mouse moved towards `feature`'s dot of the pie at the
// cursor, then Q let go: picks it (R2), whatever the chat is doing.
async function qPick(feature) {
  world.document.body.focus();
  hover(600, 400);
  const [dx, dy] = FAN.cursor[feature];
  await holdQ(300, async () => hover(600 + dx * 0.9, 400 + dy * 0.9));
}

// The composer holds `text` now, as typing (or clearing) it leaves it: an input event.
async function typeInto(text) {
  field().focus();
  field().value = text;
  field().dispatchEvent(new EventStub("input", { bubbles: true }));
  await advance(100);
}

function posts(path) {
  return world.fetches.filter((f) => f.method === "POST" && f.path === path);
}

function badgeLabel() {
  return [badge().getAttribute("aria-label"), badge().getAttribute("title"), button().getAttribute("aria-label")].filter(Boolean).join(" | ");
}

// ---- scenarios -----------------------------------------------------------------------------------

// ---- task 358, round 3: mic mode and text mode --------------------------------------------------
//
// In the open bottom chat and on the chat page alike the composer is in one of two modes (R25-R27):
// text mode (iter listen off, or paused) shows the text field; mic mode (iter listen runs and is
// not paused) hides the field (`hidden` on it or a wrapper inside the form) and shows, in its place,
// the agent's state in one word (`[data-voice-state]`: Listening, Thinking, Reading for talking,
// Ingesting). The form itself stays shown. Round 5 (R34): no level meter, R28 withdrawn.

// The composer of the bottom chat, or of the chat page.
function composerOf(onPage) {
  return onPage ? $("[data-voice-page-send]") : compose();
}

function micPart(onPage, part) {
  return composerOf(onPage).querySelector(part);
}

function inMic(onPage, why) {
  const form = composerOf(onPage);
  check(shown(form), why + ": the composer's form is hidden (it holds mic mode's word)");
  check(!shown(form.querySelector("textarea")), why + ": mic mode: the text field still shows (R27: the state word takes its place)");
  const word = micPart(onPage, "[data-voice-state]");
  check(word && shown(word), why + ": mic mode: the state word does not show");
}

function inText(onPage, why) {
  const form = composerOf(onPage);
  check(shown(form) && shown(form.querySelector("textarea")), why + ": text mode: the text field does not show (R26)");
  const el = micPart(onPage, "[data-voice-state]");
  check(!el || !shown(el), why + ": text mode: [data-voice-state] still shows");
}

function stateWord(onPage) {
  const el = micPart(onPage, "[data-voice-state]");
  return el ? el.textContent.trim() : "";
}

const slot = () => $("[data-voice-slot]");

const scenarios = {
  // R1 (347 R2, kept): a click on the resting button shows the three dots (chat, talk, open) round
  // it, placed "top", and does not follow its /voice link.
  async a_click_shows_the_dots_and_does_not_leave_the_page() {
    pieClosed("at load");
    chatClosed("at load");
    const features = [...world.document.querySelectorAll(".voice-dot")].map((d) => d.getAttribute("data-voice-feature"));
    check(JSON.stringify(features) === '["chat","talk","open"]', "the dots are chat, talk, open: " + JSON.stringify(features));
    const click = await clickOn(button());
    check(click.defaultPrevented, "the click on the button did not stay on the page (its /voice link was followed)");
    pieOpen("after a click on the button");
    check(pie().getAttribute("data-place") === "top", "the pie round the resting button is placed top, not " + pie().getAttribute("data-place"));
    chatClosed("a click on the button opens nothing yet");
    check(world.navigated.length === 0, "a click on the button navigated: " + world.navigated);
  },

  // R1, R3, R5 (replaces 347's a_click_on_a_dot_opens_its_feature): the chat dot opens the chat
  // in chat mode with the composer focused; #voice says data-open; the dots fold.
  async a_click_on_chat_opens_the_chat() {
    await clickOn(button());
    await clickOn(dot("chat"));
    chatOn("chat", "after a click on Chat");
    pieClosed("once the chat is open");
    check(world.document.activeElement === field(), "focus is in the composer, not " + describe(world.document.activeElement));
  },

  // R1 (347 R2, kept with the new dots): press on the button, drag, release: the dot nearest the
  // release point is picked, even off the dot. Left is Chat; down is Open, which goes to the chat
  // page (task 358, R13: `/`, no longer /voice).
  async a_release_picks_the_nearest_dot() {
    await drag(centre(button()), { x: 1220, y: 30 }, { x: 1150, y: 35 });
    chatOn("chat", "released left of the button, nearest Chat");
    await clickOn($("[data-voice-close]"));
    chatClosed("after Close");
    await drag(centre(button()), { x: 1244, y: 60 }, { x: 1240, y: 130 });
    check(world.navigated.includes("/"), "released below the button, nearest Open: no navigation to the chat, /: " + JSON.stringify(world.navigated));
  },

  // R1 (347 R2, kept): a press dragged back onto the button and released there leaves the dots
  // open, nothing picked.
  async a_release_on_the_button_leaves_the_dots_open() {
    await drag(centre(button()), { x: 1200, y: 30 }, { x: 1246, y: 26 });
    pieOpen("released on the button");
    chatClosed("nothing opens on a release on the button");
  },

  // R1 (347 R2, kept): Esc on a dot folds the dots and gives focus back to the button.
  async escape_closes_the_dots() {
    await clickOn(button());
    pieOpen("after a click");
    dot("talk").focus();
    await press("Escape");
    pieClosed("after Esc");
    check(world.document.activeElement === button(), "focus is back on the button, not " + describe(world.document.activeElement));
  },

  // R1 (new, #352): Esc folds the dots wherever the focus is: on the button after a click, and on
  // the page after Q opened them. Fails with 347's script: only the pie hears Esc.
  async escape_folds_the_dots_wherever_the_focus_is() {
    button().focus();
    await clickOn(button());
    pieOpen("after a click");
    await press("Escape");
    pieClosed("after Esc with the focus on the button");
    world.document.body.focus();
    hover(600, 400);
    await holdQ(60);
    pieOpen("after a tap on Q");
    await press("Escape");
    pieClosed("after Esc with the focus on the page");
  },

  // R1 (347 R2, kept with the new dots): Enter on the button opens the dots with focus on the
  // first; the arrows move between them; Enter picks the focused one.
  async the_dots_are_reached_with_the_keyboard() {
    button().focus();
    await press("Enter");
    pieOpen("after Enter on the button");
    check(world.document.activeElement === dot("chat"), "focus is on the first dot, not " + describe(world.document.activeElement));
    await press("ArrowRight");
    check(world.document.activeElement === dot("talk"), "ArrowRight moves to Talk, not " + describe(world.document.activeElement));
    await press("ArrowLeft");
    check(world.document.activeElement === dot("chat"), "ArrowLeft moves back to Chat, not " + describe(world.document.activeElement));
    await press("ArrowDown");
    await press("ArrowDown");
    check(world.document.activeElement === dot("open"), "ArrowDown twice reaches Open, not " + describe(world.document.activeElement));
    await press("ArrowUp");
    check(world.document.activeElement === dot("talk"), "ArrowUp moves back to Talk, not " + describe(world.document.activeElement));
    await press("Enter");
    chatOn("talk", "after Enter on Talk");
  },

  // R1 (347 R12 round 2, kept): the dragstart a browser fires on the button's link or icon is
  // prevented, so a press dragged towards a dot reaches its release and picks the nearest dot.
  async a_drag_from_the_button_is_not_a_native_link_drag() {
    const from = centre(button());
    pointer("pointerdown", from.x, from.y);
    world.document.dispatchEvent(new PointerEventStub("mousedown", { clientX: from.x, clientY: from.y }));
    pointer("pointermove", 1225, 32);
    await advance(16);
    const prevented = nativeDrag(button().querySelector("svg"));
    check(prevented, "the dragstart on the button's icon was not prevented: the browser drags the /voice link and the press never reaches its release");
    const link = new EventStub("dragstart", { bubbles: true, cancelable: true });
    button().dispatchEvent(link);
    check(link.defaultPrevented, "the dragstart on the button itself was not prevented");
    pointer("pointermove", 1180, 32);
    await advance(16);
    const up = pointer("pointerup", 1150, 35);
    world.captured = null;
    commonAncestor(button(), up.to).dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true, clientX: 1150, clientY: 35, detail: 1 }));
    await advance(50);
    chatOn("chat", "pressed on the button, dragged left and released nearest Chat");
  },

  // R1 (347 R12 round 2, kept): a press the browser cancels picks no dot, even when a stray
  // pointerup comes later; a click on a dot still works after it.
  async a_cancelled_press_picks_nothing() {
    const from = centre(button());
    pointer("pointerdown", from.x, from.y);
    pointer("pointermove", 1200, 32);
    await advance(16);
    button().dispatchEvent(new PointerEventStub("pointercancel", { bubbles: true }));
    world.captured = null;
    await advance(50);
    button().dispatchEvent(new PointerEventStub("pointerup", { bubbles: true, cancelable: true, clientX: 1150, clientY: 35 }));
    await advance(50);
    chatClosed("a cancelled press opened the chat");
    await clickOn(dot("chat"));
    chatOn("chat", "a click on a dot after a cancelled press");
  },

  // R2 (new): Q held on the page opens the pie at the mouse (data-place "cursor", placed at the
  // mouse); moving up and letting Q go picks Talk, the dot nearest the mouse.
  async holding_q_opens_the_pie_at_the_mouse_and_release_picks() {
    world.document.body.focus();
    hover(600, 400);
    const down = await holdQ(300, async () => {
      pieOpen("while Q is held");
      check(pie().getAttribute("data-place") === "cursor", "the pie opened by Q is placed cursor, not " + pie().getAttribute("data-place"));
      const anchor = cursorAnchor(pie());
      check(anchor && Math.abs(anchor.x - 600) < 1 && Math.abs(anchor.y - 400) < 1, "the pie is centred on the mouse (600, 400): style " + JSON.stringify(pie().style));
      hover(605, 330);
    });
    check(down.defaultPrevented, "the Q that opened the pie was not prevented (it would type into the page)");
    pieClosed("after Q was let go");
    chatOn("talk", "let go nearest Talk");
    check(fetchesOf("/voice/listen/start").length === 1, "Talk starts iter listen: " + JSON.stringify(world.fetches));
  },

  // R2 (new): a quick tap on Q, without moving, leaves the pie open at the mouse for a click.
  async a_tap_on_q_leaves_the_pie_open() {
    world.document.body.focus();
    hover(600, 400);
    await holdQ(80);
    pieOpen("after a tap on Q");
    chatClosed("a tap picks nothing");
    await advance(1000);
    pieOpen("a second after the tap");
    await clickOn(dot("chat"));
    chatOn("chat", "a click on Chat after a tap on Q");
  },

  // R2 (new): Q inside a text field, a textarea (the page's and the chat's own composer) or a
  // contenteditable types a q: no pie, the key not prevented.
  async q_in_a_field_types_normally() {
    for (const sel of ["#search", "#note", "#editor"]) {
      $(sel).focus();
      const down = await holdQ(300, async () => hover(600, 330));
      pieClosed("Q in " + sel);
      check(!down.defaultPrevented, "Q in " + sel + " was prevented: it would not type");
      chatClosed("Q in " + sel);
    }
    await openChat();
    field().focus();
    const down = await holdQ(300);
    pieClosed("Q in the composer");
    check(!down.defaultPrevented, "Q in the composer was prevented");
  },

  // R3 (new): data-open moves the button into the chat; Close closes the chat, takes data-open
  // off and gives focus back to the button. Round 3 (R29) adapted it: a click on the button in the
  // open chat (nothing to send, no listen) no longer opens the pie (placed bottom): it focuses the
  // composer; Q still opens the pie, at the mouse, and Esc folds only the pie. Task 358, round 3
  // (R25) adapted it: the click on the idle button with an empty composer no longer focuses the
  // composer, it starts the mic (one /voice/listen/start, nothing else posted).
  async the_button_moves_into_the_open_chat_and_back() {
    check(!voice().hasAttribute("data-open"), "no data-open at load");
    await openChat();
    world.document.body.focus();
    await clickOn(button());
    pieClosed("a click on the button inside the chat (R29: it never opens the pie there)");
    const posted = world.fetches.filter((f) => f.method === "POST").map((f) => f.path);
    check(
      posted.length === 1 && posted[0] === "/voice/listen/start",
      "task 358 (R25): a click on the idle button with an empty composer starts the mic, and posts nothing else: " + JSON.stringify(posted)
    );
    world.document.body.focus();
    hover(600, 400);
    await holdQ(80);
    pieOpen("Q in the open chat");
    check(pie().getAttribute("data-place") === "cursor", "Q's pie in the open chat is placed cursor, not " + pie().getAttribute("data-place"));
    await press("Escape");
    pieClosed("Esc");
    chatOn("chat", "Esc on the pie folds only the pie");
    await clickOn($("[data-voice-close]"));
    chatClosed("after Close");
    check(world.document.activeElement === button(), "focus is back on the button, not " + describe(world.document.activeElement));
  },

  // R4 (new): the chat shows only the latest agent line and the latest user line, as bubbles
  // (.voice-bubble.iter, .voice-bubble.user).
  async the_chat_shows_only_the_latest_two_lines_as_bubbles() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const iter = bubbles("iter");
    const user = bubbles("user");
    check(iter.length === 1, "one agent bubble, not " + iter.length + ": " + textOf(list()));
    check(user.length === 1, "one user bubble, not " + user.length + ": " + textOf(list()));
    check(textOf(iter[0]).includes("You have three tasks."), "the agent bubble is the latest reply: " + textOf(iter[0]));
    check(textOf(user[0]).includes("List my tasks."), "the user bubble is the latest words: " + textOf(user[0]));
    check(!textOf(list()).includes("reply e"), "an older line shows in the compact chat: " + textOf(list()));
  },

  // R5 (replaces 347's send_posts_the_text_and_stays): the composer posts the typed line to
  // /voice/send without leaving the page, empties itself, and the chat stays open.
  async chat_posts_the_typed_line_and_stays() {
    await openChat();
    field().focus();
    field().value = "Remember the milk.";
    field().dispatchEvent(new EventStub("input", { bubbles: true }));
    const submit = new EventStub("submit", { bubbles: true, cancelable: true });
    compose().dispatchEvent(submit);
    await advance(100);
    check(submit.defaultPrevented, "the composer was submitted as a navigation");
    const sent = fetchesOf("/voice/send");
    check(sent.length === 1 && sent[0].method === "POST", "one POST to /voice/send: " + JSON.stringify(world.fetches));
    const body = bodyText(sent[0].body);
    check(/text=Remember(\+|%20| )the(\+|%20| )milk\./.test(body), "the text is sent as `text`: " + body);
    check(field().value === "", "the field is emptied: " + JSON.stringify(field().value));
    chatOn("chat", "the chat stays open");
  },

  // R5 (replaces 347's talk_starts_and_stops_the_loop): Talk starts iter listen and shows its
  // status; Talk again stops it; Talk, then Close, stops it too. Round 3 (R29) adapted it: the
  // composer stays beside the status (chatOn), and Talk again is picked from Q's pie, since a
  // click on the button in the open chat pauses instead of opening the pie. Round 8 (R61) adapted
  // it: no status line says it listens; #voice's data-activity (the button's icon) does.
  async talk_starts_listen_and_talk_or_close_stops_it() {
    await clickOn(button());
    await clickOn(dot("talk"));
    check(fetchesOf("/voice/listen/start").length === 1, "Talk starts iter listen: " + JSON.stringify(world.fetches));
    await advance(2000);
    chatOn("talk", "after Talk");
    check(voice().getAttribute("data-activity") === "listening", "the button does not say it listens: data-activity=" + voice().getAttribute("data-activity"));
    await qPick("talk");
    check(fetchesOf("/voice/listen/stop").length === 1, "Talk again stops it: " + JSON.stringify(world.fetches));
    await advance(2000);
    await qPick("talk");
    check(fetchesOf("/voice/listen/start").length === 2, "Talk starts it again: " + JSON.stringify(world.fetches));
    await advance(2000);
    await clickOn($("[data-voice-close]"));
    check(fetchesOf("/voice/listen/stop").length === 2, "Close stops it: " + JSON.stringify(world.fetches));
    chatClosed("after Close");
  },

  // R5 (347 R10, kept): when the loop cannot run (an iter built without `voice`), the talk status
  // shows the log's last line. Round 8 (R61) adapted it: there is no status line and no error line
  // in the chat; the log's last line comes as an error toast.
  async talk_shows_why_the_loop_did_not_start() {
    world.now = { ...quiet(), log: "error: this iter was built without the voice feature" };
    await clickOn(button());
    await clickOn(dot("talk"));
    world.now = { ...quiet(), log: "error: this iter was built without the voice feature" };
    await advance(2000);
    check(
      world.toasts.some((t) => t.kind === "error" && t.text.includes("built without the voice feature")),
      "the log's last line is not said in an error toast: " + JSON.stringify(world.toasts)
    );
    check(!textOf(chat()).includes("built without the voice feature"), "the log's last line shows in the chat (R61: a toast, not a line): " + textOf(chat()));
  },

  // R4, R5 (347 R10, adapted to bubbles): while a reply is due the chat says thinking; then the
  // reply shows as the agent's bubble and thinking goes. Task 358, round 3 (R29) rewrote it (it
  // was the_chat_shows_thinking_then_the_reply): the list shows no "thinking" row or bubble while
  // the reply is due (mic mode's state word says it, outside the list); the reply then shows as
  // the agent's bubble.
  async the_chat_shows_the_reply_and_no_thinking_row() {
    world.now = {
      ...quiet(),
      listening: true,
      thinking: true,
      activity: "thinking",
      conversation: { id: "2026-11-29/1405", lines: [{ at: "14:05:00", who: "user", text: "List my tasks." }] },
    };
    await openChat();
    let text = textOf(list());
    check(text.includes("List my tasks."), "the user's line shows: " + text);
    check(
      !/thinking/i.test(text) && !list().querySelector(".voice-thinking"),
      "a reply is due: the list shows a thinking row (R29: the state lives in mic mode's word only): " + text
    );
    world.now = { ...world.now, thinking: false, activity: "listening", conversation: OPEN };
    await advance(2000);
    text = textOf(list());
    check(textOf(bubbles("iter")[0] || chat()).includes("You have three tasks."), "the reply shows as the agent's bubble: " + text);
    check(!/thinking/i.test(text), "no thinking once it answered: " + text);
  },

  // R6 (new; replaces 347's history_is_newest_first_and_loads_older_pages_on_scroll): a wheel up
  // on the compact chat expands it (data-expanded) and shows the open conversation's older lines;
  // scrolled to the top it loads /voice/history and then ?before=c1, once each, older above
  // newer, the open conversation not twice; past the last page it asks for nothing.
  async scrolling_back_expands_the_chat_and_loads_older_conversations() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    check(!expanded(), "the chat starts compact");
    layout(1000, 400);
    await scrollBack();
    check(expanded(), "a wheel up on the compact chat did not expand it (no data-expanded on #voice-chat)");
    let text = textOf(list());
    check(text.includes("reply e") && text.includes("List my tasks."), "expanded, the open conversation's older lines show: " + text);
    layout(1000, 400);
    await scrollTo(0);
    const first = fetchesOf("/voice/history").filter((f) => !/before=/.test(f.query));
    check(first.length === 1, "the first history page is asked for once: " + JSON.stringify(world.fetches));
    text = textOf(list());
    check(text.includes("words d"), "the older conversation shows: " + text);
    check(text.indexOf("words d") < text.indexOf("You have three tasks."), "older above newer: " + text);
    check(text.split("words e").length === 2, "the open conversation shows once, not again from the history: " + text);
    layout(1600, 400, 600);
    await scrollTo(0);
    const older = fetchesOf("/voice/history").filter((f) => /before=c1/.test(f.query));
    check(older.length === 1, "one ask for the older page (?before=c1): " + JSON.stringify(world.fetches));
    text = textOf(list());
    const order = ["words b", "words c", "words d", "You have three tasks."].map((w) => text.indexOf(w));
    check(order.every((i, k) => i >= 0 && (k === 0 || i > order[k - 1])), "oldest at the top, newest at the bottom: " + text);
    layout(2200, 400, 600);
    await scrollTo(0);
    check(fetchesOf("/voice/history").length === 2, "no ask past the last page: " + JSON.stringify(world.fetches));
  },

  // R6 (new): a touch drag down on the compact chat expands it too.
  async a_touch_drag_down_expands_the_chat() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const target = list();
    const touch = (type, y) => {
      const t = [{ clientX: 640, clientY: y, identifier: 1 }];
      const pointerType = { touchstart: "pointerdown", touchmove: "pointermove", touchend: "pointerup" }[type];
      target.dispatchEvent(new PointerEventStub(pointerType, { bubbles: true, cancelable: true, clientX: 640, clientY: y, pointerType: "touch", touches: t }));
      target.dispatchEvent(new PointerEventStub(type, { bubbles: true, cancelable: true, clientX: 640, clientY: y, touches: type === "touchend" ? [] : t }));
    };
    touch("touchstart", 700);
    await advance(16);
    touch("touchmove", 740);
    await advance(16);
    touch("touchmove", 790);
    await advance(16);
    touch("touchend", 790);
    await advance(300);
    check(expanded(), "a touch drag down on the compact chat did not expand it");
  },

  // R6 (new; replaces 347's history_fills_a_panel_that_does_not_overflow): expanded, a list that
  // does not fill the half page loads the older pages without a scroll, and stops at the last.
  // Round 4 (R35) adapted it: the list grows with what is put in it (20 px an item, staying
  // under its 400 px), as a browser measures it; it had a fixed 250 px, which a list that measures
  // right never keeps after a page is put in (see a_list_that_does_not_grow_stops_the_fill).
  async an_expanded_chat_fills_itself_when_it_does_not_overflow() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    layout(250, 400, 0);
    const l = list();
    Object.defineProperty(l, "scrollHeight", { get: () => l.children.length * 20, set() {}, configurable: true });
    await scrollBack();
    await advance(500);
    check(expanded(), "the chat expanded");
    const asked = fetchesOf("/voice/history");
    check(asked.filter((f) => /before=c1/.test(f.query)).length === 1, "the older page (?before=c1) is asked for once without a scroll: " + JSON.stringify(world.fetches));
    check(asked.length === 2, "nothing asked past the last page: " + JSON.stringify(world.fetches));
    const text = textOf(list());
    check(["words b", "words c", "words d"].every((w) => text.includes(w)), "both pages show: " + text);
  },

  // R6 (new): Esc in the expanded chat brings it back to compact (still open); Esc in the compact
  // chat closes it. Round 3 (R23) adapted its end: the collapse control is gone, a press outside
  // the chat collapses it instead.
  async escape_collapses_then_closes_the_chat() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    layout(1000, 400);
    await scrollBack();
    check(expanded(), "expanded");
    field().focus();
    await press("Escape");
    check(!expanded(), "Esc in the expanded chat did not collapse it");
    chatOn("chat", "Esc in the expanded chat leaves it open");
    await press("Escape");
    chatClosed("Esc in the compact chat");
    await openChat();
    layout(1000, 400);
    await scrollBack();
    check(expanded(), "expanded again");
    await pressOutside();
    check(!expanded(), "a press outside the chat did not collapse it");
    chatOn("chat", "collapsed, still open");
  },

  // R10 (new): while the chat is closed the button shows /voice/now's `waiting` in its badge, with
  // an aria-label that says it; at 0 the badge hides; while the chat is open it hides. Round 4
  // (R43) adapted it: the badge is a dot with no number, and the count is in the button's
  // aria-label (it showed "3" in the badge). Fails today: the badge holds the number.
  async the_badge_counts_the_agents_waiting() {
    world.now = { ...quiet(), waiting: 3 };
    await advance(6000);
    check(shown(badge()), "3 agents waiting: the badge is hidden");
    check(textOf(badge()).trim() === "", "R43: the badge is a dot, it shows no number: " + JSON.stringify(textOf(badge())));
    check(/3 agents waiting/i.test(button().getAttribute("aria-label") || ""), "the button's aria-label does not say 3 agents waiting: " + button().getAttribute("aria-label"));
    world.now = { ...quiet(), waiting: 0 };
    await advance(6000);
    check(!shown(badge()), "0 waiting: the badge shows " + textOf(badge()));
    check(!/agents? waiting/i.test(button().getAttribute("aria-label") || ""), "0 waiting: the button still says agents wait: " + button().getAttribute("aria-label"));
    world.now = { ...quiet(), waiting: 2 };
    await advance(6000);
    check(shown(badge()) && textOf(badge()).trim() === "", "2 waiting: the dot shows, no number: " + JSON.stringify(textOf(badge())));
    check(/2 agents waiting/i.test(button().getAttribute("aria-label") || ""), "2 waiting: " + button().getAttribute("aria-label"));
    await openChat();
    check(!shown(badge()), "the badge shows while the chat is open");
  },

  // R10 (replaces 347's now_is_polled_only_while_send_or_talk_is_open): /voice/now is polled
  // always: about every 5 s while the chat is closed, about every 1.5 s while it is open or iter
  // listen runs.
  async now_is_polled_every_5s_closed_and_1_5s_open_or_listening() {
    await advance(100);
    let before = fetchesOf("/voice/now").length;
    await advance(20000);
    const closed = fetchesOf("/voice/now").length - before;
    check(closed >= 3 && closed <= 5, "about every 5 s while closed (" + closed + " polls in 20 s)");
    await openChat();
    before = fetchesOf("/voice/now").length;
    await advance(6000);
    const open = fetchesOf("/voice/now").length - before;
    check(open >= 3 && open <= 5, "about every 1.5 s while open (" + open + " polls in 6 s)");
    await clickOn($("[data-voice-close]"));
    world.now = { ...quiet(), listening: true, activity: "listening" };
    await advance(6000);
    before = fetchesOf("/voice/now").length;
    await advance(6000);
    const listening = fetchesOf("/voice/now").length - before;
    check(listening >= 3 && listening <= 5, "about every 1.5 s while listen runs, chat closed (" + listening + " polls in 6 s)");
  },

  // R9, R10 (new): #voice carries /voice/now's activity in data-activity, as it changes.
  async the_button_follows_the_activity() {
    for (const activity of ["listening", "thinking", "talking", "idle"]) {
      world.now = { ...quiet(), listening: activity !== "idle", activity };
      await advance(6000);
      check(voice().getAttribute("data-activity") === activity, "activity " + activity + ": #voice says " + voice().getAttribute("data-activity"));
    }
  },

  // R11 (347 R3, adapted): a live swap (live.js replaces <main> and fires iter:live) leaves the
  // chat open in its mode, and the poll goes on.
  async the_chat_survives_a_live_swap() {
    await clickOn(button());
    await clickOn(dot("talk"));
    await advance(2000);
    $("#main").replaceChildren(h(world.document, "h1", null, "v2"));
    world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
    await advance(50);
    chatOn("talk", "after a live swap");
    const polled = fetchesOf("/voice/now").length;
    await advance(4000);
    check(fetchesOf("/voice/now").length > polled, "the chat still polls /voice/now after the swap");
  },

  // R12 (new): the chat's state is saved in sessionStorage `iter.voice` as it changes; after a
  // navigation the next page shows the chat open, expanded, with the unsent draft and the focus in
  // the composer (it had it), before any timer runs (the first paint), and without starting listen.
  async the_chat_comes_back_after_a_navigation() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const state = saved();
    check(state && state.open === true && state.mode === "chat", "opening the chat saved {open:true, mode:'chat'} in sessionStorage iter.voice: " + JSON.stringify(state));
    layout(1000, 400);
    await scrollBack();
    field().focus();
    field().value = "half a thou";
    field().dispatchEvent(new EventStub("input", { bubbles: true }));
    await advance(50);
    await navigate();
    chatOn("chat", "on the next page, before the first paint");
    check(expanded(), "on the next page the chat is still expanded");
    check(field().value === "half a thou", "the draft came back: " + JSON.stringify(field().value));
    check(world.document.activeElement === field(), "the composer had the focus and has it again, not " + describe(world.document.activeElement));
    check(!world.animated.includes(chat()), "the restored chat animated open");
    await advance(2000);
    check(fetchesOf("/voice/listen/start").length === 0, "a restored chat started listen");
  },

  // R12 (new): talk mode comes back after a navigation without starting listen again (it is its
  // own process), and the focus is not taken (the composer did not have it).
  async talk_comes_back_after_a_navigation_without_a_new_listen() {
    await clickOn(button());
    await clickOn(dot("talk"));
    await advance(2000);
    world.document.body.focus();
    const starts = fetchesOf("/voice/listen/start").length;
    check(starts === 1, "Talk started listen once: " + JSON.stringify(world.fetches));
    await navigate();
    chatOn("talk", "on the next page");
    check(world.document.activeElement === world.document.body, "the restored chat took the focus: " + describe(world.document.activeElement));
    await advance(3000);
    check(fetchesOf("/voice/listen/start").length === 0, "the next page started listen again: " + JSON.stringify(world.fetches));
    check(fetchesOf("/voice/listen/stop").length === 0, "the next page stopped listen: " + JSON.stringify(world.fetches));
    // round 8 (R61): the button's icon says it listens, not a status line
    check(voice().getAttribute("data-activity") === "listening", "the button does not say it listens: data-activity=" + voice().getAttribute("data-activity"));
  },

  // R16 (round 2): a wheel up on the chat's opaque core itself (between the bubbles, not on one)
  // expands it, as on a bubble; a touch drag down on the core too. Round 3 (R23) adapted it: it
  // collapses between the two with a press outside the chat, not the collapse control (gone).
  async a_wheel_on_the_chats_core_expands_it() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const core = $(".voice-core");
    check(core && chat().contains(core), "the chat has its core (.voice-core)");
    layout(1000, 400);
    core.dispatchEvent(new PointerEventStub("wheel", { bubbles: true, cancelable: true, deltaY: -120, clientX: 640, clientY: 720 }));
    await advance(300);
    check(expanded(), "a wheel up on the chat's core (between the bubbles) did not expand it");
    await pressOutside();
    check(!expanded(), "collapsed again");
    const t = (y) => [{ clientX: 640, clientY: y, identifier: 1 }];
    core.dispatchEvent(new PointerEventStub("touchstart", { bubbles: true, cancelable: true, touches: t(700) }));
    await advance(16);
    core.dispatchEvent(new PointerEventStub("touchmove", { bubbles: true, cancelable: true, touches: t(790) }));
    await advance(16);
    core.dispatchEvent(new PointerEventStub("touchend", { bubbles: true, cancelable: true, touches: [] }));
    await advance(300);
    check(expanded(), "a touch drag down on the chat's core did not expand it");
  },

  // R14 (round 2): the /voice page lands on the newest message: its last bubble is scrolled into
  // view (scrollIntoView), and the window is not scrolled to the end of the document, where the
  // site footer is.
  async the_voice_page_lands_on_the_newest_message() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(100);
    const newest = world.intoView.filter((x) => /voice-bubble/.test(x.className || "") && textOf(x).includes("You have three tasks."));
    check(newest.length > 0, "the newest bubble was not scrolled into view; scrolled into view: " + JSON.stringify(world.intoView.map((x) => describe(x))));
    const toEnd = world.windowScrolls.filter((s) => s.to != null && s.to >= 3000 - 800);
    check(toEnd.length === 0, "the window was scrolled to the end of the document (the footer): " + JSON.stringify(world.windowScrolls));
  },

  // R14 (round 2): on the /voice page, a reply that comes while the newest message shows is
  // scrolled into view itself, not the end of the document.
  async a_new_reply_on_the_voice_page_comes_into_view() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    world.intoView = [];
    world.windowScrolls = [];
    world.now = { ...quiet(), conversation: { ...OPEN, lines: OPEN.lines.concat([{ at: "14:07:00", who: "iter", text: "Done, all three." }]) } };
    await advance(2000);
    const log = $("[data-voice-log]");
    check(textOf(log).includes("Done, all three."), "the reply joined the page: " + textOf(log));
    const reply = world.intoView.filter((x) => textOf(x).includes("Done, all three."));
    check(reply.length > 0, "the new reply was not scrolled into view; scrolled into view: " + JSON.stringify(world.intoView.map((x) => describe(x))));
    const toEnd = world.windowScrolls.filter((s) => s.to != null && s.to >= 3000 - 800);
    check(toEnd.length === 0, "the window was scrolled to the end of the document (the footer): " + JSON.stringify(world.windowScrolls));
  },

  // R12 (new): Close clears the saved state: the next page shows the chat closed.
  async close_clears_the_saved_chat() {
    await openChat();
    check(saved() && saved().open === true, "the open chat is saved: " + JSON.stringify(saved()));
    await clickOn($("[data-voice-close]"));
    const state = saved();
    check(state === null || state.open === false, "Close left the chat saved as open: " + JSON.stringify(state));
    await navigate();
    chatClosed("on the next page after Close");
  },

  // ---- round 3 -------------------------------------------------------------------------------

  // R20 (round 3): Q opens the pie with the AI button itself in its middle: #voice says
  // data-place="cursor" (the CSS puts the button at the mouse) while Q's pie is open, and the
  // mouse's place is set; when the pie folds (Esc, or a pick) the button goes back. A click on
  // the resting button never puts it at the cursor. Fails today: #voice has no data-place.
  async q_puts_the_button_in_the_middle_of_the_pie() {
    world.document.body.focus();
    hover(600, 400);
    await holdQ(80);
    pieOpen("after a tap on Q");
    check(voice().getAttribute("data-place") === "cursor", "Q's pie: #voice does not say data-place=cursor (the button stays in the bar): " + voice().getAttribute("data-place"));
    const anchor = cursorAnchor(voice()) || cursorAnchor(pie());
    check(anchor && Math.abs(anchor.x - 600) < 1 && Math.abs(anchor.y - 400) < 1, "the mouse's place is not given to the button and the pie: " + JSON.stringify(anchor));
    const c = centre(button());
    check(Math.abs(c.x - 600) < 1 && Math.abs(c.y - 400) < 1, "the button is not at the pie's centre: " + JSON.stringify(c));
    check(shown(button()), "the button is hidden in Q's pie");
    await press("Escape");
    pieClosed("Esc");
    check(voice().getAttribute("data-place") !== "cursor", "after Esc the button stays at the mouse");
    await clickOn(button());
    pieOpen("a click on the resting button");
    check(voice().getAttribute("data-place") !== "cursor", "a click on the resting button put it at the cursor");
    await press("Escape");
    world.document.body.focus();
    hover(600, 400);
    await holdQ(300, async () => {
      check(voice().getAttribute("data-place") === "cursor", "Q held: #voice is not at the cursor");
      hover(520, 405);
    });
    chatOn("chat", "let go nearest Chat");
    check(voice().getAttribute("data-place") !== "cursor", "after a pick the button stays at the mouse instead of going into the chat");
  },

  // R23 (round 3): a press anywhere on the page outside the chat collapses the expanded history at
  // once, back to the latest two messages, and leaves the chat open; a press inside the chat (on
  // a bubble) does not; a press outside the compact chat does not close it. Fails today: only
  // Esc and the collapse control collapse it.
  async a_press_outside_collapses_the_history() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    layout(1000, 400);
    await scrollBack();
    check(expanded(), "expanded");
    const inside = list().querySelector(".voice-bubble");
    pointer("pointerdown", 640, 600, inside);
    pointer("pointerup", 640, 600, inside);
    world.captured = null;
    await advance(50);
    check(expanded(), "a press on a bubble collapsed the history");
    await pressOutside();
    check(!expanded(), "a press on the page outside the chat did not collapse the history");
    chatOn("chat", "collapsed by a press outside, the chat stays open");
    check(bubbles("iter").length === 1 && bubbles("user").length === 1, "collapsed, the latest two messages show: " + textOf(list()));
    await pressOutside();
    chatOn("chat", "a press outside the compact chat leaves it open");
    check($("[data-voice-collapse]") === null, "the harness still has a collapse control");
  },

  // R22 (round 3): the expanded history scrolls natively and keeps its place. Wheel and touch on
  // the expanded list are not prevented (the browser scrolls it); older conversations load before
  // the top is reached (within one list height of it); when they are put above, the scroll moves
  // by their height, so the same message stays in view; a poll that redraws keeps the place too.
  // Fails today: older pages load only 80px from the top.
  async the_expanded_history_scrolls_natively_and_keeps_its_place() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const l = list();
    const ITEM = 200; // px each item takes in the list
    Object.defineProperty(l, "scrollHeight", { get: () => l.children.length * ITEM, set() {}, configurable: true });
    l.clientHeight = 400;
    l.scrollTop = 0;
    chat().scrollHeight = 400;
    chat().clientHeight = 400;
    chat().scrollTop = 0;
    await scrollBack();
    check(expanded(), "a wheel up expanded the chat");
    const items = l.children.length;
    check(items >= 5, "expanded, the open conversation shows whole: " + textOf(l));
    check(fetchesOf("/voice/history").length === 0, "the history was asked for before a scroll, though the list overflows: " + JSON.stringify(world.fetches));
    const wheel = new PointerEventStub("wheel", { bubbles: true, cancelable: true, deltaY: -120, clientX: 640, clientY: 600 });
    l.querySelector(".voice-bubble").dispatchEvent(wheel);
    check(!wheel.defaultPrevented, "a wheel on the expanded history was prevented: the list does not scroll natively");
    const t = (y) => [{ clientX: 640, clientY: y, identifier: 1 }];
    l.dispatchEvent(new PointerEventStub("touchstart", { bubbles: true, cancelable: true, touches: t(500) }));
    const move = new PointerEventStub("touchmove", { bubbles: true, cancelable: true, touches: t(600) });
    l.dispatchEvent(move);
    l.dispatchEvent(new PointerEventStub("touchend", { bubbles: true, cancelable: true, touches: [] }));
    check(!move.defaultPrevented, "a touch drag on the expanded history was prevented");
    await advance(300);
    l.scrollTop = 300; // a screen and a half from the end, less than one list height from the top
    l.dispatchEvent(new EventStub("scroll"));
    await advance(300);
    check(fetchesOf("/voice/history").length === 1, "older conversations were not asked for before the top was reached (scrollTop 300 in a 400px list): " + JSON.stringify(world.fetches));
    const added = (l.children.length - items) * ITEM;
    check(added > 0, "the older conversation was not put above: " + textOf(l));
    check(Math.abs(l.scrollTop - (300 + added)) < 1, "the scroll jumped: it is " + l.scrollTop + ", not " + (300 + added) + " (where the same message stays in view)");
    const kept = l.scrollTop;
    world.now = { ...world.now, thinking: true };
    await advance(2000);
    check(Math.abs(l.scrollTop - kept) < 1, "a poll's redraw moved the scrolled-back history from " + kept + " to " + l.scrollTop);
  },

  // R25 (round 3): while a pop-up form is open (#voice inert) the chat is not shown: the restored
  // state does not open it (hidden, #voice without data-open, the pie folded) and is not cleared,
  // not even by the pop-up page's pagehide; listen is neither started nor stopped. The next page
  // without the pop-up brings the chat back as it was. Fails today: the chat opens under the
  // pop-up.
  async the_chat_hides_under_a_pop_up_and_comes_back() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    field().focus();
    field().value = "half a thou";
    field().dispatchEvent(new EventStub("input", { bubbles: true }));
    await advance(50);
    world.inert = true;
    await navigate();
    check(voice().hasAttribute("inert"), "the harness made #voice inert");
    check(!shown(chat()), "under a pop-up the chat shows");
    check(!voice().hasAttribute("data-open"), "under a pop-up #voice says data-open (the button leaves the bar)");
    pieClosed("under a pop-up");
    let state = saved();
    check(state && state.open === true && state.draft === "half a thou", "under a pop-up the saved chat was dropped: " + JSON.stringify(state));
    await advance(3000);
    check(fetchesOf("/voice/listen/start").length === 0 && fetchesOf("/voice/listen/stop").length === 0, "under a pop-up listen was started or stopped: " + JSON.stringify(world.fetches));
    world.inert = false;
    await navigate();
    chatOn("chat", "the next page without the pop-up");
    check(field().value === "half a thou", "the draft came back after the pop-up: " + JSON.stringify(field().value));
    state = saved();
    check(state && state.open === true, "the chat is saved open again: " + JSON.stringify(state));
  },

  // ---- round 3, second part: icons, one composer, pause ----------------------------------------

  // R28, R31 (round 3): #voice says data-draft while the composer holds text (the button shows
  // send) and not once it is cleared; with listen off typing posts nothing. data-activity follows
  // /voice/now to "paused" too, and typing while paused posts no second pause. Fails today: no
  // data-draft.
  async the_button_icon_follows_the_draft_and_the_pause() {
    await openChat();
    check(!voice().hasAttribute("data-draft"), "an empty composer: #voice says data-draft");
    await typeInto("Rem");
    check(voice().hasAttribute("data-draft"), "the composer holds text: #voice does not say data-draft (the button does not show send)");
    check(posts("/voice/listen/pause").length === 0 && posts("/voice/listen/resume").length === 0, "listen off: typing posted a pause or a resume: " + JSON.stringify(world.fetches));
    await typeInto("");
    check(!voice().hasAttribute("data-draft"), "the composer was cleared: #voice still says data-draft");
    world.now = { ...quiet(), listening: true, activity: "paused" };
    await advance(2000);
    check(voice().getAttribute("data-activity") === "paused", "listen paused: #voice says data-activity=" + voice().getAttribute("data-activity"));
    await typeInto("x");
    check(posts("/voice/listen/pause").length === 0, "typing while listen is already paused posted a pause: " + JSON.stringify(world.fetches));
    check(voice().hasAttribute("data-draft"), "typing while paused: no data-draft");
  },

  // R29 (round 3): in the open chat a click on the button with a draft sends it, as Enter does:
  // one POST to /voice/send with the text, the composer emptied, data-draft gone, no pie, the chat
  // open. Fails today: the click opens the pie.
  async in_the_open_chat_the_button_sends_the_draft() {
    await openChat();
    await typeInto("Remember the milk.");
    await clickOn(button());
    await advance(100);
    pieClosed("a click on the button with a draft");
    const sent = posts("/voice/send");
    check(sent.length === 1, "the button did not send the draft: " + JSON.stringify(world.fetches));
    const body = bodyText(sent[0].body);
    check(/text=Remember(\+|%20| )the(\+|%20| )milk\./.test(body), "the draft is sent as `text`: " + body);
    check(field().value === "", "the composer is emptied: " + JSON.stringify(field().value));
    check(!voice().hasAttribute("data-draft"), "sent: #voice still says data-draft");
    chatOn("chat", "after sending with the button");
  },

  // R29, R30 (round 3): in the open chat, while listen listens or talks, a click on the button
  // posts /voice/listen/pause; while paused it posts /voice/listen/resume; it never opens the pie
  // and never stops listen. Fails today: the click opens the pie and posts nothing.
  async in_the_open_chat_the_button_pauses_and_resumes() {
    await clickOn(button());
    await clickOn(dot("talk"));
    await advance(2000);
    chatOn("talk", "after Talk");
    check(voice().getAttribute("data-activity") === "listening", "listening: " + voice().getAttribute("data-activity"));
    world.document.body.focus();
    await clickOn(button());
    pieClosed("a click on the button while listening");
    check(posts("/voice/listen/pause").length === 1, "listening: the button did not pause: " + JSON.stringify(world.fetches));
    await advance(2000);
    check(voice().getAttribute("data-activity") === "paused", "paused: #voice says " + voice().getAttribute("data-activity"));
    await clickOn(button());
    pieClosed("a click on the button while paused");
    check(posts("/voice/listen/resume").length === 1, "paused: the button did not resume (play): " + JSON.stringify(world.fetches));
    await advance(2000);
    world.now = { ...world.now, activity: "talking" };
    await advance(2000);
    await clickOn(button());
    pieClosed("a click on the button while talking");
    check(posts("/voice/listen/pause").length === 2, "talking: the button did not pause: " + JSON.stringify(world.fetches));
    check(posts("/voice/listen/stop").length === 0 && posts("/voice/send").length === 0, "the button stopped listen or sent something: " + JSON.stringify(world.fetches));
    chatOn("talk", "pausing leaves the chat open");
  },

  // R30 (round 3): a pause the server refuses (409: listen is off) is said in a toast. Fails today:
  // the button posts no pause.
  async a_refused_pause_is_said_in_a_toast() {
    world.now = { ...quiet(), listening: true, activity: "listening" };
    world.pauseRefused = true;
    await openChat();
    world.document.body.focus();
    await clickOn(button());
    await advance(200);
    check(posts("/voice/listen/pause").length === 1, "the button did not ask for a pause: " + JSON.stringify(world.fetches));
    check(world.toasts.some((t) => t.kind === "error" && /not running/.test(t.text)), "the refused pause is not said in an error toast: " + JSON.stringify(world.toasts));
  },

  // R31 (round 3): typing while listen listens pauses the loop once (the first input), not again
  // as the draft grows; sending posts the text, then resumes the loop (send before resume). Fails
  // today: typing posts nothing.
  async typing_while_listening_pauses_once_and_sending_resumes() {
    world.now = { ...quiet(), listening: true, activity: "listening" };
    await openChat();
    await typeInto("Rem");
    check(posts("/voice/listen/pause").length === 1, "the first keystroke while listening did not pause the loop: " + JSON.stringify(world.fetches));
    await typeInto("Remember");
    await typeInto("Remember the milk.");
    await advance(2000);
    check(posts("/voice/listen/pause").length === 1, "typing on paused the loop again: " + JSON.stringify(world.fetches));
    check(voice().hasAttribute("data-draft"), "typing: #voice does not say data-draft");
    const submit = new EventStub("submit", { bubbles: true, cancelable: true });
    compose().dispatchEvent(submit);
    await advance(300);
    const sent = posts("/voice/send");
    const resumed = posts("/voice/listen/resume");
    check(sent.length === 1, "the draft was not sent: " + JSON.stringify(world.fetches));
    check(resumed.length === 1, "sending did not resume the loop: " + JSON.stringify(world.fetches));
    check(world.fetches.indexOf(sent[0]) < world.fetches.indexOf(resumed[0]), "the loop resumed before the text reached it: " + JSON.stringify(world.fetches.map((f) => f.path)));
  },

  // R31 (round 3): clearing the draft without sending resumes the loop; typing again pauses it
  // again. Fails today: typing posts nothing.
  async clearing_the_draft_resumes_the_loop() {
    world.now = { ...quiet(), listening: true, activity: "listening" };
    await openChat();
    await typeInto("Rem");
    check(posts("/voice/listen/pause").length === 1, "typing did not pause the loop: " + JSON.stringify(world.fetches));
    await advance(2000);
    await typeInto("");
    check(posts("/voice/listen/resume").length === 1, "clearing the draft did not resume the loop: " + JSON.stringify(world.fetches));
    check(posts("/voice/send").length === 0, "clearing sent something: " + JSON.stringify(world.fetches));
    await advance(2000);
    await typeInto("A");
    check(posts("/voice/listen/pause").length === 2, "typing again did not pause the loop again: " + JSON.stringify(world.fetches));
  },

  // R32 (round 3; task 358, R13: the chat page is `/`): the maximize link opens it and keeps the chat's state with the draft as it
  // is at the click (even with no input event since). Fails today: the click saves nothing.
  async maximize_opens_the_chat_page_with_the_draft() {
    await openChat();
    field().value = "half a thou";
    await clickOn($("[data-voice-maximize]"));
    check(world.navigated.includes("/"), "the maximize link did not go to the chat, /: " + JSON.stringify(world.navigated));
    const state = saved();
    check(state && state.open === true, "maximize closed the saved chat: " + JSON.stringify(state));
    check(state && state.draft === "half a thou", "maximize did not keep the draft: " + JSON.stringify(state));
  },

  // ---- round 4 -------------------------------------------------------------------------------

  // R35 (round 4): a list whose height does not grow when a page of older conversations is put
  // in it (as run 10 measured in a real browser: `align-content:end` kept scrollHeight equal to
  // clientHeight) does not make the script fetch every page: the fill stops after a page that
  // did not make the list taller, and a scroll on a list that does not overflow asks for nothing.
  // Fails today: the fill asks for both pages at once.
  async a_list_that_does_not_grow_stops_the_fill() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    layout(400, 400, 0);
    await scrollBack();
    await advance(500);
    check(expanded(), "the chat expanded");
    const asked = () => fetchesOf("/voice/history").length;
    check(asked() <= 1, "a list that did not grow with the first page made the script fetch more pages: " + JSON.stringify(world.fetches));
    await scrollTo(0);
    await advance(500);
    check(asked() <= 1, "a scroll on a list that does not overflow asked for older pages: " + JSON.stringify(world.fetches));
  },

  // R36 (round 4): on /voice a click on the AI button never opens the pie (it opened it
  // off-screen, round the top place while the button sits bottom right): it does what it does in
  // the open chat. Idle with no draft it focuses the page's composer; with a draft it sends it
  // (POST /voice/send, the composer emptied); while listen listens it pauses. Q still opens the
  // pie at the mouse. Fails today: the click opens the pie. Task 358, round 3 (R25) adapted it:
  // idle with an empty composer the click starts the mic (POST /voice/listen/start) instead of
  // focusing the composer; the draft is sent first, so the click that starts the mic comes after.
  async on_the_voice_page_the_button_acts_and_never_opens_the_pie() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(100);
    const text = $("#text");
    text.focus();
    text.value = "Hello.";
    text.dispatchEvent(new EventStub("input", { bubbles: true }));
    await advance(100);
    check(voice().hasAttribute("data-draft"), "the page's composer holds text: #voice does not say data-draft (the button does not show send)");
    await clickOn(button());
    await advance(200);
    pieClosed("a click on the /voice button with a draft");
    const sent = posts("/voice/send");
    check(sent.length === 1 && /Hello\./.test(bodyText(sent[0].body)), "the button did not send the page's draft: " + JSON.stringify(world.fetches));
    check(text.value === "", "the page's composer is not emptied: " + JSON.stringify(text.value));
    await advance(2000);
    world.document.body.focus();
    await clickOn(button());
    await advance(200);
    pieClosed("a click on the chat page's button, idle with an empty composer");
    check(
      posts("/voice/listen/start").length === 1,
      "idle with an empty composer, the click did not start the mic (task 358, R25): " + JSON.stringify(world.fetches)
    );
    world.now = { ...quiet(), conversation: OPEN, listening: true, activity: "listening" };
    await advance(2000);
    world.document.body.focus();
    await clickOn(button());
    await advance(200);
    pieClosed("a click on the /voice button while listening");
    check(posts("/voice/listen/pause").length === 1, "listening: the /voice button did not pause: " + JSON.stringify(world.fetches));
    check(world.navigated.length === 0, "a click on the /voice button navigated: " + JSON.stringify(world.navigated));
    world.document.body.focus();
    hover(600, 400);
    await holdQ(80);
    pieOpen("Q on /voice");
    check(voice().getAttribute("data-place") === "cursor", "Q on /voice: the pie is not at the mouse: " + voice().getAttribute("data-place"));
  },

  // R41 (round 4): the chat's × and maximize sit on the row of the user's latest message, their
  // top level with that bubble's top: either .voice-tools is inside that row (an element holding
  // the latest user bubble and not the agent's), or the script places it there (style top, or
  // --voice-tools-top, equal to the bubble's offsetTop, or its top from the list's or the chat's
  // top). With no user message they sit on the first row. Fails today: they sit at the chat's top.
  async the_tools_sit_on_the_row_of_the_latest_user_message() {
    // the stub has no layout: the list from 600 px, each item 50 px under the one before it
    const CHAT_TOP = 560;
    const LIST_TOP = 600;
    const rowTop = (el) => {
      const items = list() ? list().children : [];
      for (let i = 0; i < items.length; i++) if (items[i] === el || items[i].contains(el)) return LIST_TOP + i * 50;
      return null;
    };
    const proto = live.ElementStub.prototype;
    const plain = proto.getBoundingClientRect;
    proto.getBoundingClientRect = function () {
      if (this === chat()) return { left: 300, top: CHAT_TOP, width: 680, height: 240, right: 980, bottom: 800, x: 300, y: CHAT_TOP };
      if (this === list()) return { left: 300, top: LIST_TOP, width: 680, height: 160, right: 980, bottom: 760, x: 300, y: LIST_TOP };
      const top = rowTop(this);
      if (top !== null) return { left: 320, top, width: 300, height: 36, right: 620, bottom: top + 36, x: 320, y: top };
      return plain.call(this);
    };
    Object.defineProperty(proto, "offsetTop", {
      configurable: true,
      get() {
        const top = rowTop(this);
        return top === null ? 0 : top - LIST_TOP;
      },
    });
    const onRow = (bubble, other, why) => {
      const tools = $(".voice-tools") || $("[data-voice-close]").parentNode;
      check(tools && bubble, why + ": no tools or no bubble");
      const holder = commonAncestor(tools, bubble);
      const sharesRow = holder !== chat() && !holder.contains(chat()) && holder !== list() && holder !== $(".voice-core") && !(other && holder.contains(other));
      const s = tools.style || {};
      const placed = [s.top, s["--voice-tools-top"], s.getPropertyValue ? s.getPropertyValue("--voice-tools-top") : ""].map((v) => parseFloat(v)).filter((v) => !isNaN(v));
      const r = bubble.getBoundingClientRect();
      const wanted = [bubble.offsetTop, r.top - LIST_TOP, r.top - CHAT_TOP, r.top];
      const level = placed.some((v) => wanted.some((w) => Math.abs(v - w) < 1));
      check(sharesRow || level, why + ": the tools are neither in the row of " + JSON.stringify(textOf(bubble)) + " nor placed level with it (style " + JSON.stringify(placed) + ", the bubble at " + JSON.stringify(wanted) + ")");
    };
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    await advance(2000);
    onRow(bubbles("user")[bubbles("user").length - 1], bubbles("iter")[bubbles("iter").length - 1], "the latest user message");
    await clickOn($("[data-voice-close]"));
    world.now = { ...quiet(), conversation: { ...OPEN, lines: [{ at: "14:05:03", who: "iter", text: "Hello, what can I do?" }] } };
    await advance(6000);
    await openChat();
    await advance(2000);
    onRow(list().querySelector(".voice-bubble") || list().children[0], null, "no user message: the first row");
  },

  // R45 (round 4): the messages are frosted by the sheet, not haloed by the script: voice.js sets
  // no `--halo` on any bubble, the composer or the tools (R33's sampling is dropped). Passes today;
  // it guards against the sampling coming back.
  async the_script_paints_no_halo() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    world.window.dispatchEvent(new EventStub("scroll"));
    world.window.dispatchEvent(new EventStub("resize"));
    await advance(500);
    const painted = [...list().querySelectorAll(".voice-bubble"), compose(), field(), $(".voice-tools")].filter((el) => {
      const s = el && el.style;
      return s && ((s.getPropertyValue && s.getPropertyValue("--halo")) || s["--halo"]);
    });
    check(painted.length === 0, "voice.js set --halo on " + painted.map((x) => describe(x)).join(", "));
    check(!/--halo/.test(fs.readFileSync(SCRIPT, "utf8")), "voice.js still names --halo");
  },

  // R48 (round 5): a navigation with the chat open never replays the slide: the restore sets
  // data-jump on #voice before data-open (so the button is placed in the chat without a
  // transition), and drops it after two animation frames, not before the first paint.
  async a_restore_after_a_navigation_does_not_slide() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const log = recordVoiceAttributes();
    await navigate();
    chatOn("chat", "on the next page, before the first paint");
    const open = log.findIndex((e) => e.op === "set" && e.name === "data-open");
    check(open >= 0, "the restore did not set data-open on #voice: " + JSON.stringify(log));
    const jumped = log.slice(0, open).some((e) => e.op === "set" && e.name === "data-jump");
    check(jumped, "the restore set data-open on #voice without data-jump before it (the button slides from the bar): " + JSON.stringify(log.slice(0, open + 1)));
    check(voice().hasAttribute("data-jump"), "data-jump is gone before the first paint: the slide still plays");
    await advance(100);
    check(!voice().hasAttribute("data-jump"), "data-jump is still on #voice after two frames: the next open would not slide");
  },

  // R48 (round 5): opening the chat by a click still slides (R21): no data-jump on #voice on the
  // way. Passes today; it guards the slide against the restore's fix.
  async opening_the_chat_by_a_click_still_slides() {
    const log = recordVoiceAttributes();
    await clickOn(button());
    await clickOn(dot("chat"));
    chatOn("chat", "opened by a click");
    await advance(100);
    const jumps = log.filter((e) => e.name === "data-jump");
    check(jumps.length === 0, "opening the chat by a click set data-jump (no slide): " + JSON.stringify(jumps));
  },

  // ---- round 6 -------------------------------------------------------------------------------------

  // R52 (round 6): the search palette (the real search.js, opened with `/`) hides the chat: the pie
  // folds; Q held on the page while the palette is open opens nothing; the saved chat (open, mode,
  // draft) is untouched, polls or not; Esc closes the palette and the chat shows again as it was.
  // The chat itself is hidden by the sheet under `.palette-open` (voice_style_tests'
  // `the_palette_hides_the_chat`): the script may also hide it, as long as it comes back. Fails
  // today: `/` leaves Q's pie open over the palette.
  async the_palette_hides_the_chat_and_keeps_it() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    await typeInto("half a thou");
    world.document.body.focus();
    hover(600, 400);
    await holdQ(50);
    pieOpen("Q tapped before the palette opens");
    const before = saved();
    world.document.body.focus();
    await press("/");
    const html = world.document.documentElement;
    check(html.classList.contains("palette-open"), "the harness: search.js did not open the palette on `/`");
    pieClosed("with the palette open");
    world.document.body.focus();
    hover(600, 400);
    const [dx, dy] = FAN.cursor.talk;
    await holdQ(300, async () => hover(600 + dx * 0.9, 400 + dy * 0.9));
    pieClosed("Q held while the palette is open");
    check(fetchesOf("/voice/listen/start").length === 0, "Q picked Talk under the palette: " + JSON.stringify(world.fetches));
    await advance(3000);
    const kept = saved();
    const same = (k) => kept && before && JSON.stringify(kept[k]) === JSON.stringify(before[k]);
    check(["open", "mode", "expanded", "draft"].every(same), "the palette changed the saved chat: " + JSON.stringify(before) + " -> " + JSON.stringify(kept));
    world.document.body.focus();
    await press("Escape");
    check(!html.classList.contains("palette-open"), "the harness: Esc did not close the palette");
    await advance(100);
    chatOn("chat", "the palette closed");
    check(field().value === "half a thou", "the draft came back after the palette: " + JSON.stringify(field().value));
  },

  // R53 (round 6): the early restore. A script next to voice.js, loaded synchronously at the top of
  // <body> (voice_tests' `every_page_restores_the_open_chat_before_voice`), reads sessionStorage
  // `iter.voice` and, when the chat was open, puts the class `voice-open` on <html> before voice.js
  // runs, so the sheet places the button in the chat from the first paint. Without a saved open
  // chat, or with a broken one, it sets nothing and throws nothing. Opening the chat by a click
  // never sets it (Search and the button still slide then, R21); once the chat is closed it is
  // gone; under a pop-up voice.js drops it (the button stays with the bar, R25). Fails today: no
  // such script.
  async the_early_restore_marks_the_page_before_voice_js() {
    const html = () => world.document.documentElement;
    const marked = () => html().classList.contains("voice-open");
    check(world.early.scripts.length > 0, "no early restore next to voice.js: no other script there reads sessionStorage `iter.voice`");
    check(!/\bvoice-open\b/.test(world.early.classes), "with no saved chat the early restore marked <html>: " + world.early.classes);
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    await advance(100);
    check(!marked(), "opening the chat by a click put voice-open on <html> (Search and the button would not slide)");
    await navigate();
    check(/\bvoice-open\b/.test(world.early.classes), "the early restore did not put voice-open on <html> before voice.js ran: <html class=\"" + world.early.classes + "\">");
    chatOn("chat", "the next page");
    await advance(100);
    await clickOn($("[data-voice-close]"));
    await advance(100);
    chatClosed("after Close");
    check(!marked(), "<html> still says voice-open with the chat closed (the button would stay in the chat's place)");
    await navigate();
    check(!/\bvoice-open\b/.test(world.early.classes), "a closed chat was marked open on the next page: " + world.early.classes);
    world.session.set("iter.voice", "{not json");
    await navigate();
    check(!/\bvoice-open\b/.test(world.early.classes), "a broken saved chat marked <html>: " + world.early.classes);
    world.session.delete("iter.voice");
    await openChat();
    world.inert = true;
    await navigate();
    await advance(100);
    check(!marked(), "under a pop-up <html> still says voice-open: the button leaves the bar under the pop-up");
    world.inert = false;
  },

  // R53 (round 6): while the chat is open the script never moves the button: through a three-line
  // draft, a scroll back and a collapse, a new message and the status line in talk mode, it writes
  // no place (top, bottom, left, right, inset, margin, position, transform, translate, a custom
  // property but Q's --voice-x/--voice-y) on #voice or the button; the sheet's fixed place holds.
  // Passes today; a guard.
  async the_script_never_moves_the_open_button() {
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    const from = world.styleWrites.length;
    await typeInto("one\ntwo\nthree");
    layout(1000, 400);
    await scrollBack();
    await pressOutside();
    world.now = {
      ...world.now,
      conversation: { ...OPEN, lines: OPEN.lines.concat([{ at: "14:07:00", who: "iter", text: "A new message." }]) },
    };
    await advance(2000);
    await qPick("talk");
    await advance(2000);
    const moved = world.styleWrites
      .slice(from)
      .filter((w) => w.el === voice() || w.el === button())
      // Q's pie (picking Talk) puts the button at the mouse by --voice-x/--voice-y (R20): not a move of the open place
      .filter((w) => /^(top|bottom|left|right|inset|position|transform|translate|margin.*|--.*)$/.test(w.prop) && !/^--voice-[xy]$/.test(w.prop));
    check(moved.length === 0, "the script moved the open button: " + JSON.stringify(moved.map((w) => describe(w.el) + " " + w.prop + ":" + w.value)));
  },

  // R58 (round 6): at rest the button sits in the bar's own row, in its slot after Search
  // (`header.bar [data-voice-slot]`), so it scrolls and overscrolls with the bar; opening the chat
  // takes it to #voice (the chat's place) and closing brings it back. The move between the two is
  // a FLIP: the script animates a transform (`animate()` on the button or #voice, or a transform or
  // translate written on them) when the user opens or closes the chat, never on a restore after a
  // navigation (the button is in the chat from the first paint, R48, R53), and not for a reader who
  // asked for less motion. Fails today: the button never leaves #voice.
  async the_button_rests_in_the_bar_and_flips_only_for_the_user() {
    const inSlot = () => !!button().closest("header.bar [data-voice-slot]");
    const flips = (from, animatedFrom) =>
      world.animated.slice(animatedFrom).some((e) => e === button() || e === voice()) ||
      world.styleWrites.slice(from).some((w) => (w.el === button() || w.el === voice()) && /^(transform|translate)$/.test(w.prop) && w.value && w.value !== "none");
    await advance(100);
    check(inSlot(), "at rest the button is not in the bar's slot after Search: it sits in " + describe(button().parentNode));
    world.now = { ...quiet(), conversation: OPEN };
    let w = world.styleWrites.length;
    let a = world.animated.length;
    await openChat();
    check(!inSlot() && voice().contains(button()), "the open chat did not take the button out of the bar into #voice");
    check(flips(w, a), "opening the chat moved the button without a FLIP (no animate(), no transform)");
    w = world.styleWrites.length;
    a = world.animated.length;
    await clickOn($("[data-voice-close]"));
    await advance(1000);
    check(inSlot(), "closing the chat did not bring the button back to the bar's slot");
    check(flips(w, a), "closing the chat moved the button without a FLIP");
    await openChat();
    await navigate();
    check(!inSlot() && voice().contains(button()), "after a navigation with the chat open the button is not in the chat from the first paint");
    await advance(1000);
    check(!flips(0, 0), "a restore after a navigation flipped the button (it must be in place from the first paint)");
    world.reducedMotion = true;
    await clickOn($("[data-voice-close]"));
    w = world.styleWrites.length;
    a = world.animated.length;
    await openChat();
    await advance(1000);
    check(!flips(w, a), "with prefers-reduced-motion:reduce opening the chat still animated the button");
    world.reducedMotion = false;
  },

  // ---- round 8 -------------------------------------------------------------------------------

  // R61 (round 8; replaces R57's the_status_says_one_short_word, which asked the status line for
  // one word): there is no status line. Through listening, pause, thinking, talking and a closing
  // ingest the script writes no state word into the chat and makes no `.voice-status` /
  // `[data-voice-status]` element (the button's icon tells the state). A real error from
  // /voice/now (a log line `error: …` with listen off, or `error`, a failed typed turn) reaches the
  // user as an error toast (`window.iterToast("error", …)`), once per distinct error however many
  // polls bring it again, and never as a `.voice-error` line in the chat; the ingest's log line is
  // no error and raises no toast. Fails today: the error is a `.voice-error` line, and no toast.
  async no_status_line_and_errors_come_as_toasts() {
    const madeStatus = () => world.document.querySelector("[data-voice-status], .voice-status");
    const words = /\b(Listening|Paused|Talking|Starting|Not listening|Ingesting)\b/;
    await clickOn(button());
    await clickOn(dot("talk"));
    await advance(2000);
    chatOn("talk", "after Talk");
    for (const now of [
      { ...quiet(), listening: true, activity: "listening", conversation: OPEN },
      { ...quiet(), listening: true, activity: "paused", conversation: OPEN },
      { ...quiet(), listening: true, thinking: true, activity: "thinking", conversation: OPEN },
      { ...quiet(), listening: true, activity: "talking", conversation: OPEN },
    ]) {
      world.now = now;
      await advance(2000);
      check(!madeStatus(), "while " + now.activity + " the script made a status line: " + describe(madeStatus()));
      check(!words.test(textOf(chat())), "while " + now.activity + " the chat says the state in words: " + textOf(chat()));
      check(voice().getAttribute("data-activity") === now.activity, "#voice's data-activity is " + voice().getAttribute("data-activity") + ", not " + now.activity);
    }
    const INGEST = "ingesting it into the wiki of Iter (`iter wiki pending --project Iter` to review)";
    world.now = { ...quiet(), log: INGEST, conversation: OPEN };
    await advance(2000);
    check(!words.test(textOf(chat())) && !textOf(chat()).includes("ingesting it into"), "the closing ingest shows in the chat: " + textOf(chat()));
    check(world.toasts.length === 0, "the closing ingest raised a toast: " + JSON.stringify(world.toasts));
    const errorToasts = (text) => world.toasts.filter((t) => t.kind === "error" && t.text.includes(text));
    const ERROR = "error: whisper could not load its model";
    world.now = { ...quiet(), log: ERROR, conversation: OPEN };
    await advance(2000);
    check(errorToasts(ERROR).length === 1, "listen's error is not said in one error toast: " + JSON.stringify(world.toasts));
    check(list().querySelectorAll(".voice-error").length === 0, "the error is a line in the chat: " + textOf(list()));
    check(!textOf(chat()).includes("whisper could not load"), "the error shows in the chat: " + textOf(chat()));
    await advance(6000);
    check(errorToasts(ERROR).length === 1, "the same error, polled again, raised " + errorToasts(ERROR).length + " toasts");
    const FAILED = "claude exited with 1";
    world.now = { ...quiet(), error: FAILED, conversation: OPEN };
    await advance(2000);
    check(errorToasts(FAILED).length === 1, "a failed typed turn is not said in one error toast: " + JSON.stringify(world.toasts));
    await advance(6000);
    check(errorToasts(FAILED).length === 1, "the failed turn, polled again, raised " + errorToasts(FAILED).length + " toasts");
    check(list().querySelectorAll(".voice-error").length === 0, "the failed turn is a line in the chat: " + textOf(list()));
  },

  // R66 (round 8; replaces round 1's "Close stops listen only in talk mode"): closing the chat (×
  // or Esc) while iter listen runs posts /voice/listen/stop once, in chat mode as in talk mode (the
  // loop may have been started elsewhere, e.g. `iter listen` or the /voice page). With listen off
  // closing posts nothing. What does not close the chat stops nothing: a navigation with the chat
  // open (a restore), a pop-up over the page (R25) and the search palette (R52). Fails today: in
  // chat mode × and Esc leave listen running.
  async closing_the_chat_stops_listening() {
    const stops = () => posts("/voice/listen/stop").length;
    const listen = () => (world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN });
    listen();
    await openChat();
    await clickOn($("[data-voice-close]"));
    await advance(100);
    chatClosed("after ×");
    check(stops() === 1, "× with listen on posted " + stops() + " stops, not 1: " + JSON.stringify(world.fetches));
    listen();
    await openChat();
    field().focus();
    await press("Escape");
    await advance(100);
    chatClosed("after Esc in the compact chat");
    check(stops() === 2, "Esc with listen on posted " + (stops() - 1) + " stops, not 1: " + JSON.stringify(world.fetches));
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    await clickOn($("[data-voice-close]"));
    await advance(2000);
    check(stops() === 2, "× with listen off posted a stop: " + JSON.stringify(world.fetches));
    // each page has its own fetches (build): the stops a page posts as it leaves count too
    let left = 0;
    const leave = async () => {
      const before = world.fetches;
      await navigate();
      left += before.filter((f) => f.method === "POST" && f.path === "/voice/listen/stop").length;
    };
    listen();
    await openChat();
    const earlier = stops();
    await leave();
    left -= earlier;
    chatOn("chat", "restored after a navigation");
    await advance(2000);
    check(left + stops() === 0, "the leaving page or the restore stopped listen: " + JSON.stringify(world.fetches));
    world.inert = true;
    await leave();
    await advance(2000);
    check(left + stops() === 0, "a pop-up stopped listen: " + JSON.stringify(world.fetches));
    world.inert = false;
    await leave();
    chatOn("chat", "back after the pop-up");
    world.document.body.focus();
    await press("/");
    check(world.document.documentElement.classList.contains("palette-open"), "the harness: search.js did not open the palette on `/`");
    await advance(2000);
    world.document.body.focus();
    await press("Escape");
    await advance(2000);
    chatOn("chat", "the palette closed");
    check(left + stops() === 0, "the palette (or the page under the pop-up as it left) stopped listen: " + JSON.stringify(world.fetches));
  },

  // ---- task 358, round 2 (R11): the chat page is a day ---------------------------------------

  // R11: a day's page holds the whole day, so voice.js loads no older conversations into it: at
  // the top of the page, scrolled or not, /voice/history is never asked. The open conversation
  // still goes on live on the newest day. Passes at fe77535 with this markup (no Older link, no
  // cursor); it guards the day page against 351's scroll-back paging.
  async a_day_page_loads_no_older_conversations() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(500);
    world.window.scrollY = 0;
    world.window.dispatchEvent(new EventStub("scroll"));
    await advance(2000);
    world.window.dispatchEvent(new EventStub("scroll"));
    await advance(2000);
    check(fetchesOf("/voice/history").length === 0, "the day page asked for older conversations: " + JSON.stringify(world.fetches));
    world.now = { ...quiet(), conversation: { ...OPEN, lines: OPEN.lines.concat([{ at: "14:07:00", who: "iter", text: "Done, all three." }]) } };
    await advance(2000);
    check(textOf($("[data-voice-log]")).includes("Done, all three."), "on the newest day the open conversation did not go on live");
  },

  // R11: an older day's page (`data-voice-before`) is not where the open conversation goes on:
  // a new line of it does not join that day's log. Passes at fe77535 (351's older page did the
  // same); it guards the day page's mark.
  async an_older_day_does_not_take_the_open_conversation() {
    world.pageKind = "olderDay";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(500);
    const before = textOf($("[data-voice-log]"));
    world.now = { ...quiet(), conversation: { ...OPEN, id: "2026-11-30/0900", started: "2026-11-30 09:00", lines: [{ at: "09:00:00", who: "user", text: "A new day." }] } };
    await advance(3000);
    const after = textOf($("[data-voice-log]"));
    check(!after.includes("A new day."), "today's conversation joined an older day's page: " + after);
    check(after === before, "the older day's log changed: " + after);
    check(fetchesOf("/voice/history").length === 0, "the older day asked for older conversations: " + JSON.stringify(world.fetches));
  },
  // ---- task 358, round 3 ------------------------------------------------------------------------

  // R17: the bar's slot says data-open while the button is out of it, so the sheet collapses it
  // and Search takes its place: from the chat's open to its close, and on the chat page (where
  // the button never rests in the bar) from the load. Fails today: the slot is never marked.
  async the_slot_says_open_while_the_button_is_out_of_the_bar() {
    check(!slot().hasAttribute("data-open"), "at rest the slot says data-open");
    await openChat();
    check(slot().hasAttribute("data-open"), "the chat is open (the button out of the bar): the slot does not say data-open");
    await clickOn($("[data-voice-close]"));
    await advance(500);
    check(!slot().hasAttribute("data-open"), "the chat is closed: the slot still says data-open");
    world.pageKind = "voice";
    await navigate();
    await advance(100);
    check(slot().hasAttribute("data-open"), "on the chat page the button is never in the bar: the slot does not say data-open");
  },

  // R25: in the open chat, with an empty composer, the AI button toggles the mode: text mode (the
  // chat opened by Chat, listen off) → mic mode (POST /voice/listen/start); mic mode → text mode
  // (POST /voice/listen/pause); text mode while paused → mic mode (POST /voice/listen/resume, no
  // second start). Never the pie, never a send. Fails today: the idle click focuses the composer,
  // and no mic mode shows.
  async the_button_toggles_mic_and_text_on_an_empty_composer() {
    await openChat();
    inText(false, "the chat opened by Chat");
    world.document.body.focus();
    await clickOn(button());
    pieClosed("a click in text mode");
    check(posts("/voice/listen/start").length === 1, "text mode, listen off: the click did not start the mic: " + JSON.stringify(world.fetches));
    await advance(2000);
    inMic(false, "after the first click");
    check(stateWord(false) === "Listening…", "mic mode, listening: the word is " + JSON.stringify(stateWord(false)));
    await clickOn(button());
    pieClosed("a click in mic mode");
    check(posts("/voice/listen/pause").length === 1, "mic mode: the click did not pause the mic: " + JSON.stringify(world.fetches));
    await advance(2000);
    inText(false, "after the second click (paused)");
    await clickOn(button());
    check(posts("/voice/listen/resume").length === 1, "text mode, paused: the click did not resume the mic: " + JSON.stringify(world.fetches));
    check(posts("/voice/listen/start").length === 1, "text mode, paused: the click started a second loop: " + JSON.stringify(world.fetches));
    await advance(2000);
    inMic(false, "after the third click (resumed)");
    check(posts("/voice/send").length === 0 && posts("/voice/listen/stop").length === 0, "the toggle sent or stopped something: " + JSON.stringify(world.fetches));
    chatOn("chat", "the toggle leaves the chat open");
  },

  // R25 on the chat page: the same toggle on the page's composer. Fails today: the idle click
  // focuses the composer.
  async on_the_chat_page_the_button_toggles_mic_and_text() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(100);
    inText(true, "the chat page at load, listen off");
    world.document.body.focus();
    await clickOn(button());
    pieClosed("a click on the chat page in text mode");
    check(posts("/voice/listen/start").length === 1, "the chat page, text mode: the click did not start the mic: " + JSON.stringify(world.fetches));
    await advance(2000);
    inMic(true, "the chat page after the click");
    check(stateWord(true) === "Listening…", "the chat page, listening: the word is " + JSON.stringify(stateWord(true)));
    await clickOn(button());
    check(posts("/voice/listen/pause").length === 1, "the chat page, mic mode: the click did not pause: " + JSON.stringify(world.fetches));
    await advance(2000);
    inText(true, "the chat page after the second click");
  },

  // R26: the mode follows the mic however it changes: paused from elsewhere (another page, the
  // CLI) the chat is in text mode, the composer shows; resumed, mic mode again. On the chat page
  // too. Fails today: no mic mode shows.
  async a_paused_mic_shows_the_composer() {
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await openChat();
    inMic(false, "listen runs");
    world.now = { ...world.now, activity: "paused" };
    await advance(2000);
    inText(false, "paused elsewhere");
    world.now = { ...world.now, activity: "listening" };
    await advance(2000);
    inMic(false, "resumed elsewhere");
    world.pageKind = "voice";
    await navigate();
    await advance(2000);
    inMic(true, "the chat page, listen runs");
    world.now = { ...world.now, activity: "paused" };
    await advance(2000);
    inText(true, "the chat page, paused elsewhere");
  },

  // R27: in mic mode the composer says the agent's state in one word: Listening, Thinking,
  // Reading (talking), Ingesting (the closing wiki ingest), in the bottom chat and on the chat
  // page. Fails today: no word shows. Task 403 (R7): one wording with an ellipsis while the state
  // lasts, the same in both places: "Listening…", "Thinking…", "Speaking…" (talking, no longer
  // "Reading"), "Ingesting…". Fails at task 403's start: "Reading", no ellipsis.
  async mic_mode_says_the_agents_state_in_one_word() {
    const words = [
      ["listening", "Listening…"],
      ["thinking", "Thinking…"],
      ["talking", "Speaking…"],
      ["ingesting", "Ingesting…"],
    ];
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await openChat();
    for (const onPage of [false, true]) {
      if (onPage) {
        world.pageKind = "voice";
        await navigate();
      }
      for (const [activity, word] of words) {
        world.now = { ...world.now, activity };
        await advance(2000);
        const where = (onPage ? "the chat page, " : "the bottom chat, ") + activity;
        inMic(onPage, where);
        check(stateWord(onPage) === word, where + ": the word is " + JSON.stringify(stateWord(onPage)) + ", not " + word);
      }
    }
  },

  // R29: the chat page's log shows no "thinking" row while a reply is due (the mic mode's word
  // says it); the user's new line does go on. Fails today: voice.js adds "thinking…" to the log.
  async no_thinking_row_on_the_chat_page() {
    world.pageKind = "voice";
    world.now = {
      ...quiet(),
      listening: true,
      thinking: true,
      activity: "thinking",
      conversation: { ...OPEN, lines: OPEN.lines.concat([{ at: "14:07:00", who: "user", text: "And tomorrow?" }]) },
    };
    await navigate();
    await advance(2000);
    const log = $("[data-voice-log]");
    const text = textOf(log);
    check(text.includes("And tomorrow?"), "the user's new line did not go on: " + text);
    check(!log.querySelector(".voice-thinking") && !/thinking/i.test(text), "the log shows a thinking row: " + text);
  },

  // R23: a new conversation that joins the newest day's page is headed by its time alone, as the
  // server's dividers are (`16:00`, not `2026-11-29 16:00`). Fails today: the heading is the date
  // and the time.
  async a_new_session_on_the_day_page_shows_only_its_time() {
    world.pageKind = "voice";
    world.now = {
      ...quiet(),
      conversation: { id: "2026-11-29/1600", started: "2026-11-29 16:00", lines: [{ at: "16:00:00", who: "user", text: "Hello again." }] },
    };
    await navigate();
    await advance(2000);
    const head = $('[data-voice-conversation="2026-11-29/1600"]');
    check(!!head, "the new conversation has no heading in the log: " + textOf($("[data-voice-log]")));
    check(head.textContent.trim() === "16:00", "the new conversation's divider says " + JSON.stringify(head.textContent.trim()) + ", not its time 16:00");
  },

  // Task 371 (R1, R5): when voice.js draws the open conversation on the newest day's page it
  // tells chat.js, which keeps the tick index: `iter:voice-drawn` on document, once the log holds
  // what it drew (a new session's heading is there when the event comes). Not in the bottom chat
  // nor on an older day (`data-voice-before`), where nothing joins a day's log. Fails today: no
  // event, so a session started while the page is open gets no tick until a reload.
  async the_day_render_tells_the_chat_index() {
    const DRAWN = "iter:voice-drawn";
    const fresh = (id, hhmm, text) => ({ id, started: id.slice(0, 10) + " " + hhmm, lines: [{ at: hhmm + ":00", who: "user", text }] });
    // Counts the events from now on, and whether the log held `id`'s heading at each.
    const listen = (id) => {
      const heard = [];
      world.document.addEventListener(DRAWN, () => heard.push(!!$('[data-voice-conversation="' + id + '"]')));
      return heard;
    };
    // the bottom chat (any other page): its list is not a day's log
    world.now = { ...quiet(), conversation: OPEN };
    await openChat();
    await advance(2000);
    let heard = listen("2026-11-29/1600");
    world.now = { ...quiet(), conversation: fresh("2026-11-29/1600", "16:00", "In the bottom chat.") };
    await advance(3000);
    check(textOf(list()).includes("In the bottom chat."), "the harness: the bottom chat did not show the new conversation");
    check(heard.length === 0, "the bottom chat sent " + DRAWN + " " + heard.length + " times");
    // an older day
    world.pageKind = "olderDay";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    heard = listen("2026-11-30/0900");
    world.now = { ...quiet(), conversation: fresh("2026-11-30/0900", "09:00", "Not on an older day.") };
    await advance(3000);
    check(heard.length === 0, "an older day sent " + DRAWN + " " + heard.length + " times");
    // the newest day: a new conversation joins the log, and the page is told
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    heard = listen("2026-11-29/1630");
    world.now = { ...quiet(), conversation: fresh("2026-11-29/1630", "16:30", "Started while the page is open.") };
    await advance(3000);
    check(!!$('[data-voice-conversation="2026-11-29/1630"]'), "the harness: the newest day did not draw the new conversation");
    check(heard.length >= 1, "the newest day drew a new conversation and did not send " + DRAWN);
    check(heard.every(Boolean), DRAWN + " came before the new heading was in the log: " + JSON.stringify(heard));
  },

  // ---- task 358, round 4 ------------------------------------------------------------------------

  // R32: the closing ingest outlives the listen: /voice/now says activity "ingesting" with
  // listening false (the loop stopped, its detached ingest still runs), and the chat shows mic
  // mode's word "Ingesting" in place of the field until the ingest ends; then text mode. In the
  // open bottom chat and on the chat page. Fails today: mic mode needs a running listen, so the
  // field shows and no word.
  async ingesting_shows_until_the_ingest_ends_after_listen_stopped() {
    const ingesting = { ...quiet(), listening: false, activity: "ingesting", conversation: OPEN };
    world.now = ingesting;
    await openChat();
    await advance(2000);
    inMic(false, "the bottom chat, the ingest runs after listen stopped");
    check(stateWord(false) === "Ingesting…", "the bottom chat: the word is " + JSON.stringify(stateWord(false)) + ", not Ingesting…");
    world.now = { ...quiet(), conversation: OPEN };
    await advance(2000);
    inText(false, "the bottom chat, the ingest ended");
    world.now = ingesting;
    world.pageKind = "voice";
    await navigate();
    await advance(2000);
    inMic(true, "the chat page, the ingest runs after listen stopped");
    check(stateWord(true) === "Ingesting…", "the chat page: the word is " + JSON.stringify(stateWord(true)) + ", not Ingesting…");
    world.now = { ...quiet(), conversation: OPEN };
    await advance(2000);
    inText(true, "the chat page, the ingest ended");
  },

  // ---- task 403 ---------------------------------------------------------------------------------

  // R4: the button says what a click does, by the mode alone: #voice says the mode (`data-mode`,
  // "text" or "mic") and the button's label (aria-label) follows it. Text mode with an empty
  // composer (listen off, or paused: one mode, one label) → "Start listening"; a draft → "Send the
  // message"; mic mode (listening, thinking, talking, ingesting with the loop on) → "Stop
  // listening" (a click still pauses the loop). The label does not change with the activity inside
  // a mode. In the bottom chat and on the chat page. Fails today: no data-mode, paused says
  // "Resume listening" and mic mode "Pause listening".
  async the_button_says_what_a_click_does_by_mode() {
    const label = () => button().getAttribute("aria-label");
    const mode = () => voice().getAttribute("data-mode");
    const on = { ...quiet(), listening: true, conversation: OPEN };
    const cases = [
      [{ ...quiet(), conversation: OPEN }, "text", "Start listening"],
      [{ ...on, activity: "paused" }, "text", "Start listening"],
      [{ ...on, activity: "listening" }, "mic", "Stop listening"],
      [{ ...on, thinking: true, activity: "thinking" }, "mic", "Stop listening"],
      [{ ...on, activity: "talking" }, "mic", "Stop listening"],
      [{ ...on, activity: "ingesting" }, "mic", "Stop listening"],
    ];
    world.now = cases[0][0];
    await openChat();
    for (const onPage of [false, true]) {
      if (onPage) {
        world.pageKind = "voice";
        await navigate();
      }
      const where = onPage ? "the chat page, " : "the bottom chat, ";
      for (const [now, m, words] of cases) {
        world.now = now;
        await advance(2000);
        const at = where + (now.listening ? now.activity : "listen off");
        check(mode() === m, at + ": #voice's data-mode is " + JSON.stringify(mode()) + ", not " + m);
        check(label() === words, at + ": the button says " + JSON.stringify(label()) + ", not " + words);
      }
      // a draft in text mode (listen off: typing pauses nothing)
      world.now = cases[0][0];
      await advance(2000);
      const text = composerOf(onPage).querySelector("textarea");
      const type = async (value) => {
        text.focus();
        text.value = value;
        text.dispatchEvent(new EventStub("input", { bubbles: true }));
        await advance(100);
      };
      await type("Hello");
      check(label() === "Send the message", where + "a draft: the button says " + JSON.stringify(label()) + ", not Send the message");
      check(mode() === "text", where + "a draft: #voice's data-mode is " + JSON.stringify(mode()) + ", not text");
      await type("");
      check(label() === "Start listening", where + "the draft cleared: the button says " + JSON.stringify(label()) + ", not Start listening");
    }
  },

  // ---- task 422 ---------------------------------------------------------------------------------

  // R1-R3: only listen's closing ingest runs (/voice/now: listening false, activity "ingesting");
  // it runs detached, so the chat cannot stop it. The composer still says "Ingesting…" in place of
  // the field (R1, task 358's R32), but the button offers no stop: #voice's data-mode is "ingest"
  // (the sheet shows the mic for it, not the stop), the button says "Start listening" (R2), and a
  // click POSTs /voice/listen/start once and no pause, resume or stop (R3). In the bottom chat and
  // on the chat page. Fails today: data-mode is "mic", the button says "Stop listening" and the
  // click posts nothing (act() returns early on ingestOnly).
  async the_closing_ingest_alone_offers_start_not_stop() {
    const label = () => button().getAttribute("aria-label");
    const mode = () => voice().getAttribute("data-mode");
    const ingesting = { ...quiet(), listening: false, activity: "ingesting", conversation: OPEN };
    world.now = ingesting;
    await openChat();
    for (const onPage of [false, true]) {
      world.now = ingesting;
      if (onPage) {
        world.pageKind = "voice";
        await navigate();
      }
      const where = onPage ? "the chat page, " : "the bottom chat, ";
      await advance(2000);
      inMic(onPage, where + "only the closing ingest runs");
      check(stateWord(onPage) === "Ingesting…", where + "the word is " + JSON.stringify(stateWord(onPage)) + ", not Ingesting…");
      check(mode() === "ingest", where + "#voice's data-mode is " + JSON.stringify(mode()) + ", not ingest (mic mode shows the stop)");
      check(label() === "Start listening", where + "the button says " + JSON.stringify(label()) + ", not Start listening");
      check(button().getAttribute("title") === "Start listening", where + "the button's title is " + JSON.stringify(button().getAttribute("title")));
      const before = (path) => posts(path).length;
      const was = ["/voice/listen/start", "/voice/listen/pause", "/voice/listen/resume", "/voice/listen/stop"].map(before);
      world.document.body.focus();
      await clickOn(button());
      pieClosed(where + "a click while only the ingest runs");
      const now = ["/voice/listen/start", "/voice/listen/pause", "/voice/listen/resume", "/voice/listen/stop"].map(before);
      check(now[0] - was[0] === 1, where + "the click posted " + (now[0] - was[0]) + " starts, not 1: " + JSON.stringify(world.fetches));
      check(now[1] === was[1] && now[2] === was[2] && now[3] === was[3], where + "the click paused, resumed or stopped: " + JSON.stringify(world.fetches));
      await advance(2000);
      check(mode() === "mic" && label() === "Stop listening", where + "after the start the loop's own state does not take over: " + JSON.stringify([mode(), label()]));
    }
  },

  // R6: in mic mode the state reads as a status, not as an input, in the bottom chat and on the
  // chat page: the composer's form says `data-mic` (the sheet drops the field's look by it) and
  // only then; the text field is not shown (so it is out of the tab order); the state word is not
  // an input: no textarea or input, not focusable (tabIndex < 0, no tabindex), not
  // contenteditable, no role="textbox"; and nothing in the composer can be focused but the AI
  // button (which is #voice's, outside it). Back in text mode the form drops `data-mic`. Fails
  // today: the form is never marked.
  async in_mic_mode_the_state_is_a_status_not_a_field() {
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await openChat();
    for (const onPage of [false, true]) {
      if (onPage) {
        world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
        world.pageKind = "voice";
        await navigate();
      }
      const where = onPage ? "the chat page" : "the bottom chat";
      await advance(2000);
      const form = composerOf(onPage);
      inMic(onPage, where);
      check(form.hasAttribute("data-mic"), where + ", mic mode: the composer's form does not say data-mic");
      const word = micPart(onPage, "[data-voice-state]");
      check(!["TEXTAREA", "INPUT"].includes(word.tagName), where + ": the state word is an input: " + describe(word));
      check(word.tabIndex < 0 && !word.hasAttribute("tabindex"), where + ": the state word can be focused: tabindex " + word.getAttribute("tabindex"));
      check(!word.hasAttribute("contenteditable") && word.getAttribute("role") !== "textbox", where + ": the state word is editable or a textbox: " + describe(word));
      const focusable = [...form.querySelectorAll("textarea, input, button, select, a, [tabindex], [contenteditable]")].filter((el) => shown(el) && el.tabIndex >= 0);
      check(focusable.length === 0, where + ", mic mode: the composer still has a focusable part: " + focusable.map(describe).join(", "));
      world.now = { ...world.now, activity: "paused" };
      await advance(2000);
      inText(onPage, where + ", paused");
      check(!form.hasAttribute("data-mic"), where + ", text mode: the composer's form still says data-mic");
    }
  },

  // ---- task 372: today's first conversation on yesterday's page -------------------------------
  //
  // The newest page shows 2026-11-29 (`data-voice-day`); /voice/now's open conversation is of a
  // later day when it was started after midnight (`started` "2026-11-30 …"). Such a conversation
  // is not drawn on the page; the page reloads once for it, so the server shows it under Today.

  // R2, R3: on the newest page of 2026-11-29 a conversation started 2026-11-30 is not drawn: no
  // heading, no bubble, no iter:voice-drawn; the page reloads itself once (location.replace of its
  // own URL, or reload), and the polls after it do not reload again. Fails today: voice.js draws
  // it into yesterday's log and never reloads.
  async a_later_days_conversation_is_not_drawn_and_the_page_reloads_once() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    check(world.reloads.length === 0, "the page reloaded for a conversation of its own day: " + JSON.stringify(world.reloads));
    const before = textOf($("[data-voice-log]"));
    const heard = drawnEvents();
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await advance(3000);
    notDrawn(before, "the newest page of 2026-11-29");
    check(heard.length === 0, "the page sent iter:voice-drawn " + heard.length + " times for a conversation it does not show");
    check(world.reloads.length === 1, "a conversation of a later day: the page reloaded " + world.reloads.length + " times, not once: " + JSON.stringify(world.reloads));
    world.now = { ...quiet(), conversation: { ...NEXT_DAY, lines: NEXT_DAY.lines.concat([{ at: "09:00:04", who: "iter", text: "Good morning." }]) } };
    await advance(6000);
    notDrawn(before, "the next polls");
    check(world.reloads.length === 1, "the next polls reloaded the page again: " + JSON.stringify(world.reloads));
  },

  // R3: the empty `/` (no conversations at all, so no data-voice-day) does not draw the first
  // conversation ever either: it reloads once, and the server shows it under Today. Fails today:
  // voice.js draws it into the empty page and never reloads.
  async the_empty_home_reloads_once_for_the_first_conversation() {
    world.pageKind = "voice";
    world.day = null;
    world.now = quiet();
    await navigate();
    await advance(2000);
    check(!$("[data-voice-page]").hasAttribute("data-voice-day"), "the harness: the empty / says a day");
    check(world.reloads.length === 0, "the empty / reloaded with no conversation: " + JSON.stringify(world.reloads));
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await advance(3000);
    notDrawn("", "the empty /");
    check(world.reloads.length === 1, "the first conversation on the empty /: the page reloaded " + world.reloads.length + " times, not once: " + JSON.stringify(world.reloads));
  },

  // R4: no loop: a page loaded after the reload that still shows 2026-11-29 (the server has not
  // caught up) neither draws the same conversation nor reloads again for it, poll after poll; a
  // conversation of a later day with another id does reload once more. Fails today: the first
  // page never reloads.
  async a_conversation_reloads_the_page_only_once() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await navigate();
    await advance(3000);
    check(world.reloads.length === 1, "a conversation of a later day: the page reloaded " + world.reloads.length + " times, not once: " + JSON.stringify(world.reloads));
    await navigate();
    const before = textOf($("[data-voice-log]"));
    await advance(6000);
    notDrawn(before, "the page after the reload, still of 2026-11-29");
    check(world.reloads.length === 0, "the page after the reload reloaded again for the same conversation: " + JSON.stringify(world.reloads));
    const another = { id: "2026-11-30/1000", started: "2026-11-30 10:00", lines: [{ at: "10:00:00", who: "user", text: "Another one." }] };
    world.now = { ...quiet(), conversation: another };
    await advance(3000);
    check(world.reloads.length === 1, "another conversation of a later day: the page reloaded " + world.reloads.length + " times, not once: " + JSON.stringify(world.reloads));
  },

  // R5: unchanged: a conversation of the page's own day is drawn and never reloads, also one
  // started on 2026-11-29 that goes on after midnight (its lines say 00:10); an older day
  // (data-voice-before) and the bottom chat never reload for a later day's conversation. Passes
  // today; a guard for the day check.
  async a_conversation_of_the_pages_day_is_drawn_and_never_reloads() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    const heard = drawnEvents();
    const late = { ...OPEN, lines: OPEN.lines.concat([{ at: "00:10:00", who: "user", text: "Still up after midnight." }]) };
    world.now = { ...quiet(), conversation: late };
    await advance(3000);
    check(textOf($("[data-voice-log]")).includes("Still up after midnight."), "yesterday's open conversation going on after midnight was not drawn on its day's page");
    const fresh = { id: "2026-11-29/1600", started: "2026-11-29 16:00", lines: [{ at: "16:00:00", who: "user", text: "Hello again." }] };
    world.now = { ...quiet(), conversation: fresh };
    await advance(3000);
    check(!!$('[data-voice-conversation="2026-11-29/1600"]'), "a new conversation of the page's day was not drawn: " + textOf($("[data-voice-log]")));
    check(heard.length >= 2, "the page's own day: iter:voice-drawn came " + heard.length + " times");
    check(world.reloads.length === 0, "the page reloaded for conversations of its own day: " + JSON.stringify(world.reloads));
    world.pageKind = "olderDay";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await advance(3000);
    check(world.reloads.length === 0, "an older day reloaded for a later day's conversation: " + JSON.stringify(world.reloads));
    world.pageKind = undefined;
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await openChat();
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await advance(3000);
    check(world.reloads.length === 0, "the bottom chat (a task's page) reloaded for a later day's conversation: " + JSON.stringify(world.reloads));
  },

  // R3, R6: the reload keeps the chat page's composer as it was: its unsent draft is in the
  // composer of the page that comes after it (now of 2026-11-30), and the focus too, since the
  // composer had it; that page, of the conversation's day, does not reload. Fails today: the page
  // never reloads, and nothing saves the chat page's draft or focus.
  async a_reload_keeps_the_draft_and_the_focus_of_the_chat_page() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    const text = () => $("form[data-voice-page-send] textarea");
    text().focus();
    text().value = "half a thought";
    text().dispatchEvent(new EventStub("input", { bubbles: true }));
    await advance(100);
    world.now = { ...quiet(), conversation: NEXT_DAY };
    await advance(3000);
    check(world.reloads.length === 1, "a conversation of a later day: the page reloaded " + world.reloads.length + " times, not once: " + JSON.stringify(world.reloads));
    world.day = "2026-11-30";
    await navigate();
    check(text().value === "half a thought", "after the reload the draft is " + JSON.stringify(text().value) + ", not \"half a thought\"");
    check(world.document.activeElement === text(), "the composer had the focus before the reload and not after it: " + describe(world.document.activeElement));
    await advance(3000);
    check(world.reloads.length === 0, "the page of the conversation's own day reloaded: " + JSON.stringify(world.reloads));
  },

  // ---- task 424: the chat page after a live swap ------------------------------------------------
  //
  // On the chat page the log and the composer are inside <main data-live>: any db change makes
  // live.js put the server's fresh <main> in place (a new section, log, form and field) and fire
  // iter:live (swapChatPage). voice.js must work on the fresh ones, as it did on those of the load.

  // R1: after a swap a typed turn is sent from the fresh composer by fetch (POST /voice/send), the
  // page not left, the field emptied: by Enter, by a submit (requestSubmit, a form with no script's
  // Send) and by the AI button with the draft; each once, also after a second swap whose iter:live
  // comes twice (nothing armed twice). Fails today: the listeners are on the detached form, so
  // Enter sends nothing and the fresh form's submit is a navigation.
  async the_chat_page_sends_by_fetch_after_a_live_swap() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    const left = world.navigated.length;
    const sent = () => posts("/voice/send").map((f) => bodyText(f.body));
    const first = $("form[data-voice-page-send]");
    await swapChatPage(1);
    check($("form[data-voice-page-send]") !== first, "the harness: the swap left the same form");
    await typeOnPage("First.");
    const enter = await press("Enter");
    await advance(200);
    check(enter.defaultPrevented, "after a swap Enter in the fresh composer is not taken by the script (it would add a new line)");
    check(sent().length === 1 && /First\./.test(sent()[0]), "after a swap Enter: the POSTs to /voice/send are " + JSON.stringify(sent()) + ", not one with First.");
    check(pageText().value === "", "after a swap Enter: the fresh field is not emptied: " + JSON.stringify(pageText().value));
    world.document.body.focus();
    await swapChatPage(2);
    await typeOnPage("Second.");
    const submit = new EventStub("submit", { bubbles: true, cancelable: true });
    $("form[data-voice-page-send]").dispatchEvent(submit);
    await advance(200);
    check(submit.defaultPrevented, "after two swaps the fresh composer's submit is not prevented: the browser posts the form and leaves the page");
    check(sent().length === 2 && /Second\./.test(sent()[1]), "after two swaps a submit: the POSTs to /voice/send are " + JSON.stringify(sent()) + ", not one more with Second.");
    check(pageText().value === "", "after two swaps a submit: the fresh field is not emptied: " + JSON.stringify(pageText().value));
    await typeOnPage("Third.");
    await clickOn(button());
    await advance(200);
    pieClosed("the AI button with a draft after two swaps");
    check(sent().length === 3 && /Third\./.test(sent()[2]), "after two swaps the AI button: the POSTs to /voice/send are " + JSON.stringify(sent()) + ", not one more with Third.");
    check(pageText().value === "", "after two swaps the AI button: the fresh field is not emptied: " + JSON.stringify(pageText().value));
    check(world.navigated.length === left, "a send after a swap left the page: " + JSON.stringify(world.navigated.slice(left)));
  },

  // R2: after a swap the open conversation's next line (a /voice/now change) is drawn into the
  // fresh log, in the document, once (one heading, no bubble twice), iter:voice-drawn comes, and
  // nothing goes into the old, detached log. Fails today: voice.js draws into the log of the load.
  async the_chat_page_draws_into_the_fresh_log_after_a_live_swap() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    const oldLog = (await swapChatPage(1)).querySelector("[data-voice-log]");
    const heard = drawnEvents();
    const line = "Drawn after the swap.";
    world.now = { ...quiet(), conversation: { ...OPEN, lines: OPEN.lines.concat([{ at: "14:08:00", who: "iter", text: line }]) } };
    await advance(3000);
    const log = $("[data-voice-log]");
    check(log !== oldLog, "the harness: the swap left the same log");
    const text = textOf(log);
    check(text.includes(line), "after a swap the open conversation's new line is not in the page's log: " + text);
    check(!textOf(oldLog).includes(line), "after a swap the new line was drawn into the old, detached log");
    check(log.querySelectorAll('[data-voice-conversation="' + OPEN.id + '"]').length === 1, "after a swap the open conversation is headed more than once: " + text);
    check(text.split("You have three tasks.").length === 2, "after a swap a line of the open conversation shows twice: " + text);
    check(heard.length >= 1, "after a swap drawing into the log sent no iter:voice-drawn");
    check(world.reloads.length === 0, "after a swap the page reloaded for its own day's conversation: " + JSON.stringify(world.reloads));
  },

  // R3: after a swap the composer state is the fresh form's: typing in the fresh field marks
  // #voice data-draft (the button says send) and clearing it drops it; mic mode marks the fresh
  // form data-mic with its state word, at once when the swap comes in mic mode; a pause puts the
  // fresh form back in text mode. Fails today: drafted and drawMode mark the detached composer.
  async the_chat_page_composer_follows_the_mic_and_the_draft_after_a_live_swap() {
    world.pageKind = "voice";
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await advance(2000);
    await swapChatPage(1);
    await typeOnPage("A draft.");
    check(voice().hasAttribute("data-draft"), "after a swap typing in the fresh field does not mark #voice data-draft");
    check(button().getAttribute("aria-label") === "Send the message", "after a swap with a draft the button says " + JSON.stringify(button().getAttribute("aria-label")));
    await typeOnPage("");
    check(!voice().hasAttribute("data-draft"), "after a swap clearing the fresh field leaves #voice data-draft");
    world.document.body.focus();
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await advance(2000);
    inMic(true, "after a swap, listen runs");
    check($("form[data-voice-page-send]").hasAttribute("data-mic"), "after a swap, listen runs: the fresh form does not say data-mic");
    check(stateWord(true) === "Listening…", "after a swap, listen runs: the fresh word is " + JSON.stringify(stateWord(true)));
    await swapChatPage(1);
    inMic(true, "a swap in mic mode");
    check($("form[data-voice-page-send]").hasAttribute("data-mic"), "a swap in mic mode: the fresh form does not say data-mic");
    world.now = { ...world.now, activity: "paused" };
    await advance(2000);
    inText(true, "paused after a swap");
    check(!$("form[data-voice-page-send]").hasAttribute("data-mic"), "paused after a swap: the fresh form still says data-mic");
  },

  // ---- task 360 ------------------------------------------------------------------------------
  // The chat page (`/`, `/chat/<day>`: no bottom chat) keeps the last error toasted in
  // sessionStorage `iter.voice` (`toasted`), as the other pages do since R61, so a reload or a
  // navigation does not toast it again; it adds or clears only `toasted`, never the rest.

  // R1: an error from /voice/now toasted on the chat page is kept as `toasted` (and the chat page
  // does not say the bottom chat is open); a reload of the chat page with the same error raises no
  // toast. Fails today: save() skips the chat page, `iter.voice` stays unset, the reload toasts again.
  async a_reload_of_the_chat_page_does_not_toast_the_same_error_again() {
    world.pageKind = "voice";
    world.now = { ...quiet(), error: FAILED_TURN };
    await navigate();
    await advance(2000);
    check(errorToasts(FAILED_TURN).length === 1, "the chat page did not say the error in one error toast: " + JSON.stringify(world.toasts));
    const state = saved();
    check(state && state.toasted === FAILED_TURN, "the chat page did not keep the error toasted in sessionStorage iter.voice: " + JSON.stringify(state));
    check(state.open !== true, "the chat page saved the bottom chat as open: " + JSON.stringify(state));
    await navigate();
    await advance(6000);
    check(errorToasts(FAILED_TURN).length === 0, "a reload of the chat page toasted the same error again: " + JSON.stringify(world.toasts));
  },

  // R2: the chat page leaves the rest of the saved state as it is: a bottom chat left open on a task
  // page (chat mode, a draft) is still in `iter.voice` once the chat page has toasted an error, and
  // the next task page shows it open with the draft, without the same toast. With no saved state
  // and no error the chat page writes nothing. Fails today on `toasted` (and the next page's toast).
  async the_chat_page_keeps_the_rest_of_the_saved_state() {
    world.pageKind = "voice";
    world.now = quiet();
    await navigate();
    await advance(4000);
    check(world.session.get("iter.voice") == null, "with no saved state and no error the chat page wrote iter.voice: " + world.session.get("iter.voice"));
    world.pageKind = null;
    world.now = { ...quiet(), conversation: OPEN };
    await navigate();
    await openChat();
    await typeInto("half a thought");
    world.pageKind = "voice";
    world.now = { ...quiet(), error: FAILED_TURN, conversation: OPEN };
    await navigate();
    await advance(2000);
    check(errorToasts(FAILED_TURN).length === 1, "the chat page did not say the error in one error toast: " + JSON.stringify(world.toasts));
    const state = saved();
    check(state && state.open === true && state.mode === "chat" && state.draft === "half a thought", "the chat page lost the open bottom chat's saved state: " + JSON.stringify(state));
    check(state.toasted === FAILED_TURN, "the chat page did not add the error toasted to the saved state: " + JSON.stringify(state));
    world.pageKind = null;
    await navigate();
    chatOn("chat", "the task page after the chat page");
    check(field().value === "half a thought", "the draft did not come back after the chat page: " + JSON.stringify(field().value));
    await advance(4000);
    check(errorToasts(FAILED_TURN).length === 0, "the task page toasted the error the chat page had toasted: " + JSON.stringify(world.toasts));
  },

  // R3: when /voice/now brings no error on the chat page, `toasted` is cleared from the saved state
  // (the entry removed when nothing else is in it), so the same error coming back later, also after
  // a reload, is toasted again. Fails today: the chat page never keeps the error in the first place.
  async the_chat_page_clears_the_error_toasted_when_it_is_gone() {
    world.pageKind = "voice";
    world.now = { ...quiet(), error: FAILED_TURN };
    await navigate();
    await advance(2000);
    check(errorToasts(FAILED_TURN).length === 1, "the chat page did not say the error in one error toast: " + JSON.stringify(world.toasts));
    check((saved() || {}).toasted === FAILED_TURN, "the chat page did not keep the error toasted: " + JSON.stringify(saved()));
    world.now = quiet();
    await advance(2000);
    check(world.session.get("iter.voice") == null, "the error is gone and iter.voice is still there: " + world.session.get("iter.voice"));
    world.now = { ...quiet(), error: FAILED_TURN };
    await navigate();
    await advance(2000);
    check(errorToasts(FAILED_TURN).length === 1, "the error came back after it was gone and was not toasted again: " + JSON.stringify(world.toasts));
  },

  // R4: an error toasted on the chat page is not toasted again on a task page, and one toasted on a
  // task page is not toasted again on the chat page. Fails today on the first half (the chat page
  // keeps nothing); the second half held already.
  async an_error_toasted_on_one_page_is_not_toasted_on_the_other() {
    world.pageKind = "voice";
    world.now = { ...quiet(), error: FAILED_TURN };
    await navigate();
    await advance(2000);
    check(errorToasts(FAILED_TURN).length === 1, "the chat page did not say the error in one error toast: " + JSON.stringify(world.toasts));
    world.pageKind = null;
    await navigate();
    await advance(4000);
    check(errorToasts(FAILED_TURN).length === 0, "the task page toasted the error the chat page had toasted: " + JSON.stringify(world.toasts));
    const OTHER = "error: whisper could not load its model";
    world.now = { ...quiet(), log: OTHER };
    await advance(2000);
    check(errorToasts(OTHER).length === 1, "the task page did not say listen's error in one error toast: " + JSON.stringify(world.toasts));
    world.pageKind = "voice";
    await navigate();
    await advance(4000);
    check(errorToasts(OTHER).length === 0, "the chat page toasted the error the task page had toasted: " + JSON.stringify(world.toasts));
  },

  // ---- task 357: a live transcript of the user's speech ----------------------------------------
  //
  // R6: in mic mode while the loop listens (the bottom chat open, or the chat page), voice.js
  // polls GET /voice/heard (`{text}`) every 400 ms; a non-empty text takes the place of
  // "Listening…" in the state slot, which then says `data-heard`; an empty one gives "Listening…"
  // back. Not polled in text mode, with the chat closed, or in another state (thinking...).

  // R6: the draft shows in the state slot within a poll, follows each new draft, and goes back to
  // "Listening…" when the draft is gone; polled about every 400 ms. In the bottom chat and on the
  // chat page. Fails today: /voice/heard is never asked.
  async in_mic_mode_the_users_words_show_as_they_speak() {
    const asked = () => world.fetches.filter((f) => f.method === "GET" && f.path === "/voice/heard").length;
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await openChat();
    for (const onPage of [false, true]) {
      if (onPage) {
        world.heard = "";
        world.pageKind = "voice";
        await navigate();
      }
      const where = onPage ? "the chat page" : "the bottom chat";
      await advance(2000);
      inMic(onPage, where);
      check(stateWord(onPage) === "Listening…", where + ": no draft yet, the word is " + JSON.stringify(stateWord(onPage)));
      const before = asked();
      world.heard = "what are my ta";
      await advance(500);
      check(stateWord(onPage) === "what are my ta", where + ": the draft did not show in the state slot: " + JSON.stringify(stateWord(onPage)));
      check(micPart(onPage, "[data-voice-state]").hasAttribute("data-heard"), where + ": the state slot showing the draft does not say data-heard");
      inMic(onPage, where + " with a draft");
      world.heard = "what are my tasks for today";
      await advance(500);
      check(stateWord(onPage) === "what are my tasks for today", where + ": the next draft did not replace it: " + JSON.stringify(stateWord(onPage)));
      await advance(1000);
      const polls = asked() - before;
      check(polls >= 4 && polls <= 6, where + ": " + polls + " polls of /voice/heard in 2 s, expected one every 400 ms");
      world.heard = "";
      await advance(500);
      check(stateWord(onPage) === "Listening…", where + ": the draft gone, the word is " + JSON.stringify(stateWord(onPage)));
      check(!micPart(onPage, "[data-voice-state]").hasAttribute("data-heard"), where + ": data-heard stays without a draft");
    }
  },

  // R6: /voice/heard is not polled with the chat closed, in text mode (the loop paused), nor while
  // the agent thinks; a draft left then does not take the place of "Thinking…". Holds on today's
  // voice.js, which never polls: it guards the poll the develop run adds.
  async the_users_words_are_polled_only_while_listening_in_mic_mode() {
    const asked = () => world.fetches.filter((f) => f.method === "GET" && f.path === "/voice/heard").length;
    world.heard = "what are my ta";
    world.now = { ...quiet(), listening: true, activity: "listening", conversation: OPEN };
    await advance(6000);
    check(asked() === 0, "the chat is closed: /voice/heard was polled " + asked() + " times");
    await openChat();
    world.now = { ...world.now, activity: "thinking" };
    await advance(2000);
    let before = asked();
    await advance(2000);
    check(asked() === before, "thinking: /voice/heard still polled");
    check(stateWord(false) === "Thinking…", "thinking: the word is " + JSON.stringify(stateWord(false)));
    world.now = { ...world.now, activity: "paused" };
    await advance(2000);
    inText(false, "paused");
    before = asked();
    await advance(2000);
    check(asked() === before, "text mode: /voice/heard still polled");
  },
};

// Task 360: a failed typed turn as /voice/now brings it, and the error toasts that say `text`.
const FAILED_TURN = "claude exited with 1";
function errorToasts(text) {
  return world.toasts.filter((t) => t.kind === "error" && t.text.includes(text));
}

// Task 424: a live swap of the chat page, as live.js does it: <main>'s children replaced by the
// server's fresh ones (a new section, log, composer and field), then iter:live on document,
// `events` times (a second one with nothing swapped arms nothing twice). Returns the old section.
async function swapChatPage(events) {
  const old = $("[data-voice-page]");
  $("#main").replaceChildren(voicePageSection((...a) => h(world.document, ...a)));
  for (let i = 0; i < events; i++) world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
  await advance(50);
  return old;
}

// Task 424: the chat page's text field as it is now, and typing `value` into it (an input event).
function pageText() {
  return $("form[data-voice-page-send] textarea");
}
async function typeOnPage(value) {
  pageText().focus();
  pageText().value = value;
  pageText().dispatchEvent(new EventStub("input", { bubbles: true }));
  await advance(100);
}

// Task 372: the open conversation of the day after the newest page's (2026-11-29).
const NEXT_DAY = { id: "2026-11-30/0900", started: "2026-11-30 09:00", lines: [{ at: "09:00:00", who: "user", text: "A new day." }] };

// Task 372: the `iter:voice-drawn` events from now on (task 371's).
function drawnEvents() {
  const heard = [];
  world.document.addEventListener("iter:voice-drawn", () => heard.push(true));
  return heard;
}

// Task 372 (R2): NEXT_DAY is not on the chat page: no heading of it, none of its lines, the log's
// text as it was (`before`).
function notDrawn(before, where) {
  const log = $("[data-voice-log]");
  const now = textOf(log);
  check(!$('[data-voice-conversation="' + NEXT_DAY.id + '"]'), where + ": a later day's conversation got a heading in the log: " + now);
  check(!now.includes("A new day.") && !now.includes("Good morning."), where + ": a later day's conversation was drawn: " + now);
  check(now === before, where + ": the log changed: " + now);
}

// What is set and removed on #voice from now on (across navigations), in order.
function recordVoiceAttributes() {
  const log = [];
  const proto = live.ElementStub.prototype;
  const set = proto.setAttribute;
  const remove = proto.removeAttribute;
  proto.setAttribute = function (n, v) {
    if (this.id === "voice" || (n === "id" && v === "voice")) log.push({ op: "set", name: n });
    return set.call(this, n, v);
  };
  proto.removeAttribute = function (n) {
    if (this.id === "voice" && this.hasAttribute(n)) log.push({ op: "remove", name: n });
    return remove.call(this, n);
  };
  return log;
}

async function main() {
  const [script, name] = process.argv.slice(2);
  if (name === "--list") {
    console.log(Object.keys(scenarios).join("\n"));
    return;
  }
  const scenario = scenarios[name];
  if (!script || !scenario) {
    console.error("usage: node harness.js <voice.js> <scenario>; scenarios: " + Object.keys(scenarios).join(", "));
    process.exit(2);
  }
  SCRIPT = script;
  await boot();
  await advance(10);
  await scenario();
  console.log("ok");
}

main().catch((e) => {
  console.log("FAILED: " + (e && e.message ? e.message : e));
  if (e && e.stack && !/^Error: /.test(String(e.message))) console.log(e.stack);
  process.exit(1);
});
