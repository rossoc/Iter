// The voice button (ui/voice.rs, task 347). Without this script the button is a link to /voice.
// With it, a click fans out three dots (History, Send, Talk); a click on a dot, or a press on the
// button dragged towards a dot and released, opens that feature in the panel above the button.
// The panel is not modal and lives outside <main>, so a live swap (iter:live) never touches it.
//
// History lists /voice/history newest first and asks for the older page when scrolled to its
// end, or at once while the list does not fill the panel. Send posts a typed turn to /voice/send and stays. Talk starts and stops `iter listen`.
// While Send or Talk is open, /voice/now is polled about every 1.5 s: the open conversation,
// "thinking…" while a reply is due, why the loop stopped.
(function () {
  "use strict";
  if (window.iterVoice) return;
  window.iterVoice = true;

  var POLL_EVERY = 1500;
  var NEAR_END = 80; // px from the end of the history list that asks for the older page

  function start() {
    var root = document.getElementById("voice");
    if (!root) return;
    var button = document.getElementById("voice-button");
    var pie = document.getElementById("voice-pie");
    var panel = document.getElementById("voice-panel");
    var dots = Array.prototype.slice.call(pie.querySelectorAll("[data-voice-feature]"));
    var historyView = panel.querySelector('[data-voice-view="history"]');
    var list = panel.querySelector("[data-voice-list]");
    var empty = panel.querySelector("[data-voice-empty]");
    var sendForm = panel.querySelector('[data-voice-view="send"]');
    var listen = panel.querySelector("[data-voice-listen]");

    var feature = null; // the feature open in the panel
    var press = null; // a press on the button: where, and whether the dots were open before
    var pressHandled = false; // the click after a press is the press's, already handled
    var poll = null;
    var polling = false;
    var listening = false;
    var older = null; // the cursor of the older page of the history
    var loading = false;

    // ---- the pie ----------------------------------------------------------------------------

    function pieOpen() {
      return !pie.hasAttribute("hidden");
    }

    function showPie(on) {
      pie.hidden = !on;
      button.setAttribute("aria-expanded", on ? "true" : "false");
    }

    function centre(el) {
      var r = el.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    }

    function inside(el, x, y) {
      var r = el.getBoundingClientRect();
      return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
    }

    // The dot whose centre is nearest (x, y).
    function nearest(x, y) {
      var best = null;
      var bestDistance = Infinity;
      dots.forEach(function (dot) {
        var c = centre(dot);
        var d = (c.x - x) * (c.x - x) + (c.y - y) * (c.y - y);
        if (d < bestDistance) {
          bestDistance = d;
          best = dot;
        }
      });
      return best;
    }

    button.addEventListener("pointerdown", function (ev) {
      if (ev.button !== 0) return;
      press = { x: ev.clientX, y: ev.clientY, wasOpen: pieOpen() };
      pressHandled = false;
      showPie(true);
      if (button.setPointerCapture) {
        try {
          button.setPointerCapture(ev.pointerId);
        } catch (e) {
          // a pointer already gone: the release still comes to the document
        }
      }
    });

    function release(ev) {
      if (!press) return;
      var was = press;
      press = null;
      pressHandled = true;
      if (inside(button, ev.clientX, ev.clientY)) {
        // a click, or a drag back onto the button: the dots stay as they are, a second click folds them
        if (was.wasOpen) showPie(false);
        return;
      }
      var dot = nearest(ev.clientX, ev.clientY);
      if (dot) openFeature(dot.getAttribute("data-voice-feature"));
    }

    button.addEventListener("pointerup", release);
    // the browser took the pointer (a scroll, a drag): the press picks nothing
    button.addEventListener("pointercancel", function () {
      press = null;
    });
    // the button is a link with an icon: Safari and Firefox would drag it natively on a
    // press-and-move and cancel the pointer before the release that picks a dot
    root.addEventListener("dragstart", function (ev) {
      ev.preventDefault();
    });

    button.addEventListener("click", function (ev) {
      ev.preventDefault();
      var afterPress = pressHandled && ev.detail !== 0;
      pressHandled = false;
      if (afterPress) return;
      // the keyboard (Enter) or a click with no press before it
      if (pieOpen()) {
        showPie(false);
      } else {
        showPie(true);
        dots[0].focus();
      }
    });

    dots.forEach(function (dot) {
      dot.addEventListener("click", function (ev) {
        ev.preventDefault();
        openFeature(dot.getAttribute("data-voice-feature"));
      });
    });

    pie.addEventListener("keydown", function (ev) {
      var at = dots.indexOf(document.activeElement);
      if (ev.key === "Escape") {
        ev.preventDefault();
        showPie(false);
        button.focus();
      } else if (at >= 0 && (ev.key === "ArrowRight" || ev.key === "ArrowDown")) {
        ev.preventDefault();
        dots[Math.min(at + 1, dots.length - 1)].focus();
      } else if (at >= 0 && (ev.key === "ArrowLeft" || ev.key === "ArrowUp")) {
        ev.preventDefault();
        dots[Math.max(at - 1, 0)].focus();
      }
    });

    // a press anywhere else folds the dots
    document.addEventListener("pointerdown", function (ev) {
      if (pieOpen() && !root.contains(ev.target)) showPie(false);
    });

    // ---- the panel --------------------------------------------------------------------------

    function openFeature(name) {
      showPie(false);
      panel.hidden = false;
      show(name);
    }

    function show(name) {
      feature = name;
      panel.querySelectorAll("[data-voice-view]").forEach(function (view) {
        view.hidden = view.getAttribute("data-voice-view") !== name;
      });
      panel.querySelectorAll("[data-voice-show]").forEach(function (tab) {
        tab.setAttribute("aria-pressed", tab.getAttribute("data-voice-show") === name ? "true" : "false");
      });
      if (name === "history") loadHistory(null);
      if (name === "send" || name === "talk") startPolling();
      else stopPolling();
      if (name === "send") {
        var field = sendForm && sendForm.querySelector("textarea");
        if (field) field.focus();
      } else {
        var tab = panel.querySelector('[data-voice-show="' + name + '"]');
        if (tab) tab.focus();
      }
    }

    function close() {
      panel.hidden = true;
      feature = null;
      stopPolling();
      showPie(false);
      button.focus();
    }

    panel.querySelectorAll("[data-voice-show]").forEach(function (tab) {
      tab.addEventListener("click", function () {
        show(tab.getAttribute("data-voice-show"));
      });
    });
    var closer = panel.querySelector("[data-voice-close]");
    if (closer) closer.addEventListener("click", close);
    panel.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape") {
        ev.preventDefault();
        close();
      }
    });

    // ---- what the server answers --------------------------------------------------------------

    function el(tag, cls, text) {
      var e = document.createElement(tag);
      if (cls) e.className = cls;
      if (text != null) e.textContent = text;
      return e;
    }

    function lineItem(line) {
      var li = el("li", "voice-line " + (line.who === "iter" ? "iter" : "user"));
      li.appendChild(el("span", "voice-who", line.who === "iter" ? "iter" : "You"));
      li.appendChild(document.createTextNode(" "));
      li.appendChild(el("span", "voice-text", line.text));
      li.appendChild(document.createTextNode(" "));
      li.appendChild(el("time", "voice-at", line.at));
      return li;
    }

    function conversationItem(c) {
      var li = el("li", "voice-conversation");
      var head = el("p", "voice-started");
      head.appendChild(el("time", null, c.started || c.id));
      li.appendChild(head);
      var lines = el("ol", "voice-lines");
      (c.lines || []).forEach(function (line) {
        lines.appendChild(lineItem(line));
      });
      li.appendChild(lines);
      return li;
    }

    function failed(why) {
      if (typeof window.iterToast === "function") window.iterToast("error", why);
    }

    function answerOf(response) {
      if (!response.ok) {
        return response.text().then(function (text) {
          throw new Error(text || "The server said " + response.status + ".");
        });
      }
      return response.json();
    }

    // ---- history ------------------------------------------------------------------------------

    // The first page when `before` is null (the list starts again), else the page older than it.
    function loadHistory(before) {
      if (loading && before) return;
      loading = true;
      var url = "/voice/history" + (before ? "?before=" + encodeURIComponent(before) : "");
      fetch(url, { headers: { Accept: "application/json" } })
        .then(answerOf)
        .then(function (page) {
          if (!before) list.replaceChildren();
          (page.conversations || []).forEach(function (c) {
            list.appendChild(conversationItem(c));
          });
          older = page.before || null;
          if (empty) empty.hidden = list.children.length > 0;
        })
        .catch(function (e) {
          failed("The history did not load: " + e.message);
        })
        .then(function () {
          loading = false;
          if (feature === "history" && older && !overflows()) loadHistory(older);
        });
    }

    // Whether the history overflows the panel, so a scroll can ask for the older page.
    function overflows() {
      return [historyView, list].some(function (scroller) {
        return scroller.scrollHeight > scroller.clientHeight;
      });
    }

    function nearTheEnd(scroller) {
      return scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - NEAR_END;
    }

    function scrolled(ev) {
      if (feature !== "history" || !older || loading) return;
      if (nearTheEnd(ev.currentTarget || historyView)) loadHistory(older);
    }
    historyView.addEventListener("scroll", scrolled);
    list.addEventListener("scroll", scrolled);

    // ---- now: Send and Talk ---------------------------------------------------------------------

    function render(now) {
      // while the loop loads (no pid file yet) Stop already stops it
      listening = !!now.listening || !!now.starting;
      if (listen) listen.textContent = listening ? "Stop talking" : "Start talking";
      panel.querySelectorAll("[data-voice-now]").forEach(function (box) {
        var parts = [];
        var status = now.listening ? "Listening." : now.starting ? "Starting…" : now.exited ? "Not listening: " + now.exited + "." : "Not listening.";
        if (box.closest('[data-voice-view="talk"]')) parts.push(el("p", "voice-status", status));
        if (now.conversation && now.conversation.lines && now.conversation.lines.length) {
          var lines = el("ol", "voice-lines");
          now.conversation.lines.forEach(function (line) {
            lines.appendChild(lineItem(line));
          });
          parts.push(lines);
        } else {
          parts.push(el("p", "voice-quiet", "No conversation is open."));
        }
        if (now.thinking) parts.push(el("p", "voice-thinking", "thinking…"));
        if (now.error) parts.push(el("p", "voice-error", now.error));
        if (!listening && now.log) parts.push(el("p", "voice-log", now.log));
        box.replaceChildren.apply(box, parts);
      });
    }

    function refresh() {
      if (polling) return;
      polling = true;
      fetch("/voice/now", { headers: { Accept: "application/json" } })
        .then(answerOf)
        .then(render)
        .catch(function () {
          // the next poll tries again
        })
        .then(function () {
          polling = false;
        });
    }

    function startPolling() {
      refresh();
      if (poll === null) poll = setInterval(refresh, POLL_EVERY);
    }

    function stopPolling() {
      if (poll !== null) clearInterval(poll);
      poll = null;
    }

    function post(url, body) {
      return fetch(url, { method: "POST", body: body, headers: { Accept: "application/json" } }).then(answerOf);
    }

    if (sendForm) {
      sendForm.addEventListener("submit", function (ev) {
        ev.preventDefault();
        var field = sendForm.querySelector("textarea");
        var text = field ? field.value.trim() : "";
        if (!text) return;
        field.value = "";
        post(sendForm.getAttribute("action") || "/voice/send", new URLSearchParams({ text: text }))
          .then(refresh)
          .catch(function (e) {
            if (field && !field.value) field.value = text;
            failed(e.message);
          });
      });
    }

    if (listen) {
      listen.addEventListener("click", function () {
        var url = listening ? "/voice/listen/stop" : "/voice/listen/start";
        post(url, new URLSearchParams())
          .then(refresh)
          .catch(function (e) {
            failed(e.message);
          });
      });
    }
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
