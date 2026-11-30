// The chat page's index of sessions (chat.rs, pages/chat). The page is 351's chat page: voice.js
// sends its composer (the band) and puts the open conversation on live. This script does one
// thing the markup cannot: the tick of the session in view says aria-current (the CSS makes it
// long and accent). The sessions' anchors (#main .chat-session) are their headings in the log, so
// the session in view is the last one whose heading is above a line at 45% of the window; an
// IntersectionObserver with that band tells when a heading crosses it. A live
// swap replaces the sessions, so on iter:live the observer is dropped and a fresh one watches the
// fresh anchors: one observer at a time, never two on the same anchor. It asks the server nothing.
(function () {
  var observer = null;

  function ticks() {
    return Array.prototype.slice.call(document.querySelectorAll("#main [data-chat-index] a"));
  }

  function mark(id) {
    ticks().forEach(function (a) {
      if (a.getAttribute("href") === "#" + id) a.setAttribute("aria-current", "true");
      else a.removeAttribute("aria-current");
    });
  }

  // The band's lower edge, as a share of the window: the session in view is the last one whose
  // anchor (its heading, at its top) is above it.
  var LINE = 0.45;

  function inView(sessions) {
    var line = (window.innerHeight || 0) * LINE;
    var shown = null;
    sessions.forEach(function (s) {
      if (s.getBoundingClientRect().top <= line) shown = s;
    });
    return shown || sessions[0];
  }

  function watch() {
    if (observer) observer.disconnect();
    observer = null;
    var sessions = Array.prototype.slice.call(document.querySelectorAll("#main .chat-session"));
    if (!sessions.length || !window.IntersectionObserver) return;
    // an anchor crossing the band's edges is when the session in view may change
    observer = new IntersectionObserver(function () {
      mark(inView(sessions).id);
    }, { rootMargin: "0px 0px -" + Math.round((1 - LINE) * 100) + "% 0px" });
    sessions.forEach(function (s) {
      observer.observe(s);
    });
  }

  document.addEventListener("iter:live", watch);

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", watch);
  else watch();
})();
