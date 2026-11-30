// Runs ui/chat.js under node against the hand-made DOM, events and clock of ../live_js/harness.js,
// with a fake IntersectionObserver, a fake DOMParser and a fake fetch standing in for the voice
// routes and the page, and checks one scenario of the chat page (R5, R6 of task 358).
//
//   node harness.js <path of chat.js> <scenario>
//   node harness.js <path of chat.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/chat_js_tests.rs, which skips when node is missing. No packages needed.
//
// The page is the chat (pages/chat, ui/chat.rs) as the plan fixes it, and as chat_tests.rs pins
// it on the server side:
//
//   <main id="main" data-live>
//     <div class="chat">
//       <nav class="chat-days" aria-label="Days"><a href="/chat/2026-11-30" aria-current="true">...
//       <div class="chat-day">
//         <section id="s-0905" class="chat-session"><h2>09:05</h2>
//           <p class="bubble user">...</p><p class="bubble iter">...</p></section>
//         ...
//       </div>
//       <nav class="chat-index" aria-label="Sessions" data-chat-index>
//         <a href="#s-0905" title="09:05 Plan the morning" aria-label="09:05 Plan the morning"></a>
//         ...
//       </nav>
//       <form class="chat-composer" data-chat-composer method="post" action="/voice/send">
//         <textarea name="text"></textarea><button type="submit">Send</button></form>
//     </div>
//   </main>
//   <div id="voice">... <form data-voice-view="send" method="post" action="/voice/send"> ...</div>
//
// The tick of the session in view says `aria-current` (the CSS makes it bold). The page is the
// same at every version but for its sessions: version 1 has 09:05 and 14:30 (a reply due),
// version 2 has the reply at 14:30 and a new session at 15:00. The "server" answers a fetch of
// the page with the version it is at, and the DOMParser builds that page again. The stub does no
// layout: a scenario puts the session in view at the top (`_rect`) and tells the observers.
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
};

// The chat inside <main> at `version`.
function chat(doc, version) {
  const e = (...a) => h(doc, ...a);
  const sessions = SESSIONS[version];
  const label = (s) => s.time + " " + s.lines[0][1];
  return e(
    "div.chat",
    null,
    e("nav.chat-days", { "aria-label": "Days" }, e("a", { href: "/chat/2026-11-30", "aria-current": "true" }, "Today " + sessions.length)),
    e(
      "div.chat-day",
      null,
      ...sessions.map((s) =>
        e("section.chat-session", { id: s.id }, e("h2", null, s.time), ...s.lines.map(([who, text]) => e("p.bubble." + who, null, text)))
      )
    ),
    e(
      "nav.chat-index",
      { "aria-label": "Sessions", "data-chat-index": "" },
      ...sessions.map((s) => e("a", { href: "#" + s.id, title: label(s), "aria-label": label(s) }))
    ),
    e(
      "form.chat-composer",
      { "data-chat-composer": "", method: "post", action: "/voice/send" },
      e("textarea", { name: "text" }),
      e("button", { type: "submit" }, "Send")
    )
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
      e(
        "div#voice.voice",
        null,
        e(
          "form#voice-send",
          { "data-voice-view": "send", method: "post", action: "/voice/send" },
          e("textarea", { name: "text" }),
          e("button", { type: "submit" }, "Send")
        )
      ),
      e("div#toasts.toasts", { "aria-live": "polite" })
    )
  );
  doc.appendChild(html);
  return doc;
}

// ---- the world -------------------------------------------------------------------------------------

function build() {
  const document = new DocumentStub();
  page(document, "1");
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
const sections = () => $$("#main section.chat-session");
const ticks = () => $$("#main [data-chat-index] a");
const tick = (id) => $('#main [data-chat-index] a[href="#' + id + '"]');
const composer = () => $("#main [data-chat-composer]");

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

function fetchesOf(path, method) {
  return world.fetches.filter((f) => f.path === path && (!method || f.method === method));
}

function bodyText(body) {
  if (body == null) return "";
  if (typeof body.get === "function") return "text=" + body.get("text");
  return String(body);
}

function mainText() {
  return $("#main").textContent.replace(/\s+/g, " ");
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

// The page caught up with the reply: <main> shows version 2 without leaving or reloading the page,
// and iter:live told the other scripts.
function caughtUp(why, swapsBefore) {
  const text = mainText();
  check(text.includes("Only the docs"), why + ": the reply shows in the page: " + text);
  check(text.includes("One more thing"), why + ": the page is the fresh one (the new session shows): " + text);
  check(!world.reloaded && !world.left, why + ": the page was refreshed in place, not reloaded");
  check(world.swaps > swapsBefore, why + ": iter:live was sent after the refresh, so the other scripts arm again");
  check(ticks().length === 3, why + ": the index has the fresh page's ticks (" + ticks().length + ")");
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
  // with nothing swapped, and the fresh ticks follow the scroll. The fresh composer sends once.
  async the_ticks_follow_a_live_swap_without_double_binding() {
    await inView("s-0905");
    await liveSwap("2");
    world.document.dispatchEvent(new CustomEventStub("iter:live", { bubbles: true }));
    await advance(50);
    for (const s of sections()) {
      const n = watching(s).length;
      check(n === 1, "the fresh " + s.id + " is watched by one observer, not " + n);
    }
    await inView("s-1500");
    check(JSON.stringify(currentTicks()) === '["#s-1500"]', "the fresh 15:00 in view: only its fresh tick is current, not " + JSON.stringify(currentTicks()));
    const ev = await submit(composer(), "After the swap.");
    check(ev.defaultPrevented, "the fresh composer is armed: its submit stayed on the page");
    check(fetchesOf("/voice/send", "POST").length === 1, "one POST, not one per arming: " + JSON.stringify(world.fetches));
  },

  // R6: no reply due: /voice/now is asked at most once (at load), the page is not fetched again.
  async nothing_is_polled_while_no_reply_is_due() {
    await advance(10000);
    const polls = fetchesOf("/voice/now").length;
    check(polls <= 1, "no polling while no reply is due (" + polls + " asks in 10 s)");
    check(fetchesOf("/", "GET").length === 0, "the page is not fetched again: " + JSON.stringify(world.fetches));
  },

  // R6: a page loaded while a reply is thinking polls /voice/now about every 1.5 s; when the reply
  // lands it refreshes <main> once, in place, and stops polling.
  async a_page_loaded_while_thinking_polls_until_the_reply_lands() {
    // set before the script runs: see main() below
    await advance(6000);
    const polls = fetchesOf("/voice/now").length;
    check(polls >= 3 && polls <= 6, "about every 1.5 s while thinking (" + polls + " asks in 6 s)");
    check(!mainText().includes("Only the docs"), "nothing to show yet");
    const swaps = world.swaps;
    world.server.version = "2";
    world.now = { ...world.now, thinking: false };
    await advance(2000);
    caughtUp("once the reply landed", swaps);
    check(fetchesOf("/", "GET").length === 1, "the page is fetched once: " + JSON.stringify(world.fetches));
    const after = fetchesOf("/voice/now").length;
    await advance(6000);
    check(fetchesOf("/voice/now").length === after, "no polling once the reply landed");
  },

  // R6: the composer posts its text to /voice/send without leaving the page and empties the
  // field; then, a reply being due, it polls until the reply lands and refreshes <main>. The voice
  // panel's own form (outside <main>) is not chat.js's to send.
  async the_composer_sends_without_leaving_and_waits_for_the_reply() {
    const ev = await submit(composer(), "Remember the milk.");
    check(ev.defaultPrevented, "the composer was submitted as a navigation");
    const sent = fetchesOf("/voice/send", "POST");
    check(sent.length === 1, "one POST to /voice/send: " + JSON.stringify(world.fetches));
    const body = bodyText(sent[0].body);
    check(/text=Remember(\+|%20| )the(\+|%20| )milk\./.test(body), "the text is sent as `text`: " + body);
    check(composer().querySelector("textarea").value === "", "the field is emptied");
    const before = fetchesOf("/voice/now").length;
    await advance(4000);
    check(fetchesOf("/voice/now").length - before >= 2, "a reply is due: /voice/now is polled after the send");
    const swaps = world.swaps;
    world.server.version = "2";
    world.now = { ...world.now, thinking: false };
    await advance(2000);
    caughtUp("once the reply landed", swaps);
    const after = fetchesOf("/voice/now").length;
    await advance(6000);
    check(fetchesOf("/voice/now").length === after, "no polling once the reply landed");

    const panel = await submit($("#voice-send"), "From the panel.");
    check(!panel.defaultPrevented, "chat.js leaves the voice panel's form alone");
    check(fetchesOf("/voice/send", "POST").length === 1, "chat.js sent nothing for the panel's form: " + JSON.stringify(world.fetches));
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
    console.error("usage: node harness.js <chat.js> <scenario>; scenarios: " + Object.keys(scenarios).join(", "));
    process.exit(2);
  }
  const window = build();
  if (name === "a_page_loaded_while_thinking_polls_until_the_reply_lands") {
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
