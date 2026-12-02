// Runs ui/toast.js under node against the hand-made DOM, events and clock of ../live_js/harness.js,
// with a cookie jar on the document, and checks one scenario of the toasts (task 333, R2-R4).
//
//   node harness.js <path of toast.js> <scenario>
//   node harness.js <path of toast.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/toast_js_tests.rs, which skips when node is missing. No packages needed.
//
// The page is the frame as ui/toast.rs renders it after task 333: the region is always there and
// says whether the toasts are on.
//
//   <main id="main" data-live>...</main>
//   <div class="toasts" id="toasts" aria-live="polite" data-seconds="5" data-enabled="true|false"
//        [data-say="<a success the server hands over, e.g. Moved p/t to Plan>"]></div>
//
// "Shown" is a `.toast` element a sighted user sees: not inside a `.sr` node (base.css's visually
// hidden class). "Said" is the text inside a `.sr` node that is in a live region (itself or an
// ancestor has aria-live), so a screen reader reads it out without anything shown.
"use strict";
const fs = require("fs");
const vm = require("vm");
const live = require("../live_js/harness.js");
const { advance, EventStub, CustomEventStub, Listening, DocumentStub, h, world, check, describe } = live;

const COOKIE = "iter_flash";

// ---- the page --------------------------------------------------------------------------------------

function page(doc, region) {
  const e = (...a) => h(doc, ...a);
  const attrs = { "aria-live": "polite", "data-seconds": "5", "data-enabled": region.enabled ? "true" : "false" };
  if (region.say) attrs["data-say"] = region.say;
  const html = e(
    "html",
    null,
    e("head", null, e("title", null, "Matrix - iter")),
    e(
      "body",
      null,
      e("header.bar", null, e("a#home", { href: "/" }, "iter")),
      e("main#main", { "data-live": "", tabindex: "-1" }, e("h1", null, "Matrix")),
      e("div#toasts.toasts", attrs)
    )
  );
  doc.appendChild(html);
  return doc;
}

// ---- the world -------------------------------------------------------------------------------------

// A cookie jar as `document.cookie` behaves: reading gives `name=value` pairs joined by "; ",
// writing sets one, and `Max-Age=0` deletes it.
function cookies(document, jar) {
  Object.defineProperty(document, "cookie", {
    get: () => [...jar.entries()].map(([k, v]) => k + "=" + v).join("; "),
    set: (text) => {
      const [pair, ...attributes] = String(text).split(";").map((s) => s.trim());
      const at = pair.indexOf("=");
      const name = pair.slice(0, at);
      const value = pair.slice(at + 1);
      if (attributes.some((a) => /^max-age=0$/i.test(a))) jar.delete(name);
      else jar.set(name, value);
    },
  });
}

function build(region, flash) {
  const document = new DocumentStub();
  page(document, region);
  world.jar = new Map();
  if (flash) world.jar.set(COOKIE, encodeURIComponent(flash));
  cookies(document, world.jar);
  const window = new Listening();
  world.window = window;
  world.document = document;
  world.location = {
    href: "http://127.0.0.1:3000/board/1/matrix",
    origin: "http://127.0.0.1:3000",
    pathname: "/board/1/matrix",
    hash: "",
    assign() {},
    reload() {},
  };
  Object.assign(window, {
    window,
    self: window,
    document,
    location: world.location,
    history: { replaceState() {}, pushState() {} },
    navigator: { userAgent: "node" },
    URL,
    URLSearchParams,
    Event: EventStub,
    CustomEvent: CustomEventStub,
    KeyboardEvent: EventStub,
    FocusEvent: EventStub,
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }),
    getComputedStyle: () => ({ getPropertyValue: () => "" }),
    setTimeout: (fn, ms) => live.setTimer(fn, ms, false),
    setInterval: (fn, ms) => live.setTimer(fn, ms, true),
    clearTimeout: live.clearTimer,
    clearInterval: live.clearTimer,
    requestAnimationFrame: (fn) => live.setTimer(() => fn(live.clock.now), 16, false),
    cancelAnimationFrame: live.clearTimer,
    queueMicrotask,
    console,
  });
  window.top = window;
  window.parent = window;
  return window;
}

// ---- reading it ------------------------------------------------------------------------------------

const $ = (sel) => world.document.querySelector(sel);
const region = () => $("#toasts");

function within(el, test) {
  for (let x = el; x && x.nodeType === 1; x = x.parentNode) if (test(x)) return x;
  return null;
}
const hiddenFromSight = (el) => !!within(el, (x) => x.classList.contains("sr") || x.hidden);
const inLiveRegion = (el) => !!within(el, (x) => x.hasAttribute("aria-live") || x.getAttribute("role") === "alert" || x.getAttribute("role") === "status");

// The toasts a sighted user sees: [{kind, text, alert}].
function shown() {
  return world.document
    .querySelectorAll(".toast")
    .filter((t) => !hiddenFromSight(t))
    .map((t) => ({
      kind: t.classList.contains("error") ? "error" : t.classList.contains("ok") ? "ok" : "?",
      text: (t.querySelector(".toast-text") || t).textContent,
      alert: t.getAttribute("role") === "alert",
    }));
}

// The text a screen reader is told without it being shown: in `.sr` nodes inside a live region.
function said() {
  return world.document
    .querySelectorAll(".sr")
    .filter((n) => inLiveRegion(n) && region().contains(n))
    .map((n) => n.textContent)
    .join(" ");
}

function page_() {
  return describe(region());
}

// ---- scenarios -----------------------------------------------------------------------------------

const MOVED = "Moved app/Placed task #7 to Important, urgent";

const scenarios = {
  // Guard (R4): with the toasts on, iterToast("ok", ...) is a blue toast in the region.
  on: {
    region: { enabled: true },
    async on_an_ok_toast_is_shown() {
      window_().iterToast("ok", "Settings saved.");
      const s = shown();
      check(s.length === 1 && s[0].kind === "ok" && s[0].text === "Settings saved.", "one blue toast, not " + JSON.stringify(s));
    },
  },

  // R2/R4: with the toasts off, an error is still a red toast, announced as an alert. Today the
  // region is not rendered when off; the script itself would show it (a guard of the script side).
  off_error: {
    region: { enabled: false },
    async off_an_error_toast_is_still_shown() {
      window_().iterToast("error", "The task could not be moved (error 400). Nothing changed.");
      const s = shown();
      check(
        s.length === 1 && s[0].kind === "error" && s[0].alert && /could not be moved/.test(s[0].text),
        "one red alert toast, not " + JSON.stringify(s)
      );
    },
  },

  // R3/R4: with the toasts off, an ok toast is not shown, but its text goes into a visually
  // hidden (.sr) node of a live region, so a screen reader still reads it. Fails today: toast.js
  // knows no data-enabled and shows a blue toast.
  off_ok: {
    region: { enabled: false },
    async off_an_ok_toast_is_said_not_shown() {
      window_().iterToast("ok", "Settings saved.");
      check(shown().length === 0, "no toast is shown when off: " + JSON.stringify(shown()) + " in " + page_());
      check(said().includes("Settings saved."), "the success is said to a screen reader (a .sr node in a live region): " + page_());
    },
  },

  // R4: an `ok:` flash cookie with the toasts off is said, not shown, after load (a live region
  // reads a change, not what was there on load), and the cookie is gone. Fails today.
  off_flash_ok: {
    region: { enabled: false },
    flash: "ok:Settings saved.",
    async off_a_flash_ok_cookie_is_said_not_shown() {
      check(!said().includes("Settings saved."), "said only after load, so the live region reads it: " + page_());
      await advance(1000);
      check(shown().length === 0, "no toast is shown when off: " + JSON.stringify(shown()));
      check(said().includes("Settings saved."), "the flash is said to a screen reader: " + page_());
      check(!world.jar.has(COOKIE), "the flash cookie is deleted");
    },
  },

  // R2/R4: an `error:` flash cookie with the toasts off is a red toast. Guard of the script side.
  off_flash_error: {
    region: { enabled: false },
    flash: "error:Editor cannot be empty.",
    async off_a_flash_error_cookie_is_shown() {
      await advance(1000);
      const s = shown();
      check(s.length === 1 && s[0].kind === "error" && s[0].text === "Editor cannot be empty.", "one red toast, not " + JSON.stringify(s));
      check(!world.jar.has(COOKIE), "the flash cookie is deleted");
    },
  },

  // R1/R3: a success the server hands over in the page (data-say, e.g. a board move's "Moved X
  // to Y") becomes one blue toast after load, not at load. Fails today: toast.js reads no data-say.
  say: {
    region: { enabled: true, say: MOVED },
    async the_server_given_message_is_a_toast_after_load() {
      await advance(1000);
      const s = shown();
      check(s.length === 1 && s[0].kind === "ok" && s[0].text === MOVED, "one blue toast with the move, not " + JSON.stringify(s) + " in " + page_());
    },
  },

  // R3/R4: with the toasts off, the server-given success is said, not shown. Fails today.
  off_say: {
    region: { enabled: false, say: MOVED },
    async off_the_server_given_message_is_said_not_shown() {
      await advance(1000);
      check(shown().length === 0, "no toast is shown when off: " + JSON.stringify(shown()));
      check(said().includes(MOVED), "the move is said to a screen reader: " + page_());
    },
  },
};

function window_() {
  return world.window;
}

// name -> {setup, run}
const flat = {};
for (const group of Object.values(scenarios)) {
  for (const [name, run] of Object.entries(group)) {
    if (typeof run === "function") flat[name] = { region: group.region, flash: group.flash, run };
  }
}

async function main() {
  const [script, name] = process.argv.slice(2);
  if (name === "--list") {
    console.log(Object.keys(flat).join("\n"));
    return;
  }
  const scenario = flat[name];
  if (!script || !scenario) {
    console.error("usage: node harness.js <toast.js> <scenario>; scenarios: " + Object.keys(flat).join(", "));
    process.exit(2);
  }
  const window = build(scenario.region, scenario.flash);
  const context = vm.createContext(window);
  // a deferred script runs while the document is interactive, before DOMContentLoaded
  world.document.readyState = "interactive";
  vm.runInContext(fs.readFileSync(script, "utf8"), context, { filename: script });
  world.document.readyState = "complete";
  world.document.dispatchEvent(new EventStub("DOMContentLoaded", { bubbles: true }));
  window.dispatchEvent(new EventStub("load"));
  check(typeof window.iterToast === "function", "toast.js defines window.iterToast");
  await scenario.run();
  console.log("ok");
}

main().catch((e) => {
  console.log("FAILED: " + (e && e.message ? e.message : e));
  if (e && e.stack && !/^Error: /.test(String(e.message))) console.log(e.stack);
  process.exit(1);
});
