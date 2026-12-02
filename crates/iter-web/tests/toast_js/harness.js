// Runs ui/toast.js under node in the page, DOM and clock of ../live_js/harness.js (its `build`),
// with a cookie jar on the document, and checks one scenario of the toasts (task 333, R1-R4).
//
//   node harness.js <path of toast.js> <scenario>
//   node harness.js <path of toast.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/toast_js_tests.rs, which skips when node is missing. No packages needed.
//
// The region is the frame's as ui/toast.rs renders it after task 333: always there, saying
// whether the toasts are on, and maybe handing over a success (a board move):
//
//   <div class="toasts" id="toasts" aria-live="polite" data-seconds="5" data-enabled="true|false"
//        [data-say="Moved p/t to Plan"]></div>
//
// "Shown" is a `.toast` element a sighted user sees: not inside a `.sr` node (base.css's visually
// hidden class). "Said" is the text inside a `.sr` node that is in a live region (itself or an
// ancestor has aria-live), so a screen reader reads it out without anything shown.
"use strict";
const fs = require("fs");
const vm = require("vm");
const { advance, world, build, check, describe } = require("../live_js/harness.js");

const COOKIE = "iter_flash";
const MOVED = "Moved app/Placed task #7 to Important, urgent";

// The live page with the region set as `on`, `say` and a flash cookie ask, and a jar behind
// `document.cookie`: reading gives `name=value; ...`, writing sets one, `Max-Age=0` deletes it.
function open({ on, say, flash }) {
  const window = build();
  delete window.iterToast; // live's stand-in: toast.js must define its own
  const region = world.document.getElementById("toasts");
  region.setAttribute("data-seconds", "5");
  region.setAttribute("data-enabled", on ? "true" : "false");
  if (say) region.setAttribute("data-say", say);
  world.jar = new Map(flash ? [[COOKIE, encodeURIComponent(flash)]] : []);
  Object.defineProperty(world.document, "cookie", {
    get: () => [...world.jar].map(([k, v]) => k + "=" + v).join("; "),
    set: (text) => {
      const [pair, ...attributes] = String(text).split(";").map((s) => s.trim());
      const name = pair.slice(0, pair.indexOf("="));
      if (attributes.some((a) => /^max-age=0$/i.test(a))) world.jar.delete(name);
      else world.jar.set(name, pair.slice(name.length + 1));
    },
  });
  return window;
}

const region = () => world.document.getElementById("toasts");
const toast = (kind, text) => world.window.iterToast(kind, text);
const page = () => describe(region());

function within(el, test) {
  for (let x = el; x && x.nodeType === 1; x = x.parentNode) if (test(x)) return true;
  return false;
}
const role = (x) => x.getAttribute("role");
const live = (x) => x.hasAttribute("aria-live") || role(x) === "alert" || role(x) === "status";

// The toasts a sighted user sees: [{kind, text, alert}].
function shown() {
  return world.document
    .querySelectorAll(".toast")
    .filter((t) => !within(t, (x) => x.classList.contains("sr") || x.hidden))
    .map((t) => ({
      kind: t.classList.contains("error") ? "error" : t.classList.contains("ok") ? "ok" : "?",
      text: (t.querySelector(".toast-text") || t).textContent,
      alert: role(t) === "alert",
    }));
}

// The text a screen reader is told without it being shown: in `.sr` nodes inside a live region.
function said() {
  const sr = world.document.querySelectorAll(".sr");
  return sr.filter((n) => within(n, live) && region().contains(n)).map((n) => n.textContent).join(" ");
}

// One toast shown, of `kind`, whose text passes `text`; `alert` when it must be role="alert".
function one(kind, text, alert) {
  const s = shown();
  const ok = s.length === 1 && s[0].kind === kind && text(s[0].text) && (!alert || s[0].alert);
  check(ok, "one " + kind + (alert ? " alert" : "") + " toast, not " + JSON.stringify(s) + " in " + page());
}

function none() {
  check(shown().length === 0, "no toast is shown when off: " + JSON.stringify(shown()) + " in " + page());
}

const is = (want) => (text) => text === want;

// name -> {region and cookie, run}
const scenarios = {
  // Guard (R4): with the toasts on, iterToast("ok", ...) is a blue toast in the region.
  on_an_ok_toast_is_shown: {
    on: true,
    run: async () => (toast("ok", "Settings saved."), one("ok", is("Settings saved."))),
  },
  // R2/R4: with the toasts off, an error is still a red toast, announced as an alert.
  off_an_error_toast_is_still_shown: {
    run: async () => {
      toast("error", "The task could not be moved (error 400). Nothing changed.");
      one("error", (t) => /could not be moved/.test(t), true);
    },
  },
  // R3/R4: with the toasts off, an ok toast is not shown, but its text goes into a visually
  // hidden (.sr) node of a live region, so a screen reader still reads it.
  off_an_ok_toast_is_said_not_shown: {
    run: async () => {
      toast("ok", "Settings saved.");
      none();
      check(said().includes("Settings saved."), "the success is said (a .sr node in a live region): " + page());
    },
  },
  // R4: an `ok:` flash cookie with the toasts off is said, not shown, after load (a live region
  // reads a change, not what was there on load), and the cookie is gone.
  off_a_flash_ok_cookie_is_said_not_shown: {
    flash: "ok:Settings saved.",
    run: async () => {
      check(!said().includes("Settings saved."), "said only after load, so the live region reads it: " + page());
      await advance(1000);
      none();
      check(said().includes("Settings saved."), "the flash is said to a screen reader: " + page());
      check(!world.jar.has(COOKIE), "the flash cookie is deleted");
    },
  },
  // R2/R4: an `error:` flash cookie with the toasts off is a red toast.
  off_a_flash_error_cookie_is_shown: {
    flash: "error:Editor cannot be empty.",
    run: async () => {
      await advance(1000);
      one("error", is("Editor cannot be empty."));
      check(!world.jar.has(COOKIE), "the flash cookie is deleted");
    },
  },
  // R1/R3: a success the server hands over in the page (data-say, a board move's "Moved X to
  // Y") becomes one blue toast after load.
  the_server_given_message_is_a_toast_after_load: {
    on: true,
    say: MOVED,
    run: async () => (await advance(1000), one("ok", is(MOVED))),
  },
  // R3/R4: with the toasts off, the server-given success is said, not shown.
  off_the_server_given_message_is_said_not_shown: {
    say: MOVED,
    run: async () => {
      await advance(1000);
      none();
      check(said().includes(MOVED), "the move is said to a screen reader: " + page());
    },
  },
};

async function main() {
  const [script, name] = process.argv.slice(2);
  if (name === "--list") return console.log(Object.keys(scenarios).join("\n"));
  const scenario = scenarios[name];
  if (!script || !scenario) {
    console.error("usage: node harness.js <toast.js> <scenario>; scenarios: " + Object.keys(scenarios).join(", "));
    process.exit(2);
  }
  const window = open(scenario);
  vm.runInContext(fs.readFileSync(script, "utf8"), vm.createContext(window), { filename: script });
  check(typeof window.iterToast === "function", "toast.js defines window.iterToast");
  await scenario.run();
  console.log("ok");
}

main().catch((e) => {
  console.log("FAILED: " + (e && e.message ? e.message : e));
  if (e && e.stack && !/^Error: /.test(String(e.message))) console.log(e.stack);
  process.exit(1);
});
