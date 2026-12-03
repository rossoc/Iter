// Runs pages/org/org.js under node in the DOM and clock of ../live_js/harness.js (its `build`),
// with a fake clipboard, and checks one scenario of the Share pop-up's Copy (task 171, R5).
//
//   node harness.js <path of org.js> <scenario>
//   node harness.js <path of org.js> --list
//
// Prints "ok" and exits 0 when the scenario holds; otherwise prints why and exits 1. Driven by
// crates/iter-web/src/report_copy_tests.rs, which skips when node is missing. No packages needed.
//
// The page is the Report tab as org_report.rs `report_view` renders it, with the Share pop-up
// (share_dialog.rs `share_modal`) open:
//
//   <section class="proj"><header><h2><a>app</a></h2>...</header>
//     <article class="task"><header><h3><a>Fix it</a></h3>
//       <span class="status ..."><svg/><span class="status-word">work in progress</span></span>
//       ...</header> <table><caption>Sessions of Fix it</caption>...</table></article>
//   </section>
//   <form class="form sharing" data-worklog="..."> ... <select name="format"> ...
//     <button name="modality" value="copy">
//
// The form no longer carries the status list (`data-status`): the Copy of the "status" format
// builds it from the rendered rows, line for line what `status_list` wrote:
// "{project}:" then "- {task}: {status}" per task, joined by newlines.
"use strict";
const fs = require("fs");
const vm = require("vm");
const { advance, world, build, h } = require("../live_js/harness.js");

const WORKLOG = "2026-09-04 app: Fix it 1h";
const STATUS = [
  "app:",
  "- Fix it: work in progress",
  "- Ship & tell: done",
  "web <beta>:",
  "- Page <b>: queued",
].join("\n");

// The Report tab with the Share pop-up open, as the server renders it after task 171.
function open() {
  const window = build();
  const doc = world.document;
  const e = (...a) => h(doc, ...a);
  const task = (name, word) =>
    e(
      "article.task",
      null,
      e(
        "header",
        null,
        e("h3", null, e("a.u", { href: "/task/1" }, name)),
        e("span.status", null, e("svg", { "aria-hidden": "true" }), e("span.status-word", null, word)),
        e("span.time", null, "1:00")
      ),
      e("p.tdesc", null, "about " + name),
      e("table", null, e("caption", null, "Sessions of " + name))
    );
  const project = (id, name, ...tasks) =>
    e(
      "section.proj",
      { id: "p-" + id },
      e("header", null, e("h2", null, e("a.u", { href: "/project/" + id }, name)), e("span.time", null, "2:00")),
      e("p.pdesc", null, "the " + name + " project"),
      ...tasks
    );
  const report = e(
    "div.report",
    null,
    e(
      "nav.toc",
      null,
      e("ol", null, e("li", null, e("a", { href: "#p-1" }, e("span.name", null, "app"))), e("li", null, e("a", { href: "#p-2" }, e("span.name", null, "web <beta>"))))
    ),
    e(
      "div.sections",
      null,
      project(1, "app", task("Fix it", "work in progress"), task("Ship & tell", "done")),
      project(2, "web <beta>", task("Page <b>", "queued"))
    )
  );
  const select = e("select", { name: "format" }, e("option", { value: "worklog" }, "Worklog"), e("option", { value: "status" }, "Status list"));
  const copy = e("button.button.primary.share-go", { type: "submit", name: "modality", value: "copy", "data-for": "copy" }, "Copy");
  const form = e(
    "form.form.sharing",
    { method: "post", action: "/org/1/share", "data-worklog": WORKLOG },
    e("fieldset.share-modes", { hidden: "" }, e("input", { type: "radio", name: "mode", value: "copy", checked: "" }), e("input", { type: "radio", name: "mode", value: "push" })),
    e("div.share-set", { "data-for": "copy" }, select),
    e("div.actions", null, copy, e("span#copy-status.sr", { role: "status" }))
  );
  // form.elements.format, as a browser names the controls of a form
  Object.defineProperty(form, "elements", {
    get: () => Object.assign(form.querySelectorAll("input, textarea, select, button"), { format: select }),
  });
  const main = doc.getElementById("main");
  main.replaceChildren(report, form);
  world.copied = [];
  window.navigator.clipboard = {
    writeText: (text) => {
      world.copied.push(String(text));
      return Promise.resolve();
    },
  };
  return { window, form, select, copy };
}

async function copyAs(format) {
  const { form, select, copy } = world.page;
  select.value = format;
  form.requestSubmit(copy);
  await advance(10);
  if (world.copied.length !== 1) throw new Error("expected one copy, got " + JSON.stringify(world.copied));
  return world.copied[0];
}

const scenarios = {
  // R5: the status list is not in the page twice: Copy builds it from the report's rows.
  async the_status_copy_is_built_from_the_rows() {
    if (world.page.form.hasAttribute("data-status")) throw new Error("the form still carries the status list");
    const text = await copyAs("status");
    if (text !== STATUS) throw new Error("copied " + JSON.stringify(text) + ", expected " + JSON.stringify(STATUS));
  },
  // Guard: the worklog is still the form's own text.
  async the_worklog_copy_is_the_form_text() {
    const text = await copyAs("worklog");
    if (text !== WORKLOG) throw new Error("copied " + JSON.stringify(text) + ", expected " + JSON.stringify(WORKLOG));
  },
};

async function main() {
  const [script, name] = process.argv.slice(2);
  if (name === "--list") {
    Object.keys(scenarios).forEach((n) => console.log(n));
    return;
  }
  const scenario = scenarios[name];
  if (!scenario) throw new Error("no scenario " + name);
  world.page = open();
  const context = vm.createContext(world.page.window);
  vm.runInContext(fs.readFileSync(script, "utf8"), context, { filename: script });
  await advance(10);
  await scenario();
  console.log("ok");
}

main().catch((e) => {
  console.log("FAILED: " + (e && e.message ? e.message : e));
  if (e && e.stack) console.log(e.stack);
  process.exit(1);
});
