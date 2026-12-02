// The chat page's index of sessions (chat.rs, pages/chat). The page is 351's chat page: voice.js
// sends its composer (the band) and puts the open conversation on live. This script does what the
// markup cannot:
// - The tick of the session in view says aria-current (the CSS makes it long and accent). The
//   sessions' anchors (#main .chat-session) are their headings in the log, so the session in view
//   is the last one whose heading is above a line at 45% of the window; an IntersectionObserver
//   with that band tells when a heading crosses it.
// - The ticks follow the log (task 371): on the newest day voice.js draws the open conversation
//   into the log and says so with `iter:voice-drawn`; then each session gets its tick, in log
//   order, labelled as chat.rs's tick_label (the time, then the first user line, else the first
//   line, cut at 80 characters with "…"). On a day that had none, the index (nav.chat-index) is
//   made and the day's empty state goes.
// A live swap replaces the sessions, so on iter:live (and on iter:voice-drawn) the observer is
// dropped and a fresh one watches the anchors: one observer at a time, never two on the same
// anchor. It asks the server nothing.
(function () {
  var observer = null;
  var WORDS = 80; // chat.rs's TICK_WORDS

  function sessions() {
    return Array.prototype.slice.call(document.querySelectorAll("#main .chat-session"));
  }

  function ticks() {
    return Array.prototype.slice.call(document.querySelectorAll("#main [data-chat-index] a"));
  }

  function mark(id) {
    ticks().forEach(function (a) {
      if (a.getAttribute("href") === "#" + id) a.setAttribute("aria-current", "true");
      else a.removeAttribute("aria-current");
    });
  }

  function isSession(n) {
    return !!n && n.nodeType === 1 && n.classList.contains("chat-session");
  }

  // A session's bubbles: inside its anchor when the anchor wraps them, else the log's items after
  // its heading up to the next heading.
  function bubbles(s) {
    var inside = Array.prototype.slice.call(s.querySelectorAll(".voice-bubble"));
    if (inside.length) return inside;
    var out = [];
    for (var x = s.nextElementSibling; x && !isSession(x); x = x.nextElementSibling) {
      if (x.classList.contains("voice-bubble")) out.push(x);
    }
    return out;
  }

  // A bubble's words: its own text, not its meta (who and when, for screen readers).
  function words(b) {
    var text = "";
    Array.prototype.forEach.call(b.childNodes, function (n) {
      if (n.nodeType === 3) text += n.nodeValue;
    });
    return text;
  }

  // chat.rs's tick_label, from the page.
  function label(s) {
    var time = s.querySelector("time");
    var at = (time ? time.textContent : s.textContent).trim();
    var all = bubbles(s);
    var first = all.filter(function (b) {
      return b.classList.contains("user");
    })[0] || all[0];
    var chars = Array.from(first ? words(first) : "");
    var said = chars.slice(0, WORDS).join("") + (chars.length > WORDS ? "…" : "");
    return said ? at + " " + said : at;
  }

  // The index, made in .chat (after the day, where grid-area index puts it) when the day had none.
  function index(make) {
    var nav = document.querySelector("#main [data-chat-index]");
    if (nav || !make) return nav;
    var chat = document.querySelector("#main .chat");
    if (!chat) return null;
    nav = document.createElement("nav");
    nav.className = "chat-index";
    nav.setAttribute("aria-label", "Sessions");
    nav.setAttribute("data-chat-index", "");
    var day = chat.querySelector(".chat-day");
    chat.insertBefore(nav, day && day.parentNode === chat ? day.nextSibling : null);
    return nav;
  }

  // One tick per session, in log order, each labelled; touches only what differs (voice.js
  // draws on every poll that changed).
  function sync() {
    var all = sessions();
    var nav = index(all.length > 0);
    if (!nav) return;
    if (all.length) {
      var empty = document.querySelector("#main .chat-day .empty");
      if (empty) empty.remove();
    }
    var old = ticks();
    var at = 0;
    all.forEach(function (s) {
      var href = "#" + s.id;
      var a = null;
      old.forEach(function (t) {
        if (!a && t.getAttribute("href") === href) a = t;
      });
      if (!a) {
        a = document.createElement("a");
        a.setAttribute("href", href);
      }
      var want = label(s);
      if (a.getAttribute("aria-label") !== want) a.setAttribute("aria-label", want);
      if (nav.children[at] !== a) nav.insertBefore(a, nav.children[at] || null);
      at++;
    });
    // a tick whose session is no longer in the log goes
    old.forEach(function (t) {
      if (all.every(function (s) { return t.getAttribute("href") !== "#" + s.id; })) t.remove();
    });
  }

  // The band's lower edge, as a share of the window: the session in view is the last one whose
  // anchor (its heading, at its top) is above it.
  var LINE = 0.45;

  function inView(list) {
    var line = (window.innerHeight || 0) * LINE;
    var shown = null;
    list.forEach(function (s) {
      if (s.getBoundingClientRect().top <= line) shown = s;
    });
    return shown || list[0];
  }

  function watch() {
    if (observer) observer.disconnect();
    observer = null;
    var list = sessions();
    if (!list.length || !window.IntersectionObserver) return;
    // an anchor crossing the band's edges is when the session in view may change
    observer = new IntersectionObserver(function () {
      mark(inView(list).id);
    }, { rootMargin: "0px 0px -" + Math.round((1 - LINE) * 100) + "% 0px" });
    list.forEach(function (s) {
      observer.observe(s);
    });
  }

  function refresh() {
    sync();
    watch();
  }

  document.addEventListener("iter:live", refresh);
  document.addEventListener("iter:voice-drawn", refresh);

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", refresh);
  else refresh();
})();
