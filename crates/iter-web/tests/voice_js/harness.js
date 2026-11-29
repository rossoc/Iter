// Runs ui/voice.js under node against the hand-made DOM, events and clock of ../live_js/harness.js,
// with a fake fetch standing in for the voice routes, and checks one scenario of the voice button,
// its pie and its panel (R2, R3, R10, R11 of task 347).
//
//   node harness.js <path of voice.js> <scenario>
//   node harness.js <path of voice.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/voice_js_tests.rs, which skips when node is missing. No packages needed.
//
// The page is the frame's voice markup (ui/voice.rs) as the plan fixes it:
//
//   <div id="voice" class="voice">
//     <a id="voice-button" class="voice-button" href="/voice" aria-haspopup="menu"
//        aria-expanded="false" aria-controls="voice-pie"><svg class="i">Voice</a>
//     <div id="voice-pie" class="voice-pie" role="menu" hidden>
//       <button class="voice-dot" role="menuitem" type="button" data-voice-feature="history">
//       ... "send", "talk"
//     </div>
//     <section id="voice-panel" class="voice-panel" aria-label="Voice" hidden>
//       <nav> <button type="button" data-voice-show="history|send|talk"> ... <button data-voice-close>
//       <div data-voice-view="history"><ol class="voice-history" data-voice-list></ol></div>
//       <form data-voice-view="send" method="post" action="/voice/send"><textarea name="text">
//       <div data-voice-view="talk"><button type="button" data-voice-listen>Start</button>
//         <div data-voice-now></div></div>
//     </section>
//   </div>
//
// The button sits at the bottom right of a 1280x800 window and the dots are fanned round it at
// 80 px: History to the left, Send up-left, Talk above. The DOM has no HTML parser: the script
// builds what it shows with createElement/textContent from the routes' JSON. It hears pointer,
// click, keydown and scroll events (no IntersectionObserver). The stub does no layout: a scenario
// that cares whether the history overflows sets `scrollHeight`/`clientHeight` itself.
//
// A browser drags a link (and an image or icon in it) natively: after pointerdown and a move it
// fires `dragstart`, and unless that is prevented it takes the pointer over: `pointercancel`, then
// no pointerup and no click (R12, round 2). `nativeDrag` plays that.
"use strict";
const fs = require("fs");
const vm = require("vm");
const live = require("../live_js/harness.js");
const { advance, EventStub, CustomEventStub, Listening, DocumentStub, h, world, check, describe } = live;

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
  }
}

// ---- the page --------------------------------------------------------------------------------------

const BUTTON = { left: 1200, top: 740, width: 48, height: 48 }; // centre (1224, 764)
const DOTS = {
  history: { left: 1126, top: 746, width: 36, height: 36 }, // centre (1144, 764)
  send: { left: 1149, top: 689, width: 36, height: 36 }, //    centre (1167, 707)
  talk: { left: 1206, top: 666, width: 36, height: 36 }, //    centre (1224, 684)
};

function page(doc) {
  const e = (...a) => h(doc, ...a);
  const button = e(
    "a#voice-button.voice-button",
    { href: "/voice", "aria-haspopup": "menu", "aria-expanded": "false", "aria-controls": "voice-pie" },
    e("svg.i", { "aria-hidden": "true" }),
    "Voice"
  );
  button._rect = BUTTON;
  const dot = (feature, label) => {
    const d = e("button.voice-dot", { type: "button", role: "menuitem", "data-voice-feature": feature }, label);
    d._rect = DOTS[feature];
    return d;
  };
  const pie = e("div#voice-pie.voice-pie", { role: "menu", hidden: "" }, dot("history", "History"), dot("send", "Send"), dot("talk", "Talk"));
  const show = (feature, label) => e("button", { type: "button", "data-voice-show": feature }, label);
  const panel = e(
    "section#voice-panel.voice-panel",
    { "aria-label": "Voice", hidden: "" },
    e("nav", null, show("history", "History"), show("send", "Send"), show("talk", "Talk"), e("button", { type: "button", "data-voice-close": "" }, "Close")),
    e("div", { "data-voice-view": "history" }, e("ol.voice-history", { "data-voice-list": "" })),
    e(
      "form",
      { "data-voice-view": "send", method: "post", action: "/voice/send" },
      e("textarea", { name: "text" }),
      e("button", { type: "submit" }, "Send")
    ),
    e("div", { "data-voice-view": "talk" }, e("button", { type: "button", "data-voice-listen": "" }, "Start"), e("div", { "data-voice-now": "" }))
  );
  const html = e(
    "html",
    null,
    e("head", null, e("title", null, "Page")),
    e(
      "body",
      null,
      e("header.bar", null, e("a#home", { href: "/" }, "Home")),
      e("main#main", { "data-live": "", tabindex: "-1" }, e("h1", null, "v1")),
      e("div#voice.voice", null, button, pie, panel),
      e("div#toasts.toasts", { "aria-live": "polite" })
    )
  );
  doc.appendChild(html);
  return doc;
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

function build() {
  const document = new DocumentStub();
  page(document);
  const window = new Listening();
  world.window = window;
  world.document = document;
  world.location = { href: "http://127.0.0.1:3000/task/1", origin: "http://127.0.0.1:3000", pathname: "/task/1", assign() {}, reload() {} };
  world.fetches = [];
  world.toasts = [];
  world.captured = null;
  world.now = { listening: false, thinking: false, conversation: null, log: null };

  live.ElementStub.prototype.setPointerCapture = function () {
    world.captured = this;
  };
  live.ElementStub.prototype.releasePointerCapture = function () {
    if (world.captured === this) world.captured = null;
  };
  live.ElementStub.prototype.hasPointerCapture = function () {
    return world.captured === this;
  };
  live.ElementStub.prototype.animate = function () {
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
    if (method === "POST" && url.pathname === "/voice/send") return answer(202, { ok: true });
    if (method === "POST" && url.pathname === "/voice/listen/start") {
      world.now = { ...world.now, listening: true };
      return answer(202, { ok: true });
    }
    if (method === "POST" && url.pathname === "/voice/listen/stop") {
      world.now = { ...world.now, listening: false };
      return answer(202, { ok: true });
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
    KeyboardEvent: EventStub,
    MouseEvent: PointerEventStub,
    PointerEvent: PointerEventStub,
    FocusEvent: EventStub,
    innerWidth: 1280,
    innerHeight: 800,
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }),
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
    iterToast: (kind, text) => world.toasts.push({ kind, text }),
  });
  window.top = window;
  window.parent = window;
  return window;
}

// ---- driving it ----------------------------------------------------------------------------------

const $ = (sel) => world.document.querySelector(sel);
const button = () => $("#voice-button");
const pie = () => $("#voice-pie");
const panel = () => $("#voice-panel");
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

// The history's scrollers (its view and its list) laid out as `scrollHeight` of content in a
// `clientHeight` box, scrolled to the top.
function layout(scrollHeight, clientHeight) {
  for (const el of [view("history"), $("[data-voice-list]")]) {
    el.scrollHeight = scrollHeight;
    el.clientHeight = clientHeight;
    el.scrollTop = 0;
  }
}

// A click on `el`: through the geometry for the button and the dots (placed), straight on it for
// the panel's own controls (the stub does no layout).
async function clickOn(el) {
  if (el._rect) return drag(centre(el));
  pointer("pointerdown", 0, 0, el);
  pointer("pointerup", 0, 0, el);
  world.captured = null;
  const click = new PointerEventStub("click", { bubbles: true, cancelable: true, detail: 1 });
  el.dispatchEvent(click);
  await advance(50);
  return click;
}

// A key pressed on the focused element; Enter on a link or a button (and Space on a button) then
// clicks it, as a browser does, unless the keydown was prevented.
async function press(key) {
  const el = world.document.activeElement;
  const ev = new EventStub("keydown", { bubbles: true, cancelable: true, key });
  el.dispatchEvent(ev);
  const activates = (key === "Enter" && (el.tagName === "A" || el.tagName === "BUTTON")) || (key === " " && el.tagName === "BUTTON");
  if (activates && !ev.defaultPrevented) {
    el.dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true, detail: 0 }));
  }
  await advance(50);
}

function view(feature) {
  return $('[data-voice-view="' + feature + '"]');
}

// The panel is open on `feature` and only on it.
function openOn(feature, why) {
  check(shown(panel()), why + ": the panel is open");
  for (const f of ["history", "send", "talk"]) {
    const v = view(f);
    if (f === feature) check(shown(v), why + ": the " + f + " view shows");
    else check(!shown(v), why + ": the " + f + " view is hidden while " + feature + " is open");
  }
}

function pieOpen(why) {
  check(shown(pie()), why + ": the dots show");
  check(button().getAttribute("aria-expanded") === "true", why + ": the button says it is expanded (" + button().getAttribute("aria-expanded") + ")");
}

function pieClosed(why) {
  check(!shown(pie()), why + ": the dots are hidden");
  check(button().getAttribute("aria-expanded") !== "true", why + ": the button says it is collapsed");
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

async function openFeature(feature) {
  await clickOn(button());
  await clickOn(dot(feature));
  openOn(feature, "opened " + feature);
}

// ---- scenarios -----------------------------------------------------------------------------------

const scenarios = {
  // R2: a click on the button shows the three dots and does not follow its /voice link.
  async a_click_shows_the_dots_and_does_not_leave_the_page() {
    pieClosed("at load");
    check(!shown(panel()), "at load the panel is closed");
    const click = await clickOn(button());
    check(click.defaultPrevented, "the click on the button did not stay on the page (its /voice link was followed)");
    pieOpen("after a click on the button");
    check(!shown(panel()), "a click on the button opens no feature yet");
  },

  // R2: a click on a dot opens its feature in the panel and folds the dots.
  async a_click_on_a_dot_opens_its_feature() {
    await clickOn(button());
    await clickOn(dot("send"));
    openOn("send", "after a click on Send");
    pieClosed("once a feature is open");
  },

  // R2: press on the button, drag, release: the dot nearest the release point opens, even when the
  // release is not on a dot.
  async a_release_picks_the_nearest_dot() {
    await drag(centre(button()), { x: 1180, y: 770 }, { x: 1120, y: 775 });
    openOn("history", "released left of the button, nearest History");
    $("[data-voice-close]").dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true }));
    await advance(50);
    check(!shown(panel()), "the close button closes the panel");
    await drag(centre(button()), { x: 1226, y: 700 }, { x: 1230, y: 650 });
    openOn("talk", "released above the button, nearest Talk");
  },

  // R2: a press dragged back onto the button and released there leaves the dots open, no feature.
  async a_release_on_the_button_leaves_the_dots_open() {
    await drag(centre(button()), { x: 1180, y: 740 }, { x: 1230, y: 770 });
    pieOpen("released on the button");
    check(!shown(panel()), "no feature opens on a release on the button");
  },

  // R2: Esc folds the dots and gives focus back to the button.
  async escape_closes_the_dots() {
    await clickOn(button());
    pieOpen("after a click");
    dot("history").focus();
    await press("Escape");
    pieClosed("after Esc");
    check(world.document.activeElement === button(), "focus is back on the button, not " + describe(world.document.activeElement));
  },

  // R2: from the keyboard: Enter on the button opens the dots with focus on the first; the arrows
  // move between them; Enter opens the focused one.
  async the_dots_are_reached_with_the_keyboard() {
    button().focus();
    await press("Enter");
    pieOpen("after Enter on the button");
    check(world.document.activeElement === dot("history"), "focus is on the first dot, not " + describe(world.document.activeElement));
    await press("ArrowRight");
    check(world.document.activeElement === dot("send"), "ArrowRight moves to Send, not " + describe(world.document.activeElement));
    await press("ArrowLeft");
    check(world.document.activeElement === dot("history"), "ArrowLeft moves back to History, not " + describe(world.document.activeElement));
    await press("ArrowDown");
    await press("ArrowDown");
    check(world.document.activeElement === dot("talk"), "ArrowDown twice reaches Talk, not " + describe(world.document.activeElement));
    await press("ArrowUp");
    check(world.document.activeElement === dot("send"), "ArrowUp moves back to Send, not " + describe(world.document.activeElement));
    await press("ArrowDown");
    await press("Enter");
    openOn("talk", "after Enter on Talk");
  },

  // R3: the panel switches between the features and closes; focus goes back to the button.
  async the_panel_switches_and_closes() {
    await openFeature("history");
    await clickOn($('[data-voice-show="talk"]'));
    openOn("talk", "after switching to Talk");
    await clickOn($('[data-voice-show="send"]'));
    openOn("send", "after switching to Send");
    await clickOn($("[data-voice-close]"));
    check(!shown(panel()), "the close button closes the panel");
    pieClosed("after closing");
    check(world.document.activeElement === button(), "focus is back on the button, not " + describe(world.document.activeElement));
  },

  // R3: a live swap (live.js replaces <main> and fires iter:live) leaves the panel open on its
  // feature, and Talk keeps polling.
  async the_panel_survives_a_live_swap() {
    await openFeature("talk");
    await advance(2000);
    const main = $("#main");
    main.replaceChildren(h(world.document, "h1", null, "v2"));
    world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
    await advance(50);
    openOn("talk", "after a live swap");
    const polled = fetchesOf("/voice/now").length;
    await advance(4000);
    check(fetchesOf("/voice/now").length > polled, "Talk still polls /voice/now after the swap");
  },

  // R5: History lists the conversations as the server orders them (newest first), both sides of
  // each, and asks for the older page (?before=<cursor>) when the list is scrolled to its end, once,
  // adding it below; with no cursor left it asks for nothing more.
  async history_is_newest_first_and_loads_older_pages_on_scroll() {
    // the first page overflows the panel: the older one waits for a scroll (see R16 below)
    layout(1000, 400);
    await openFeature("history");
    await advance(100);
    check(fetchesOf("/voice/history").length === 1, "the first page is asked for once: " + JSON.stringify(world.fetches));
    const list = $("[data-voice-list]");
    let text = textOf(list);
    const order = (t, words) => words.map((w) => t.indexOf(w));
    const first = order(text, ["words e", "reply e", "words d", "reply d"]);
    check(first.every((i) => i >= 0), "the first page shows both sides of each conversation: " + text);
    check(first.every((i, k) => k === 0 || i > first[k - 1]), "newest first, each reply after its words: " + text);
    check(text.indexOf("words c") < 0, "the older page is not there before a scroll");

    const scroller = [view("history"), list];
    for (const el of scroller) {
      el.scrollHeight = 1000;
      el.clientHeight = 400;
      el.scrollTop = 590;
      el.dispatchEvent(new EventStub("scroll"));
    }
    await advance(300);
    const older = fetchesOf("/voice/history").filter((f) => /before=c1/.test(f.query));
    check(older.length === 1, "one ask for the older page (?before=c1): " + JSON.stringify(world.fetches));
    text = textOf(list);
    const all = order(text, ["words e", "words d", "words c", "words b"]);
    check(all.every((i, k) => i >= 0 && (k === 0 || i > all[k - 1])), "the older page is added below, still newest first: " + text);

    for (const el of scroller) {
      el.scrollHeight = 1600;
      el.scrollTop = 1190;
      el.dispatchEvent(new EventStub("scroll"));
    }
    await advance(300);
    check(fetchesOf("/voice/history").length === 2, "no ask past the last page: " + JSON.stringify(world.fetches));
  },

  // R10: /voice/now is polled about every 1.5 s, and only while Send or Talk is open.
  async now_is_polled_only_while_send_or_talk_is_open() {
    await advance(5000);
    check(fetchesOf("/voice/now").length === 0, "no poll while the panel is closed");
    await openFeature("talk");
    let before = fetchesOf("/voice/now").length;
    await advance(6000);
    const inTalk = fetchesOf("/voice/now").length - before;
    check(inTalk >= 3 && inTalk <= 6, "about every 1.5 s while Talk is open (" + inTalk + " polls in 6 s)");
    await clickOn($('[data-voice-show="history"]'));
    before = fetchesOf("/voice/now").length;
    await advance(6000);
    check(fetchesOf("/voice/now").length === before, "no poll while History is open");
    await clickOn($('[data-voice-show="send"]'));
    before = fetchesOf("/voice/now").length;
    await advance(6000);
    check(fetchesOf("/voice/now").length - before >= 3, "polls again while Send is open");
    await clickOn($("[data-voice-close]"));
    before = fetchesOf("/voice/now").length;
    await advance(6000);
    check(fetchesOf("/voice/now").length === before, "no poll once the panel is closed");
  },

  // R10: Talk shows the open conversation: "thinking..." while a reply is due, then the reply.
  async talk_shows_thinking_then_the_reply() {
    world.now = {
      listening: true,
      thinking: true,
      conversation: { id: "2026-11-29/1405", lines: [{ at: "14:05:00", who: "user", text: "List my tasks." }] },
      log: null,
    };
    await openFeature("talk");
    await advance(2000);
    let text = textOf(view("talk"));
    check(text.includes("List my tasks."), "the user's line shows: " + text);
    check(/thinking/i.test(text), "a reply is due: thinking shows: " + text);
    world.now = {
      ...world.now,
      thinking: false,
      conversation: {
        id: "2026-11-29/1405",
        lines: [
          { at: "14:05:00", who: "user", text: "List my tasks." },
          { at: "14:05:04", who: "iter", text: "You have three tasks." },
        ],
      },
    };
    await advance(2000);
    text = textOf(view("talk"));
    check(text.includes("You have three tasks."), "the reply shows: " + text);
    check(!/thinking/i.test(text), "no thinking once it answered: " + text);
  },

  // R10: the Talk button starts the loop when it is off and stops it when it runs, as /voice/now
  // says.
  async talk_starts_and_stops_the_loop() {
    await openFeature("talk");
    await advance(2000);
    const toggle = $("[data-voice-listen]");
    await clickOn(toggle);
    check(fetchesOf("/voice/listen/start").length === 1, "a click while off starts it: " + JSON.stringify(world.fetches));
    await advance(2000);
    check(/stop/i.test(toggle.textContent), "while it runs the button says Stop: " + toggle.textContent);
    await clickOn(toggle);
    check(fetchesOf("/voice/listen/stop").length === 1, "a click while on stops it: " + JSON.stringify(world.fetches));
    await advance(2000);
    check(/start/i.test(toggle.textContent), "once stopped the button says Start: " + toggle.textContent);
  },

  // R10: when the loop cannot run (an iter built without `voice`), Talk shows the log's last line.
  async talk_shows_why_the_loop_did_not_start() {
    world.now = { listening: false, thinking: false, conversation: null, log: "error: this iter was built without the voice feature" };
    await openFeature("talk");
    await advance(2000);
    check(textOf(view("talk")).includes("built without the voice feature"), "the log's last line shows: " + textOf(view("talk")));
  },

  // R9: Send posts the text to /voice/send without leaving the page, and empties the field.
  async send_posts_the_text_and_stays() {
    await openFeature("send");
    const field = $('[data-voice-view="send"] textarea');
    field.focus();
    field.value = "Remember the milk.";
    field.dispatchEvent(new EventStub("input", { bubbles: true }));
    const submit = new EventStub("submit", { bubbles: true, cancelable: true });
    $('[data-voice-view="send"]').dispatchEvent(submit);
    await advance(100);
    check(submit.defaultPrevented, "the form was submitted as a navigation");
    const sent = fetchesOf("/voice/send");
    check(sent.length === 1 && sent[0].method === "POST", "one POST to /voice/send: " + JSON.stringify(world.fetches));
    const body = bodyText(sent[0].body);
    check(/text=Remember(\+|%20| )the(\+|%20| )milk\./.test(body), "the text is sent as `text`: " + body);
    check(field.value === "", "the field is emptied: " + JSON.stringify(field.value));
    openOn("send", "Send stays open");
  },

  // R12 (round 2): a press on the button dragged towards a dot is not a native drag of the /voice
  // link: the `dragstart` a browser fires on the link's icon is prevented, so the press goes on and
  // its release picks the nearest dot. Fails today: nothing prevents dragstart, and in Safari and
  // Firefox the pointer is cancelled before the release.
  async a_drag_from_the_button_is_not_a_native_link_drag() {
    const from = centre(button());
    pointer("pointerdown", from.x, from.y);
    world.document.dispatchEvent(new PointerEventStub("mousedown", { clientX: from.x, clientY: from.y }));
    pointer("pointermove", 1205, 768);
    await advance(16);
    const prevented = nativeDrag(button().querySelector("svg"));
    check(prevented, "the dragstart on the button's icon was not prevented: the browser drags the /voice link and the press never reaches its release");
    const link = new EventStub("dragstart", { bubbles: true, cancelable: true });
    button().dispatchEvent(link);
    check(link.defaultPrevented, "the dragstart on the button itself was not prevented");
    pointer("pointermove", 1160, 772);
    await advance(16);
    const up = pointer("pointerup", 1120, 775);
    world.captured = null;
    commonAncestor(button(), up.to).dispatchEvent(new PointerEventStub("click", { bubbles: true, cancelable: true, clientX: 1120, clientY: 775, detail: 1 }));
    await advance(50);
    openOn("history", "pressed on the button, dragged left and released nearest History");
  },

  // R12 (round 2): a press the browser cancels (pointercancel: a native drag or a scroll took the
  // pointer) picks no dot, even when a stray pointerup comes later; the dots stay as the press
  // left them and the next click still works. Passes today (pointercancel forgets the press); it
  // guards the round-2 rework of the press.
  async a_cancelled_press_picks_nothing() {
    const from = centre(button());
    pointer("pointerdown", from.x, from.y);
    pointer("pointermove", 1180, 770);
    await advance(16);
    button().dispatchEvent(new PointerEventStub("pointercancel", { bubbles: true }));
    world.captured = null;
    await advance(50);
    button().dispatchEvent(new PointerEventStub("pointerup", { bubbles: true, cancelable: true, clientX: 1120, clientY: 775 }));
    await advance(50);
    check(!shown(panel()), "a cancelled press opened a feature");
    await clickOn(dot("talk"));
    openOn("talk", "a click on a dot after a cancelled press");
  },

  // R16 (round 2): when the first page of the history does not fill the panel (the list does not
  // overflow, so it cannot be scrolled), the older page is loaded without a scroll, and so on
  // while an older page exists; past the last page nothing more is asked. Fails today: only a
  // scroll asks for the older page, and a list that cannot scroll never does.
  async history_fills_a_panel_that_does_not_overflow() {
    layout(250, 400);
    await openFeature("history");
    await advance(500);
    const asked = fetchesOf("/voice/history");
    check(asked.filter((f) => /before=c1/.test(f.query)).length === 1, "the older page (?before=c1) is asked for once without a scroll: " + JSON.stringify(world.fetches));
    check(asked.length === 2, "nothing asked past the last page: " + JSON.stringify(world.fetches));
    const text = textOf($("[data-voice-list]"));
    const all = ["words e", "words d", "words c", "words b"].map((w) => text.indexOf(w));
    check(all.every((i, k) => i >= 0 && (k === 0 || i > all[k - 1])), "both pages, newest first: " + text);
  },
};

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
  const window = build();
  const context = vm.createContext(window);
  // a deferred script runs while the document is interactive, before DOMContentLoaded
  world.document.readyState = "interactive";
  vm.runInContext(fs.readFileSync(script, "utf8"), context, { filename: script });
  world.document.readyState = "complete";
  world.document.dispatchEvent(new EventStub("DOMContentLoaded", { bubbles: true }));
  await advance(10);
  await scenario();
  console.log("ok");
}

main().catch((e) => {
  console.log("FAILED: " + (e && e.message ? e.message : e));
  if (e && e.stack && !/^Error: /.test(String(e.message))) console.log(e.stack);
  process.exit(1);
});
