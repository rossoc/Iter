// The chat page (chat.rs, pages/chat). Three things the markup cannot do alone:
//
// - The tick of the session in view says aria-current (the CSS makes it long and accent): an
//   IntersectionObserver watches the sessions (section.chat-session) through a band at the top of
//   the window; the first one in the band is the one in view. A live swap replaces the sessions,
//   so on iter:live the observer is dropped and a fresh one watches the fresh sections: one
//   observer at a time, never two on the same section.
// - The composer (form[data-chat-composer]) posts its text to /voice/send without leaving the
//   page and empties its field; Enter sends, Shift+Enter is a new line. Listened to on document,
//   so a swapped composer needs no arming; the voice panel's own form is not ours.
// - Transcripts are files, not the database, so /live does not move when a reply lands: while one
//   is due (/voice/now says thinking) the page asks /voice/now every 1.5 s, refreshes <main> in
//   place when the conversation moves or the thinking ends (then sends iter:live, like live.js),
//   and stops once it ended. /voice/now is asked once at load, and again after each send.
(function () {
  var POLL = 1500;
  // after a send, how many polls may pass before the reply is seen being thought (the listen loop
  // takes a moment to pick the turn up from its inbox)
  var PATIENCE = 8;
  var observer = null;
  var timer = null;
  // a reply is due: polling until it lands
  var polling = false;
  // polls left, after a send, before giving up on seeing its reply being thought
  var waiting = 0;
  // the conversation as /voice/now last said it (signature below)
  var seen = null;
  var busy = false;

  function ticks() {
    return Array.prototype.slice.call(document.querySelectorAll("#main [data-chat-index] a"));
  }

  function mark(id) {
    ticks().forEach(function (a) {
      if (a.getAttribute("href") === "#" + id) a.setAttribute("aria-current", "true");
      else a.removeAttribute("aria-current");
    });
  }

  // The sessions in the band, in page order; the first is the one in view.
  var inBand = [];

  function watch() {
    if (observer) observer.disconnect();
    observer = null;
    inBand = [];
    var sections = Array.prototype.slice.call(document.querySelectorAll("#main section.chat-session"));
    if (!sections.length || !window.IntersectionObserver) return;
    observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        var at = inBand.indexOf(e.target);
        if (e.isIntersecting && at < 0) inBand.push(e.target);
        if (!e.isIntersecting && at >= 0) inBand.splice(at, 1);
      });
      inBand.sort(function (a, b) {
        return sections.indexOf(a) - sections.indexOf(b);
      });
      // nothing in the band (a long session fills the window): the last mark stays
      if (inBand.length) mark(inBand[0].id);
    }, { rootMargin: "0px 0px -55% 0px" });
    sections.forEach(function (s) {
      observer.observe(s);
    });
  }

  function atBottom() {
    var page = document.documentElement;
    if (!page || !page.scrollHeight) return true;
    return window.innerHeight + (window.scrollY || 0) >= page.scrollHeight - 120;
  }

  function toBottom() {
    var page = document.documentElement;
    if (page && page.scrollHeight && window.scrollTo) window.scrollTo(0, page.scrollHeight);
  }

  // What the conversation is at: its id and how many lines it has.
  function signature(now) {
    var c = now && now.conversation;
    return c ? c.id + ":" + (c.lines ? c.lines.length : 0) : "";
  }

  // <main> again from the server, swapped in place; the composer keeps what is being typed.
  function refresh() {
    if (busy) return;
    busy = true;
    var asked = location.href;
    var follow = atBottom();
    fetch(asked, { headers: { Accept: "text/html" }, credentials: "same-origin" })
      .then(function (r) {
        return r.ok && !r.redirected ? r.text() : null;
      })
      .then(function (html) {
        if (html === null || location.href !== asked) return;
        var fresh = new DOMParser().parseFromString(html, "text/html").getElementById("main");
        var main = document.getElementById("main");
        if (!fresh || !main) return;
        var field = main.querySelector("[data-chat-composer] textarea");
        var typed = field ? field.value : "";
        var focused = field && document.activeElement === field;
        main.replaceChildren.apply(main, Array.prototype.slice.call(fresh.childNodes).map(function (n) {
          return document.importNode(n, true);
        }));
        var again = main.querySelector("[data-chat-composer] textarea");
        if (again) {
          again.value = typed;
          if (focused) again.focus({ preventScroll: true });
        }
        document.dispatchEvent(new CustomEvent("iter:live"));
        if (follow) toBottom();
      })
      .catch(function () {})
      .then(function () {
        busy = false;
      });
  }

  function later() {
    clearTimeout(timer);
    timer = setTimeout(ask, POLL);
  }

  function now() {
    return fetch("/voice/now", { headers: { Accept: "application/json" }, credentials: "same-origin" }).then(function (r) {
      return r.ok ? r.json() : null;
    });
  }

  // One poll while a reply is due. Thinking: the page follows the conversation as it moves (the
  // user's own line shows) and polls on. Not thinking: right after a send the turn may not have
  // been picked up yet (nothing moved), so a few more polls; else the reply landed: the page is
  // refreshed once and the polling stops.
  function ask() {
    timer = null;
    now()
      .then(function (said) {
        if (!said || !polling) return;
        var sig = signature(said);
        var moved = seen !== null && sig !== seen;
        seen = sig;
        if (said.thinking) {
          waiting = 0;
          if (moved) refresh();
          return later();
        }
        if (waiting > 0 && !moved) {
          waiting--;
          if (waiting > 0) return later();
        }
        polling = false;
        waiting = 0;
        refresh();
      })
      .catch(function () {
        // the server did not answer: try again while a reply is due
        if (polling) later();
      });
  }

  function start() {
    now()
      .then(function (said) {
        if (!said) return;
        seen = signature(said);
        if (said.thinking && !polling) {
          polling = true;
          later();
        }
      })
      .catch(function () {});
  }

  function send(form) {
    var field = form.querySelector("textarea[name=text]");
    var text = field ? field.value.trim() : "";
    if (!text) return;
    var body = new URLSearchParams();
    body.set("text", text);
    field.value = "";
    fetch(form.getAttribute("action") || "/voice/send", {
      method: "POST",
      body: body,
      headers: { Accept: "application/json" },
      credentials: "same-origin",
    })
      .then(function (r) {
        if (r.ok) {
          polling = true;
          waiting = PATIENCE;
          later();
          return;
        }
        field.value = text;
        return r.text().then(function (why) {
          if (window.iterToast) window.iterToast("error", why || "The message was not sent.");
        });
      })
      .catch(function () {
        field.value = text;
        if (window.iterToast) window.iterToast("error", "The message was not sent: the server did not answer.");
      });
  }

  function composerOf(el) {
    var form = el && el.closest ? el.closest("[data-chat-composer]") : null;
    var main = document.getElementById("main");
    return form && main && main.contains(form) ? form : null;
  }

  document.addEventListener("submit", function (e) {
    var form = composerOf(e.target);
    if (!form) return;
    e.preventDefault();
    send(form);
  });

  document.addEventListener("keydown", function (e) {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    var form = composerOf(e.target);
    if (!form || e.target.tagName !== "TEXTAREA") return;
    e.preventDefault();
    if (form.requestSubmit) form.requestSubmit();
    else send(form);
  });

  document.addEventListener("iter:live", watch);

  function ready() {
    watch();
    if (!location.hash) toBottom();
    start();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", ready);
  else ready();
})();
