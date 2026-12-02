// Runs ui/chat.js under node against the hand-made DOM, events and clock of ../live_js/harness.js,
// with a fake IntersectionObserver and a fake fetch that records every request, and checks one
// scenario of the chat page (R5 of task 358; round 2: R11, R12).
//
//   node harness.js <path of chat.js> <scenario>
//   node harness.js <path of chat.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/chat_js_tests.rs, which skips when node is missing. No packages needed.
//
// Round 2 (R11, R12): the day page is 351's chat page with this branch's days and ticks round it,
// as chat_tests.rs pins it on the server side:
//
//   <main id="main" data-live>
//     <div class="chat">
//       <nav class="chat-days" aria-label="Days"><a href="/chat/2026-11-30" aria-current="page">...
//       <section class="voice-page" data-voice-page>
//         <ol class="voice-list voice-log" data-voice-log>
//           <li class="voice-started chat-session" id="s-0905" data-voice-conversation="...">09:05</li>
//           <li class="voice-bubble user">...</li><li class="voice-bubble iter">...</li>
//           ...
//         </ol>
//         <form class="voice-page-send voice-dock" data-voice-page-send method="post" action="/voice/send">
//           <textarea name="text"></textarea></form>
//       </section>
//       <nav class="chat-index" aria-label="Sessions" data-chat-index>
//         <a href="#s-0905" title="09:05 Plan the morning" aria-label="09:05 Plan the morning"></a>
//         ...
//       </nav>
//     </div>
//   </main>
//   <div id="voice" data-page="voice">... the AI button (voice.js's, not loaded here)</div>
//
// The anchors of the sessions (`.chat-session`, here the log's headings as 351's voice_log writes
// them; the server may also wrap a session's bubbles in its anchor) are what chat.js watches. The
// tick of the session in view says `aria-current` (the CSS makes it bold). chat.js keeps only
// that: the band is voice.js's to send, and voice.js's page goes on live; chat.js sends nothing and
// polls nothing (R12). Version 1 of the page has 09:05 and 14:30, version 2 adds 15:00 (a live
// swap). The stub does no layout: a scenario puts the session in view at the top (`_rect`) and
// tells the observers.
//
// Task 371: the markup is the server's as voice.rs and chat.rs write it (a heading's <time> says
// HH:MM, a bubble is its text then a .voice-meta with who and when, a tick has an aria-label and
// no title; the day's section is .chat-day with its h1). Version 0 is a day with no sessions: the
// section has the empty state (`div.empty`) and there is no `nav.chat-index`. `voiceDraws` plays
// voice.js's day-page render of the open conversation (its heading and bubbles in the log, built
// as voice.js builds them), then tells the page with `iter:voice-drawn` on document.
"use strict";
const fs = require("fs");
const vm = require("vm");
const live = require("../live_js/harness.js");
const { advance, EventStub, CustomEventStub, Listening, DocumentStub, h, world, check, describe } = live;

// ---- the page --------------------------------------------------------------------------------------

const SESSIONS = {
  1: [
    { id: "s-0905", time: "09:05", lines: [["user", "Plan the morning"], ["iter", "Three tasks wait"]] },
    { id: "s-1430", time: "14:30", lines: [["user", "What is left"]] },
  ],
  2: [
    { id: "s-0905", time: "09:05", lines: [["user", "Plan the morning"], ["iter", "Three tasks wait"]] },
    { id: "s-1430", time: "14:30", lines: [["user", "What is left"], ["iter", "Only the docs"]] },
    { id: "s-1500", time: "15:00", lines: [["user", "One more thing"], ["iter", "Noted"]] },
  ],
  // task 371: a day with no sessions yet
  0: [],
};

const EMPTY = "No conversations on this day yet. Type below, or press the AI button, to start one.";

// A line as a bubble, as voice.rs's voice_bubble and voice.js's bubble write it: the text first,
// then who said it (for screen readers) and when.
function bubble(doc, who, text, at) {
  const e = (...a) => h(doc, ...a);
  return e(
    "li.voice-bubble." + who,
    null,
    text,
    e("span.voice-meta", null, e("span.sr", null, ", " + (who === "iter" ? "iter" : "you") + " at "), e("time", null, at))
  );
}

// The chat inside <main> at `version`.
function chat(doc, version) {
  const e = (...a) => h(doc, ...a);
  const sessions = SESSIONS[version];
  // chat.rs's tick_label: the time and the first user line (else the first line)
  const label = (s) => {
    const first = s.lines.find(([who]) => who === "user") || s.lines[0];
    return first ? s.time + " " + first[1] : s.time;
  };
  return e(
    "div.chat",
    null,
    e("nav.chat-days", { "aria-label": "Days" }, e("a", { href: "/chat/2026-11-30", "aria-current": "page" }, "Today " + sessions.length)),
    e(
      "section.voice-page.chat-day",
      { "data-voice-page": "" },
      e("h1.chat-title", null, "Today"),
      ...(sessions.length ? [] : [e("div.empty", null, e("svg.i", { "aria-hidden": "true" }), e("p", null, EMPTY))]),
      e(
        "ol.voice-list.voice-log",
        { "data-voice-log": "", "aria-label": "Conversations" },
        ...sessions.flatMap((s) => [
          e(
            "li.voice-started.chat-session",
            { id: s.id, "data-voice-conversation": "2026-11-30/" + s.id.slice(2) },
            e("time", { datetime: "2026-11-30T" + s.time }, s.time)
          ),
          ...s.lines.map(([who, text]) => bubble(doc, who, text, s.time)),
        ])
      ),
      e(
        "form.voice-page-send.voice-dock",
        { "data-voice-page-send": "", method: "post", action: "/voice/send" },
        e("textarea", { name: "text" })
      )
    ),
    ...(sessions.length
      ? [e("nav.chat-index", { "aria-label": "Sessions", "data-chat-index": "" }, ...sessions.map((s) => e("a", { href: "#" + s.id, "aria-label": label(s) })))]
      : [])
  );
}

function page(doc, version) {
  const e = (...a) => h(doc, ...a);
  const html = e(
    "html",
    null,
    e("head", null, e("title", null, "Today - iter")),
    e(
      "body",
      null,
      e("header.bar", null, e("a#home", { href: "/" }, "iter")),
      e("main#main", { "data-live": "", tabindex: "-1" }, chat(doc, version)),
      e("div#voice.voice", { "data-activity": "idle", "data-page": "voice" }, e("a#voice-button.voice-button", { href: "/", "aria-label": "AI" })),
      e("div#toasts.toasts", { "aria-live": "polite" })
    )
  );
  doc.appendChild(html);
  return doc;
}

// ---- the world -------------------------------------------------------------------------------------

// The siblings a script walks the log with (task 371: a session's lines are the bubbles after its
// heading, up to the next heading), as a browser's nodes have them.
function sibling(n, step, elementsOnly) {
  const p = n.parentNode;
  if (!p) return null;
  for (let i = p.childNodes.indexOf(n) + step; i >= 0 && i < p.childNodes.length; i += step) {
    if (!elementsOnly || p.childNodes[i].nodeType === 1) return p.childNodes[i];
  }
  return null;
}
for (const [name, step, elementsOnly] of [
  ["nextSibling", 1, false],
  ["previousSibling", -1, false],
  ["nextElementSibling", 1, true],
  ["previousElementSibling", -1, true],
]) {
  Object.defineProperty(live.NodeStub.prototype, name, {
    get() {
      return sibling(this, step, elementsOnly);
    },
    configurable: true,
  });
}
Object.defineProperty(live.NodeStub.prototype, "lastChild", {
  get() {
    return this.childNodes[this.childNodes.length - 1] || null;
  },
  configurable: true,
});
Object.defineProperty(live.NodeStub.prototype, "lastElementChild", {
  get() {
    const c = this.children;
    return c[c.length - 1] || null;
  },
  configurable: true,
});
Object.defineProperty(live.NodeStub.prototype, "nodeValue", {
  get() {
    return this.nodeType === 3 ? this.data : null;
  },
  configurable: true,
});

function build(version) {
  const document = new DocumentStub();
  page(document, version || "1");
  const window = new Listening();
  world.window = window;
  world.document = document;
  world.location = {
    href: "http://127.0.0.1:3000/",
    origin: "http://127.0.0.1:3000",
    pathname: "/",
    hash: "",
    assign() {
      world.left = true;
    },
    reload() {
      world.reloaded = true;
    },
  };
  world.server = { version: "1" };
  world.fetches = [];
  world.toasts = [];
  world.observers = [];
  world.swaps = 0;
  world.left = false;
  world.reloaded = false;
  world.now = { listening: false, thinking: false, conversation: null, log: null };
  document.addEventListener("iter:live", () => world.swaps++);

  class IntersectionObserverStub {
    constructor(callback, options) {
      this.callback = callback;
      this.options = options || {};
      this.targets = [];
      this.on = true;
      world.observers.push(this);
    }
    observe(el) {
      // as a browser: observing a target twice is once
      if (!this.targets.includes(el)) this.targets.push(el);
    }
    unobserve(el) {
      this.targets = this.targets.filter((t) => t !== el);
    }
    disconnect() {
      this.targets = [];
      this.on = false;
    }
    takeRecords() {
      return [];
    }
  }

  class DOMParserStub {
    parseFromString(text) {
      const m = /^page:(.*)$/.exec(text);
      if (!m) throw new Error("the stub server only serves pages: " + text);
      return page(new DocumentStub(), m[1]);
    }
  }

  function answer(status, body, type) {
    const text = typeof body === "string" ? body : JSON.stringify(body);
    return Promise.resolve({
      ok: status >= 200 && status < 300,
      status,
      redirected: false,
      url: world.location.href,
      headers: { get: (n) => (/content-type/i.test(n) ? type : null) },
      json: () => Promise.resolve(JSON.parse(text)),
      text: () => Promise.resolve(text),
    });
  }

  function fetch(input, init) {
    const url = new URL(String(input && input.url ? input.url : input), world.location.href);
    const method = ((init && init.method) || (input && input.method) || "GET").toUpperCase();
    world.fetches.push({ path: url.pathname, query: url.search, method, body: init && init.body });
    if (method === "GET" && url.pathname === "/voice/now") return answer(200, world.now, "application/json");
    if (method === "POST" && url.pathname === "/voice/send") {
      // the server asks the agent in the background: a reply is due from now on
      world.now = { ...world.now, thinking: true };
      return answer(200, { ok: true }, "application/json");
    }
    if (method === "GET" && url.pathname === world.location.pathname) {
      return answer(200, "page:" + world.server.version, "text/html; charset=utf-8");
    }
    return answer(404, "not found", "text/plain");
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
    history: { replaceState() {}, pushState() {} },
    navigator: { userAgent: "node" },
    fetch,
    URL,
    URLSearchParams,
    FormData: FormDataStub,
    DOMParser: DOMParserStub,
    IntersectionObserver: IntersectionObserverStub,
    Event: EventStub,
    CustomEvent: CustomEventStub,
    KeyboardEvent: EventStub,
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
const $$ = (sel) => world.document.querySelectorAll(sel);
const sections = () => $$("#main .chat-session");
const ticks = () => $$("#main [data-chat-index] a");
const tick = (id) => $('#main [data-chat-index] a[href="#' + id + '"]');
const band = () => $("#main form[data-voice-page-send]");

function current(a) {
  return !!a && a.hasAttribute("aria-current") && a.getAttribute("aria-current") !== "false";
}

function currentTicks() {
  return ticks()
    .filter(current)
    .map((a) => a.getAttribute("href"));
}

// The observers still on that watch `el`.
function watching(el) {
  return world.observers.filter((o) => o.on && o.targets.includes(el));
}

// Scrolls so that `id` is the session in view: it sits at the top of the window, the others far
// above or below it; every observer watching a session is told which ones entered or left.
async function inView(id) {
  const all = sections();
  const at = all.findIndex((s) => s.id === id);
  check(at >= 0, "no section " + id);
  all.forEach((s, i) => {
    s._rect = { left: 200, top: i === at ? 80 : (i - at) * 2000, width: 800, height: 600 };
  });
  for (const o of world.observers.filter((o) => o.on)) {
    const entries = o.targets
      .filter((t) => all.includes(t))
      .map((t) => {
        const yes = t.id === id;
        return {
          target: t,
          isIntersecting: yes,
          intersectionRatio: yes ? 1 : 0,
          boundingClientRect: t.getBoundingClientRect(),
          intersectionRect: yes ? t.getBoundingClientRect() : { top: 0, left: 0, width: 0, height: 0, right: 0, bottom: 0 },
          rootBounds: { top: 0, left: 0, width: 1280, height: 800, right: 1280, bottom: 800 },
          time: live.clock.now,
        };
      });
    if (entries.length) o.callback(entries, o);
  }
  await advance(100);
}

// live.js's swap: <main> gets the children of the page at `version`, then iter:live.
async function liveSwap(version) {
  const fresh = page(new DocumentStub(), version);
  const main = $("#main");
  main.replaceChildren(...fresh.getElementById("main").childNodes.slice().map((n) => world.document.importNode(n, true)));
  world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
  await advance(50);
}

// Task 371: voice.js's day-page render of the open conversation `c` ({ id: "s-1500", time:
// "15:00", lines: [[who, text], ...] }): a new one gets its heading at the end of the log, as
// voice.js's heading() builds it; an open one has its bubbles after its heading redrawn. Then the
// page is told: `iter:voice-drawn` on document, as voice.js sends it after it drew.
async function voiceDraws(c) {
  const doc = world.document;
  const log = $("#main [data-voice-log]");
  const key = "2026-11-30/" + c.id.slice(2);
  let head = log.querySelector('[data-voice-conversation="' + key + '"]');
  if (head) {
    while (head.nextSibling) log.removeChild(head.nextSibling);
  } else {
    head = doc.createElement("li");
    head.className = "voice-started chat-session";
    head.setAttribute("data-voice-conversation", key);
    head.setAttribute("id", c.id);
    const time = doc.createElement("time");
    time.textContent = c.time;
    head.appendChild(time);
    log.appendChild(head);
  }
  c.lines.forEach(([who, text]) => log.appendChild(bubble(doc, who, text, c.time)));
  doc.dispatchEvent(new CustomEventStub(DRAWN));
  await advance(50);
}

const DRAWN = "iter:voice-drawn";

const hrefs = () => ticks().map((a) => a.getAttribute("href"));
const labelOf = (id) => {
  const a = tick(id);
  return a ? a.getAttribute("aria-label") : null;
};

// R4 (task 371): one IntersectionObserver is on, and it watches each session once.
function watchedOnce(where) {
  const on = world.observers.filter((o) => o.on);
  check(on.length === 1, where + ": " + on.length + " IntersectionObservers are on, not one");
  for (const s of sections()) {
    const n = on[0].targets.filter((t) => t === s).length;
    check(n === 1, where + ": " + s.id + " is watched " + n + " times, not once");
  }
}

function fetchesOf(path, method) {
  return world.fetches.filter((f) => f.path === path && (!method || f.method === method));
}

// Types `words` in a form's field and submits it; returns the submit event.
async function submit(form, words) {
  const field = form.querySelector("textarea");
  field.focus();
  field.value = words;
  field.dispatchEvent(new EventStub("input", { bubbles: true }));
  const ev = new EventStub("submit", { bubbles: true, cancelable: true });
  form.dispatchEvent(ev);
  await advance(100);
  return ev;
}

// ---- scenarios -----------------------------------------------------------------------------------

const scenarios = {
  // R5: the tick of the session in view says aria-current, and only it; it follows the scroll.
  // The ticks stay links to their sections.
  async the_tick_of_the_session_in_view_is_marked() {
    check(
      world.observers.some((o) => o.on && sections().every((s) => o.targets.includes(s))),
      "an IntersectionObserver watches every session: " + world.observers.map((o) => o.targets.map(describe).join(",")).join(" | ")
    );
    await inView("s-0905");
    check(JSON.stringify(currentTicks()) === '["#s-0905"]', "09:05 in view: only its tick is current, not " + JSON.stringify(currentTicks()));
    await inView("s-1430");
    check(JSON.stringify(currentTicks()) === '["#s-1430"]', "14:30 in view: only its tick is current, not " + JSON.stringify(currentTicks()));
    await inView("s-0905");
    check(JSON.stringify(currentTicks()) === '["#s-0905"]', "back to 09:05: only its tick is current, not " + JSON.stringify(currentTicks()));
    check(
      ticks().every((a) => /^#s-/.test(a.getAttribute("href") || "")),
      "the ticks are still links to their sections: " + ticks().map((a) => a.getAttribute("href")).join(",")
    );
  },

  // R5: after a live swap (the sessions and ticks are new elements) iter:live arms the fresh
  // ones: each fresh session is watched by exactly one observer, also after a second iter:live
  // with nothing swapped, and the fresh ticks follow the scroll.
  async the_ticks_follow_a_live_swap_without_double_binding() {
    await inView("s-0905");
    await liveSwap("2");
    world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
    await advance(50);
    check(sections().length === 3, "the fresh page has three sessions");
    for (const s of sections()) {
      const n = watching(s).length;
      check(n === 1, "the fresh " + s.id + " is watched by one observer, not " + n);
    }
    await inView("s-1500");
    check(JSON.stringify(currentTicks()) === '["#s-1500"]', "the fresh 15:00 in view: only its fresh tick is current, not " + JSON.stringify(currentTicks()));
  },

  // R12 (round 2; replaces round 1's three composer and poll scenarios): one composer and one
  // poll, voice.js's. chat.js asks the server nothing, not even while a reply is due (/voice/now
  // says thinking), refreshes nothing (no iter:live of its own), and leaves the band's submit to
  // voice.js (not prevented, nothing sent). Fails at fe77535: chat.js asks /voice/now at load and
  // every 1.5 s while thinking, and refreshes <main> when the reply lands.
  async chat_js_sends_and_polls_nothing() {
    await advance(10000);
    world.now = { ...world.now, thinking: false };
    world.server.version = "2";
    await advance(5000);
    check(world.fetches.length === 0, "chat.js asked the server: " + JSON.stringify(world.fetches));
    check(world.swaps === 0, "chat.js refreshed the page (iter:live " + world.swaps + " times)");
    const ev = await submit(band(), "Hello.");
    check(!ev.defaultPrevented, "chat.js took the band's submit (it is voice.js's)");
    check(world.fetches.length === 0, "chat.js sent the band: " + JSON.stringify(world.fetches));
    check(sections().length === 2, "the page is as it was");
  },

  // ---- task 371: a session started while the newest day is open --------------------------------

  // R1, R4: a conversation voice.js draws on the open newest day gets its tick at once, after the
  // others (log order), a link to its heading; the server's ticks keep their labels; one
  // observer watches every session once, the new one too, and its tick is marked in view.
  // voice.js draws on every poll that changed: more draws add no tick. Fails today: chat.js hears
  // only iter:live, so no tick appears.
  async a_session_drawn_by_voice_gets_its_tick() {
    const before = ticks().map((a) => [a.getAttribute("href"), a.getAttribute("aria-label")]);
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [["user", "One more thing"]] });
    check(
      JSON.stringify(hrefs()) === JSON.stringify(["#s-0905", "#s-1430", "#s-1500"]),
      "after voice.js drew 15:00 the ticks are " + JSON.stringify(hrefs()) + ", not 09:05, 14:30, 15:00"
    );
    for (const [href, label] of before) {
      const now = labelOf(href.slice(1));
      check(now === label, "the server's tick " + href + " now says " + JSON.stringify(now) + ", not " + JSON.stringify(label));
    }
    watchedOnce("after the draw");
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [["user", "One more thing"], ["iter", "Noted"]] });
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [["user", "One more thing"], ["iter", "Noted"], ["user", "Thanks"]] });
    check(
      JSON.stringify(hrefs()) === JSON.stringify(["#s-0905", "#s-1430", "#s-1500"]),
      "after three draws of 15:00 the ticks are " + JSON.stringify(hrefs())
    );
    watchedOnce("after three draws");
    await inView("s-1500");
    check(JSON.stringify(currentTicks()) === '["#s-1500"]', "15:00 in view: only its new tick is current, not " + JSON.stringify(currentTicks()));
    await inView("s-0905");
    check(JSON.stringify(currentTicks()) === '["#s-0905"]', "back to 09:05: only its tick is current, not " + JSON.stringify(currentTicks()));
  },

  // R2: the new tick's aria-label is chat.rs's tick_label: the heading's time alone until a line
  // comes, then the time and the first user line, else the first line (the bubble's text, not
  // its "you at" meta), cut at 80 characters with "…"; it follows the lines as they arrive, and a
  // session's lines end at the next heading. Fails today: no tick.
  async a_drawn_tick_says_the_time_and_the_first_user_words() {
    const says = (id, want, when) =>
      check(labelOf(id) === want, when + ": the tick of " + id + " says " + JSON.stringify(labelOf(id)) + ", not " + JSON.stringify(want));
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [] });
    says("s-1500", "15:00", "the heading alone");
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [["iter", "Hello"]] });
    says("s-1500", "15:00 Hello", "only iter's line");
    await voiceDraws({ id: "s-1500", time: "15:00", lines: [["iter", "Hello"], ["user", "Plan the evening"]] });
    says("s-1500", "15:00 Plan the evening", "a user line after iter's");
    await voiceDraws({ id: "s-1530", time: "15:30", lines: [] });
    says("s-1530", "15:30", "a second new session, its heading alone");
    const long = "Tell me everything that is left on the board before the release, one by one please";
    check(long.length > 80, "the harness: the long line is " + long.length + " characters");
    await voiceDraws({ id: "s-1600", time: "16:00", lines: [["user", long]] });
    says("s-1600", "16:00 " + long.slice(0, 80) + "…", "a line over 80 characters");
    says("s-1530", "15:30", "the next session's line (a session's lines end at the next heading)");
    says("s-1500", "15:00 Plan the evening", "after later sessions");
  },

  // R3, R4: on a day with no sessions the server writes no index and an empty state; the first
  // session voice.js draws gets a nav.chat-index[aria-label="Sessions"][data-chat-index] inside
  // .chat with its tick, the empty state goes, the session is watched and its tick marked in
  // view; a second draw makes no second index. Fails today: nothing makes the index.
  async an_empty_day_gets_its_index_with_the_first_session() {
    check(
      !$("#main [data-chat-index]") && /No conversations on this day yet/.test($("#main").textContent),
      "the harness: the empty day has an index or no empty state"
    );
    await voiceDraws({ id: "s-0900", time: "09:00", lines: [["user", "Good morning"]] });
    const navs = $$("#main nav.chat-index");
    check(navs.length === 1, "after the first session the page has " + navs.length + " nav.chat-index, not one");
    const nav = navs[0];
    check(nav.parentElement === $("#main .chat"), "the new index is not a child of .chat (grid-area index): it is in " + describe(nav.parentElement));
    check(nav.getAttribute("aria-label") === "Sessions", "the new index's aria-label is " + JSON.stringify(nav.getAttribute("aria-label")) + ", not Sessions");
    check(nav.hasAttribute("data-chat-index"), "the new index has no data-chat-index");
    check(JSON.stringify(hrefs()) === '["#s-0900"]', "the new index's ticks are " + JSON.stringify(hrefs()) + ", not 09:00's");
    check(labelOf("s-0900") === "09:00 Good morning", "the tick says " + JSON.stringify(labelOf("s-0900")));
    check(!$("#main .chat-day .empty") && !/No conversations on this day yet/.test($("#main").textContent), "the empty state is still on the page");
    watchedOnce("the first session of the day");
    await voiceDraws({ id: "s-0900", time: "09:00", lines: [["user", "Good morning"], ["iter", "Morning"]] });
    const n = $$("#main nav.chat-index").length;
    check(n === 1 && JSON.stringify(hrefs()) === '["#s-0900"]', "a second draw: " + n + " indexes, ticks " + JSON.stringify(hrefs()));
    watchedOnce("after a second draw");
    await inView("s-0900");
    check(JSON.stringify(currentTicks()) === '["#s-0900"]', "09:00 in view: its tick is not current: " + JSON.stringify(currentTicks()));
  },
};

// The page a scenario starts on, when it is not version 1.
const STARTS = { an_empty_day_gets_its_index_with_the_first_session: "0" };

async function main() {
  const [script, name] = process.argv.slice(2);
  if (name === "--list") {
    console.log(Object.keys(scenarios).join("\n"));
    return;
  }
  const scenario = scenarios[name];
  if (!script || !scenario) {
    console.error("usage: node harness.js <chat.js> <scenario>; scenarios: " + Object.keys(scenarios).join(", "));
    process.exit(2);
  }
  const window = build(STARTS[name]);
  if (name === "chat_js_sends_and_polls_nothing") {
    // a reply is due when the page loads: round 1's chat.js polled for it
    world.now = { listening: false, thinking: true, conversation: { id: "2026-11-30/1430", lines: [{ at: "14:30:00", who: "user", text: "What is left" }] }, log: null };
  }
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
