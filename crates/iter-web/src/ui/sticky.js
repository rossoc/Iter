// The heights of what a page keeps sticky under the top bar (base.css): --sticky-head-h and
// --pickbar-h are set on <html> from a ResizeObserver on .sticky-head and .pickbar, so the
// scroll padding is what really sticks, however the text wraps. base.css's 76px and 164px are
// only the fallback without script. A live swap (ui/live.js, `iter:live`) brings new elements:
// the observer is pointed at them again (disconnect first, so nothing is observed twice).
(function () {
  if (!window.ResizeObserver) return;
  var PARTS = [[".sticky-head", "--sticky-head-h"], [".pickbar", "--pickbar-h"]];
  var root = document.documentElement;
  function publish() {
    PARTS.forEach(function (part) {
      var el = document.querySelector(part[0]);
      if (el) root.style.setProperty(part[1], el.getBoundingClientRect().height + "px");
      else root.style.removeProperty(part[1]);
    });
  }
  var observer = new ResizeObserver(publish);
  function arm() {
    observer.disconnect();
    PARTS.forEach(function (part) {
      var el = document.querySelector(part[0]);
      if (el) observer.observe(el);
    });
    publish();
  }
  arm();
  document.addEventListener("iter:live", arm);
})();
