// The AI button (ui/voice.rs, tasks 347 and 351). Without this script the button is a link to
// the chat, /. With it:
// - A click on the resting button, or a press dragged towards a dot and released, fans out three
//   dots round it (data-place "top"): Chat, Talk, Open chat. Q held outside a text field opens
//   them at the mouse with the button in their middle (#voice and the pie data-place "cursor");
//   letting Q go picks the dot nearest the mouse, a quick tap leaves them open for a click. Esc
//   folds them wherever the focus is.
// - Chat and Talk open the bottom chat (#voice[data-open]): the latest line of each side as
//   bubbles, then one composer (posting to /voice/send). No status line (R61): the button's icon
//   tells what iter listen does, and an error (listen's, or a failed typed turn) is a toast, once
//   per distinct error. Talk starts the loop; Talk again stops it, and closing the chat (× or Esc)
//   stops a loop that runs, however it was started (R66). In the open chat the button sits inside
//   the composer's field and does what its icon says (R28, R29; task 403: one icon and one label
//   per mode, #voice[data-mode]): send the draft (#voice[data-draft]); with an empty composer it
//   toggles the mode (task 358, R25): mic mode (the loop runs, not paused) → stop (the loop
//   pauses), text mode (paused, or listen off) → start listening; it never opens the pie there (Q
//   does). While only a closed conversation's ingest runs (ingest mode, task 422) the composer
//   says "Ingesting…" but the button shows the mic and starts listening: the ingest runs
//   detached, so the chat cannot stop it. In mic mode the composer (marked data-mic) shows the agent's state as a status, not a
//   field: "Listening…", "Thinking…", "Speaking…", "Ingesting…"; in text mode (off or paused) the
//   field (R26, R27). While it listens, the words heard so far (/voice/heard, polled every 400 ms
//   then: task 357) take the place of "Listening…" (data-heard). No "thinking" row: the word says it (R29). The
//   first keystroke in the composer while the loop listens pauses it; sending the draft, or
//   clearing it, resumes it (R31). A wheel up or a touch drag down expands it to
//   half the page (data-expanded) with the open conversation's older lines, and older
//   conversations from /voice/history as it is scrolled back (natively, the place kept as they
//   come in). Esc, or a press anywhere outside the chat, collapses it; Esc then closes.
// - /voice/now is polled every 5 s, every 1.5 s while the chat is open or listen runs: the button
//   shows the agents waiting (a dot, while the chat is closed; the count in its label) and listen's activity
//   (#voice[data-activity]).
// - The chat's state is kept in sessionStorage `iter.voice` as it changes, so the next page shows
//   it as it was, before the first paint. Close forgets it (only the last error toasted stays, so
//   a navigation does not toast it again). Under a pop-up (#voice inert) the chat
//   is not shown and its state is kept for the next page. The chat page keeps only the last error
//   toasted, the rest of the saved state left as it is (task 360), so a reload does not toast it again.
// - On the chat page (/ and /chat/<day>, task 358: no bottom chat; [data-voice-page]) the button
//   acts as in the open chat on the page's composer (send, stop, start; never the pie),
//   which sends without leaving; on the newest day (no data-voice-before) the open conversation
//   shows as it goes on. A page is a whole day: nothing older is loaded into it. Once it drew,
//   it tells the page with `iter:voice-drawn` on document (task 371): chat.js keeps the tick
//   index in step with the log's sessions. The page says its day (data-voice-day, task 372): the
//   open conversation is drawn only when it is of that day. One of a later day (today's first,
//   while / still shows yesterday; or any, on the empty /) makes the page reload once per
//   conversation (sessionStorage `iter.voice.reload`: its id, and the composer's draft and focus,
//   which the next chat page gives back), so the server shows it under Today.
// - At rest the button sits in the bar's row, in its slot after Search ([data-voice-slot], R58):
//   it scrolls and overscrolls with the bar. The open chat (and Q's pie) take it into #voice; the
//   user's open and close move it with a FLIP (none under reduced motion), a restore after a
//   navigation leaves it in the chat from the first paint (voice_early.js marked <html>
//   voice-open, R53). The slot carries #voice's data-activity and data-draft; at rest the icon is
//   the AI's whatever they say (task 403).
// - The search palette (search.js's .palette-open on <html>) folds the pie and keeps Q from
//   opening it; voice.css hides the chat under it, its state kept (R52).
// The button and the bottom chat live outside <main>, so a live swap (iter:live) never touches
// them. The chat page's section, log and composer are inside it (task 424): on iter:live the
// fresh composer is armed (marked data-armed, so none is bound twice), the page reads its log
// again and draws the open conversation and the composer's mode and draft into them.
(function () {
  "use strict";
  if (window.iterVoice) return;
  window.iterVoice = true;

  var FAST = 1500; // ms between polls while the chat is open (or on the chat page) or listen runs
  var SLOW = 5000; // ms between polls otherwise
  var HOLD = 200; // ms of Q held that makes its release a pick, not a tap
  var MOVED = 8; // px the mouse moves while Q is held that makes its release a pick
  var MARGIN = 96; // px the pie at the mouse keeps from the window's edges
  var DRAG_DOWN = 30; // px of a touch drag down that expands the chat
  var KEY = "iter.voice";
  var RELOAD = "iter.voice.reload"; // the chat page's reload for a later day's conversation (task 372)
  var EARLY = "voice-open"; // voice_early.js's mark on <html>: the chat was open on the last page
  var FLIP_MS = 300; // ms of the button's move between the bar and the chat
  var HEARD_EVERY = 400; // ms between polls of /voice/heard while listening in mic mode (task 357)

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  // One line as a bubble, as ui/voice.rs writes it: the text, then who said it (for screen
  // readers) and when.
  function bubble(line) {
    var iter = line.who === "iter";
    var li = el("li", "voice-bubble " + (iter ? "iter" : "user"));
    li.appendChild(document.createTextNode(line.text));
    var meta = el("span", "voice-meta");
    meta.appendChild(el("span", "sr", ", " + (iter ? "iter" : "you") + " at "));
    meta.appendChild(el("time", null, String(line.at || "").slice(0, 5)));
    li.appendChild(meta);
    return li;
  }

  // On the chat page a day's sessions are headed by their time alone, as ui/voice.rs's voice_log
  // writes them (task 358, R23), and anchored the same; the bottom chat spans days, so there the
  // heading keeps its date.
  function heading(c, onDay) {
    var li = el("li", onDay ? "voice-started chat-session" : "voice-started");
    li.setAttribute("data-voice-conversation", c.id);
    var started = String(c.started || c.id);
    if (onDay) {
      li.setAttribute("id", "s-" + String(c.id).split("/").pop());
      var m = /(\d\d:\d\d)$/.exec(started);
      if (m) started = m[1];
    }
    li.appendChild(el("time", null, started));
    return li;
  }

  // A conversation's heading and bubbles.
  function conversationItems(c) {
    return [heading(c)].concat((c.lines || []).map(bubble));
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

  function getJson(url) {
    return fetch(url, { headers: { Accept: "application/json" } }).then(answerOf);
  }

  function post(url, body) {
    return fetch(url, { method: "POST", body: body, headers: { Accept: "application/json" } }).then(answerOf);
  }

  // Whether typing a key here types it: a text field, a text area, a list or an editable region.
  function typing(target) {
    if (!target || target.nodeType !== 1) return false;
    if (target.isContentEditable) return true;
    var tag = target.tagName;
    if (tag === "TEXTAREA" || tag === "SELECT") return true;
    if (tag !== "INPUT") return false;
    return !/^(button|checkbox|radio|submit|reset|range|color|file|image)$/i.test(target.type || "text");
  }

  function start() {
    var root = document.getElementById("voice");
    if (!root) return;
    var button = document.getElementById("voice-button");
    var pie = document.getElementById("voice-pie");
    var badge = root.querySelector(".voice-badge");
    var dots = Array.prototype.slice.call(pie.querySelectorAll("[data-voice-feature]"));
    var chat = document.getElementById("voice-chat");
    var list = chat && chat.querySelector("[data-voice-list]");
    var compose = chat && chat.querySelector("[data-voice-compose]");
    var field = compose && compose.querySelector("textarea, input");
    var closer = chat && chat.querySelector("[data-voice-close]");
    var label = button.getAttribute("aria-label") || "AI";
    var title = button.getAttribute("title") || label;
    var maximizer = chat && chat.querySelector("[data-voice-maximize]");
    var tools = chat && chat.querySelector(".voice-tools");
    var slot = document.querySelector("header.bar [data-voice-slot]");
    var html = document.documentElement;
    // the chat page has no bottom chat: its own composer is the one the button sends (R36)
    var pageForm = chat ? null : document.querySelector("form[data-voice-page-send]");
    var onPage = !!pageForm;
    if (onPage) {
      // the button is never in the bar here: Search has its slot from the first paint (R17)
      if (slot) slot.setAttribute("data-open", "");
      compose = pageForm;
      field = pageForm.querySelector("textarea");
    }

    var open = false; // the chat is open
    var drafting = false; // the composer holds a draft (#voice[data-draft])
    var pausedByTyping = false; // the first keystroke paused the loop: sending or clearing resumes it
    var mode = "chat"; // "chat" or "talk" (opened by Talk: Talk again stops the loop)
    var expanded = false; // scrolled back to half the page
    var now = null; // the last answer of /voice/now
    var listening = false; // iter listen runs (or is starting)
    var history = []; // the older conversations loaded, newest first
    var older; // the cursor of the next older page: undefined before the first, null after the last
    var loading = false;
    var shown = null; // what the list shows, to redraw only when it changes
    var press = null; // a press on the button: where, and whether the dots were open before
    var pressHandled = false; // the click after a press is the press's, already handled
    var q = null; // Q held: where the mouse was, and whether it was held long enough to pick
    var mouse = null; // the last place of the mouse
    var fromBottom = null; // a scroll-back position to give back once the list is drawn
    var toasted = (saved() || {}).toasted || null; // the last error toasted, kept across pages
    var heard = ""; // the loop's draft of what the user is saying, the last /voice/heard (task 357)
    var heardTimer = null; // the next poll's timer, kept until its answer is drawn
    var heardRound = 0; // a poll's answer drawn only if no stop or newer poll came since

    // ---- the button's place: the bar's slot or #voice ---------------------------------------------

    // An attribute of #voice the button's icons follow, on the bar's slot too.
    function mark(name, value) {
      [root, slot].forEach(function (e) {
        if (!e) return;
        if (value === false || value == null) e.removeAttribute(name);
        else e.setAttribute(name, value === true ? "" : value);
      });
    }

    function lessMotion() {
      return !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    // Where the button is now, if a FLIP may follow: null under reduced motion or without animate().
    function measure() {
      if (lessMotion() || typeof button.animate !== "function") return null;
      return button.getBoundingClientRect();
    }

    // Puts the button in #voice (the chat, Q's pie, the chat page) or in the bar's slot; `first` (from
    // measure(), taken before the place changed) plays the move from there to here.
    function seat(inVoice, first) {
      var to = inVoice || !slot ? root : slot;
      if (button.parentNode !== to) {
        var focused = document.activeElement === button;
        if (to === root) root.insertBefore(button, pie);
        else slot.appendChild(button);
        if (focused) button.focus({ preventScroll: true });
      }
      if (!first) return;
      var last = button.getBoundingClientRect();
      if (!last.width) return;
      var dx = first.left + first.width / 2 - (last.left + last.width / 2);
      var dy = first.top + first.height / 2 - (last.top + last.height / 2);
      var k = first.width / last.width;
      if (!dx && !dy && k === 1) return;
      button.animate(
        [{ transform: "translate(" + dx + "px, " + dy + "px) scale(" + k + ")" }, { transform: "none" }],
        { duration: FLIP_MS, easing: "cubic-bezier(.2, .8, .2, 1)" }
      );
    }

    // ---- the saved state --------------------------------------------------------------------

    // Whether a pop-up covers the page (frame.rs makes #voice inert): the chat is not shown, and its
    // saved state is left as it is for the next page.
    function covered() {
      return !!root.closest("[inert]");
    }

    function save() {
      if (covered()) return;
      try {
        if (!chat) {
          savePage();
          return;
        }
        if (!open) {
          if (toasted) window.sessionStorage.setItem(KEY, JSON.stringify({ open: false, toasted: toasted }));
          else window.sessionStorage.removeItem(KEY);
          return;
        }
        var scroller = expanded ? list : null;
        window.sessionStorage.setItem(
          KEY,
          JSON.stringify({
            open: true,
            mode: mode,
            expanded: expanded,
            fromBottom: scroller ? (scroller.scrollHeight || 0) - (scroller.scrollTop || 0) : null,
            draft: field ? field.value : "",
            focus: !!field && document.activeElement === field,
            toasted: toasted,
          })
        );
      } catch (e) {
        // no storage (a private window): the chat just does not come back
      }
    }

    // The chat page has no bottom chat: it keeps only the last error toasted (task 360), merged into
    // the state another page saved, which stays as it is. Nothing left (or only a closed chat)
    // removes the key.
    function savePage() {
      var k = saved();
      if (!k || typeof k !== "object" || Array.isArray(k)) k = {};
      if (toasted) k.toasted = toasted;
      else delete k.toasted;
      var left = Object.keys(k).some(function (name) {
        return name !== "open" || k.open;
      });
      if (left) window.sessionStorage.setItem(KEY, JSON.stringify(k));
      else window.sessionStorage.removeItem(KEY);
    }

    function saved() {
      try {
        var raw = window.sessionStorage.getItem(KEY);
        return raw ? JSON.parse(raw) : null;
      } catch (e) {
        return null;
      }
    }

    // ---- the pie ----------------------------------------------------------------------------

    function pieOpen() {
      return !pie.hasAttribute("hidden");
    }

    // Shows the dots round the resting button ("top"), or with the button itself in their middle
    // at (x, y): #voice and the pie say data-place="cursor" and carry --voice-x/--voice-y, and the
    // CSS puts the button there (R20). Folded, the button goes back to its place.
    function showPie(on, at) {
      if (on && at) {
        seat(true, null);
        [root, pie].forEach(function (e) {
          e.setAttribute("data-place", "cursor");
          e.style.setProperty("--voice-x", at.x + "px");
          e.style.setProperty("--voice-y", at.y + "px");
        });
      } else {
        var fromCursor = root.getAttribute("data-place") === "cursor";
        if (fromCursor) jump();
        root.removeAttribute("data-place");
        root.style.removeProperty("--voice-x");
        root.style.removeProperty("--voice-y");
        if (fromCursor && !open && !onPage) seat(false, null);
        if (on) {
          pie.setAttribute("data-place", "top");
          pie.style.removeProperty("--voice-x");
          pie.style.removeProperty("--voice-y");
        }
      }
      pie.hidden = !on;
      button.setAttribute("aria-expanded", on ? "true" : "false");
    }

    // The button leaves the mouse for its place at once, without the slide between the bar and
    // the chat (data-jump drops the transition for two frames).
    function jump() {
      root.setAttribute("data-jump", "");
      var frame = window.requestAnimationFrame || function (fn) {
        return setTimeout(fn, 16);
      };
      frame(function () {
        frame(function () {
          root.removeAttribute("data-jump");
        });
      });
    }

    function centre(e) {
      var r = e.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    }

    function inside(e, x, y) {
      var r = e.getBoundingClientRect();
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
      // in the open chat and on the chat page a press is only the click that acts (below), never the pie
      if (ev.button !== 0 || open || onPage) return;
      press = { x: ev.clientX, y: ev.clientY, wasOpen: pieOpen() && pie.getAttribute("data-place") !== "cursor" };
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

    button.addEventListener("pointerup", function (ev) {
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
      if (dot) pick(dot.getAttribute("data-voice-feature"));
    });
    // the browser took the pointer (a scroll, a drag): the press picks nothing
    button.addEventListener("pointercancel", function () {
      press = null;
    });
    // the button is a link with an icon: Safari and Firefox would drag it natively on a
    // press-and-move and cancel the pointer before the release that picks a dot (on the button
    // itself: at rest it is in the bar, outside #voice)
    [root, button].forEach(function (e) {
      e.addEventListener("dragstart", function (ev) {
        if (!ev.defaultPrevented) ev.preventDefault();
      });
    });

    button.addEventListener("click", function (ev) {
      ev.preventDefault();
      var afterPress = pressHandled && ev.detail !== 0;
      pressHandled = false;
      if (open || onPage) {
        act();
        return;
      }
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
        pick(dot.getAttribute("data-voice-feature"));
      });
    });

    pie.addEventListener("keydown", function (ev) {
      var at = dots.indexOf(document.activeElement);
      if (at < 0) return;
      if (ev.key === "ArrowRight" || ev.key === "ArrowDown") {
        ev.preventDefault();
        dots[Math.min(at + 1, dots.length - 1)].focus();
      } else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") {
        ev.preventDefault();
        dots[Math.max(at - 1, 0)].focus();
      }
    });

    // a press anywhere else folds the dots, and brings a scrolled-back history down to the latest
    // two messages at once (the chat stays open)
    document.addEventListener("pointerdown", function (ev) {
      if (root.contains(ev.target) || button.contains(ev.target)) return;
      if (pieOpen()) showPie(false);
      if (expanded) expand(false);
    });

    function track(ev) {
      mouse = { x: ev.clientX, y: ev.clientY };
    }
    document.addEventListener("pointermove", track);
    document.addEventListener("mousemove", track);

    // ---- the keys: Q and Esc ------------------------------------------------------------------

    function isQ(ev) {
      return (ev.key === "q" || ev.key === "Q" || ev.code === "KeyQ") && !ev.ctrlKey && !ev.metaKey && !ev.altKey;
    }

    function paletteOpen() {
      return html.classList.contains("palette-open");
    }

    // Whether the page lets Q open the pie: the button is not under a pop-up or the palette.
    function available() {
      return !root.closest("[inert]") && !document.querySelector("dialog[open]") && !paletteOpen();
    }

    // The palette opening folds the pie and drops a held Q (R52); the chat's state is untouched.
    if (window.MutationObserver) {
      new MutationObserver(function () {
        if (!paletteOpen()) return;
        q = null;
        if (pieOpen()) showPie(false);
      }).observe(html, { attributes: true, attributeFilter: ["class"] });
    }

    // The pie's centre at the mouse, kept far enough from the window's edges for its dots.
    function atMouse() {
      var w = window.innerWidth || 0;
      var h = window.innerHeight || 0;
      var m = mouse || { x: w / 2, y: h / 2 };
      return {
        x: Math.round(Math.min(Math.max(m.x, MARGIN), Math.max(MARGIN, w - MARGIN))),
        y: Math.round(Math.min(Math.max(m.y, MARGIN), Math.max(MARGIN, h - MARGIN))),
      };
    }

    document.addEventListener("keydown", function (ev) {
      if (ev.key === "Escape") {
        if (pieOpen()) {
          ev.preventDefault();
          var wasInPie = pie.contains(document.activeElement);
          showPie(false);
          if (wasInPie) button.focus();
        } else if (open && root.contains(ev.target)) {
          ev.preventDefault();
          if (expanded) expand(false);
          else close();
        }
        return;
      }
      if (!isQ(ev)) return;
      if (q) {
        ev.preventDefault(); // the repeats of a held Q
        return;
      }
      if (ev.repeat || ev.defaultPrevented || typing(ev.target) || !available()) return;
      ev.preventDefault();
      var at = atMouse();
      q = { x: mouse ? mouse.x : at.x, y: mouse ? mouse.y : at.y, held: false };
      var held = q;
      setTimeout(function () {
        held.held = true;
      }, HOLD);
      showPie(true, at);
    });

    document.addEventListener("keyup", function (ev) {
      if (!q || !isQ(ev)) return;
      var was = q;
      q = null;
      ev.preventDefault();
      if (!pieOpen()) return;
      var m = mouse || { x: was.x, y: was.y };
      var moved = Math.abs(m.x - was.x) > MOVED || Math.abs(m.y - was.y) > MOVED;
      if (!was.held && !moved) return; // a tap: the dots stay for a click
      var dot = nearest(m.x, m.y);
      if (dot) pick(dot.getAttribute("data-voice-feature"));
    });

    // ---- the features ---------------------------------------------------------------------------

    function pick(feature) {
      // from Q's pie the button jumps to the chat, it does not fly from the bar
      var jumped = root.getAttribute("data-place") === "cursor";
      showPie(false);
      if (feature === "open") {
        save();
        window.location.assign("/");
      } else if (feature === "talk") {
        talk(jumped);
      } else {
        openChat("chat", { focus: true, jump: jumped });
      }
    }

    function talk(jumped) {
      if (!chat) {
        // the chat page: start or stop the loop (the button's icon follows)
        toggleListen(!listening);
        return;
      }
      if (open && mode === "talk" && listening) {
        toggleListen(false);
        setMode("chat");
        return;
      }
      openChat("talk", { jump: !!jumped });
      if (!listening) toggleListen(true);
    }

    function toggleListen(on) {
      listening = on;
      if (on && now) now = Object.assign({}, now, { starting: true });
      post(on ? "/voice/listen/start" : "/voice/listen/stop", new URLSearchParams())
        .catch(function (e) {
          failed(e.message);
        })
        .then(kick);
    }

    function setMode(m) {
      mode = m;
      if (compose) compose.hidden = false;
      save();
    }

    // Opens the chat in `m`; `how.focus` puts the focus in the composer, `how.restore` comes back
    // from the saved state (the button is in the chat already), `how.jump` from Q's pie (no FLIP).
    function openChat(m, how) {
      if (!chat) {
        var page = document.querySelector("[data-voice-page] textarea");
        if (page) page.focus();
        return;
      }
      var first = open || how.restore || how.jump ? null : measure();
      open = true;
      root.setAttribute("data-open", "");
      // the button is out of the bar: its slot goes and Search takes it (R17, task 358)
      if (slot) slot.setAttribute("data-open", "");
      seat(true, first);
      chat.hidden = false;
      setMode(m);
      drawBadge();
      drawButton();
      draw();
      placeTools();
      if (how.focus && field && m === "chat") field.focus();
      if (!how.restore) kick();
      save();
    }

    // ---- the button in the open chat, the draft and the pause ------------------------------------

    function activity() {
      return (now && now.activity) || "idle";
    }

    // The loop listens or talks, not paused: a click (or a keystroke) can pause it.
    function pausable() {
      var a = activity();
      return !!(now && now.listening) && (a === "listening" || a === "talking" || a === "thinking");
    }

    function hold(on) {
      return post(on ? "/voice/listen/pause" : "/voice/listen/resume", new URLSearchParams())
        .catch(function (e) {
          failed(e.message);
        })
        .then(kick);
    }

    // Mic mode (R25-R27, task 358): iter listen runs and is not paused, or a conversation's closing
    // ingest still runs after it stopped (R32). The composer then shows the agent's state in one
    // word in place of the text field; text mode (listen off or paused, no ingest) shows the field.
    function micMode() {
      return ingestOnly() || (!!(now && (now.listening || now.starting)) && activity() !== "paused");
    }

    // Only the closing ingest runs (R32): no loop to pause, the button starts one (task 422: the
    // ingest mode, data-mode "ingest").
    function ingestOnly() {
      return activity() === "ingesting" && !(now && (now.listening || now.starting));
    }

    // What the button does in the open chat and on the chat page: what its icon says. With a draft
    // it sends; with an empty composer it toggles the mode (R25): text mode → listening (paused →
    // resume, listen off → start it), mic mode → stop (the loop pauses). While only the closing
    // ingest runs (R32, task 422) there is no loop to stop and the detached ingest cannot be
    // stopped from here: the click starts listen, as in text mode (its icon is the mic).
    function act() {
      if (drafting && compose) {
        submit(compose);
      } else if (activity() === "paused") {
        hold(false);
      } else if (ingestOnly()) {
        toggleListen(true);
      } else if (micMode()) {
        hold(true);
      } else {
        toggleListen(true);
      }
    }

    // The composer's text changed: #voice[data-draft] follows it (the button shows send); the first
    // keystroke while the loop listens pauses it, clearing the draft resumes it.
    function drafted() {
      var was = drafting;
      drafting = !!field && field.value.trim() !== "";
      mark("data-draft", drafting);
      if (drafting && !was && pausable()) {
        pausedByTyping = true;
        hold(true);
      } else if (!drafting && was && pausedByTyping) {
        pausedByTyping = false;
        hold(false);
      }
      drawButton();
    }

    // What the button says it does (its label), in the open chat and on the chat page: by the mode
    // alone, as its icon (task 403, R4): a draft → send; text mode (listen off or paused) and the
    // ingest mode (only the closing ingest runs, task 422) → start listening; mic mode → stop
    // listening.
    function drawButton() {
      drawBadge();
      drawMode();
      if (!open && !onPage) return;
      var stop = micMode() && !ingestOnly();
      var words = drafting ? "Send the message" : stop ? "Stop listening" : "Start listening";
      button.setAttribute("aria-label", words);
      button.setAttribute("title", words);
    }

    // ---- mic mode: the state word ------------------------------------------------------------------

    // The agent's state while it lasts, one wording wherever it shows (task 403, R7).
    var WORDS = { listening: "Listening…", thinking: "Thinking…", talking: "Speaking…", ingesting: "Ingesting…" };

    function part(name) {
      return compose ? compose.querySelector("[data-voice-" + name + "]") : null;
    }

    // The text field's box: the field itself, or its wrapper in the form (the chat page's).
    function fieldBox() {
      if (!field) return null;
      return field.parentNode && field.parentNode !== compose ? field.parentNode : field;
    }

    // Shows the composer in the mode the mic is in (only in the open chat and on the chat page):
    // #voice's data-mode ("text", "mic", or "ingest" while only the closing ingest runs, task 422)
    // picks the button's icon (voice.css); in mic and ingest mode the form says data-mic (the
    // sheet drops the field's look) and the state word takes the field's place, a status that takes
    // no focus (task 403, R6).
    function drawMode() {
      var mic = (open || onPage) && micMode();
      var box = fieldBox();
      var word = part("state");
      var m = !mic ? "text" : ingestOnly() ? "ingest" : "mic";
      if (root.getAttribute("data-mode") !== m) root.setAttribute("data-mode", m);
      if (compose) {
        if (mic) compose.setAttribute("data-mic", "");
        else compose.removeAttribute("data-mic");
      }
      if (box) box.hidden = mic;
      if (word) {
        word.hidden = !mic;
        var words = hearing() && heard ? heard : "";
        var w = !mic ? "" : words || WORDS[activity()] || WORDS.listening;
        if (word.textContent !== w) word.textContent = w;
        if (words) word.setAttribute("data-heard", "");
        else word.removeAttribute("data-heard");
      }
      pollHeard();
    }

    // ---- mic mode: the words heard so far (task 357) ------------------------------------------------

    // The words heard are shown, and polled, only while the loop listens in mic mode with the
    // composer shown: the open chat or the chat page, the page in view.
    function hearing() {
      return (open || onPage) && micMode() && !ingestOnly() && activity() === "listening" && !document.hidden;
    }

    // Polls /voice/heard every HEARD_EVERY while hearing(), and stops (forgetting the words) when
    // that ends; drawMode calls it on every change, so it starts again by itself.
    function pollHeard() {
      if (!hearing()) {
        if (heardTimer) {
          clearTimeout(heardTimer);
          heardTimer = null;
          heardRound++;
        }
        heard = "";
        return;
      }
      if (heardTimer) return;
      var r = ++heardRound;
      heardTimer = setTimeout(function () {
        getJson("/voice/heard")
          .then(function (answer) {
            if (r === heardRound) heard = String((answer && answer.text) || "").trim();
          })
          .catch(function () {
            // the next poll tries again
          })
          .then(function () {
            if (r !== heardRound) return;
            heardTimer = null;
            drawMode();
          });
      }, HEARD_EVERY);
    }

    // The saved chat's draft, sent from the chat page, is not given back to the bottom chat.
    function forgetDraft() {
      var k = saved();
      if (!k || !k.draft) return;
      k.draft = "";
      try {
        window.sessionStorage.setItem(KEY, JSON.stringify(k));
      } catch (e) {
        // no storage: nothing was kept
      }
    }

    function close() {
      if (!chat) return;
      // the mic is off whenever the chat is closed (R66), however the loop was started
      if (listening) toggleListen(false);
      var first = open ? measure() : null;
      open = false;
      expand(false);
      chat.hidden = true;
      root.removeAttribute("data-open");
      if (slot) slot.removeAttribute("data-open");
      html.classList.remove(EARLY);
      seat(false, first);
      showPie(false);
      button.setAttribute("title", title);
      drawBadge();
      drawMode();
      save();
      button.focus();
      kick();
    }

    if (closer) closer.addEventListener("click", close);
    // the full chat page keeps the chat as it is, draft and all (R32); the link goes on
    if (maximizer) maximizer.addEventListener("click", save);

    // ---- scrolling back ---------------------------------------------------------------------------

    function expand(on) {
      if (!chat || expanded === on) return;
      expanded = on;
      chat.toggleAttribute("data-expanded", on);
      draw();
      placeTools();
      if (on) {
        toBottom();
        // a half page the open conversation does not fill asks for older ones at once
        if (older !== null && !overflows()) loadOlder();
      }
      save();
    }

    function toBottom() {
      [chat, list].forEach(function (s) {
        if (s.scrollHeight != null) s.scrollTop = s.scrollHeight;
      });
    }

    // Whether the scroll-back overflows, so a scroll can ask for older conversations.
    function overflows() {
      return [chat, list].some(function (s) {
        return s.scrollHeight > s.clientHeight;
      });
    }

    // Loads the first history page, or the one older than the last loaded, and puts it above what
    // shows with the scroll moved by its height, so the same message stays in view.
    function loadOlder() {
      if (loading || older === null) return;
      loading = true;
      var url = "/voice/history" + (older ? "?before=" + encodeURIComponent(older) : "");
      var grew = false;
      getJson(url)
        .then(function (page) {
          var before = list.scrollHeight || 0;
          history = history.concat(page.conversations || []);
          older = page.before || null;
          draw();
          var after = list.scrollHeight || 0;
          grew = after > before;
          if (grew) list.scrollTop = (list.scrollTop || 0) + (after - before);
        })
        .catch(function (e) {
          older = null;
          failed("The older conversations did not load: " + e.message);
        })
        .then(function () {
          loading = false;
          // fill a half page the history does not reach yet, but only while each page makes the
          // list taller: a list that does not grow would ask for every page at once (R35)
          if (expanded && older && grew && !overflows()) loadOlder();
        });
    }

    // The expanded list scrolls natively (no wheel or touch is prevented once expanded); older
    // conversations load while the reader is still a list's height from the top, so the scroll
    // rarely meets the top. A list that does not overflow asks for nothing (R35).
    function scrolled(ev) {
      placeTools();
      if (!expanded || loading || older === null || !overflows()) return;
      var s = ev.currentTarget || list;
      if ((s.scrollTop || 0) <= (s.clientHeight || 0)) loadOlder();
    }

    if (chat) {
      chat.addEventListener("scroll", scrolled);
      list.addEventListener("scroll", scrolled);
      chat.addEventListener(
        "wheel",
        function (ev) {
          if (!expanded && ev.deltaY < 0) {
            ev.preventDefault();
            expand(true);
          }
        },
        { passive: false }
      );
      var touchY = null;
      chat.addEventListener(
        "touchstart",
        function (ev) {
          var t = ev.touches && ev.touches[0];
          touchY = t ? t.clientY : null;
        },
        { passive: true }
      );
      chat.addEventListener(
        "touchmove",
        function (ev) {
          var t = ev.touches && ev.touches[0];
          if (expanded || touchY === null || !t) return;
          if (t.clientY - touchY > DRAG_DOWN) {
            touchY = null;
            expand(true);
          }
        },
        { passive: true }
      );
      chat.addEventListener("touchend", function () {
        touchY = null;
      });
    }

    // ---- drawing ------------------------------------------------------------------------------------

    function conversation() {
      return now && now.conversation && now.conversation.lines ? now.conversation : null;
    }

    // The latest line of each side, in the order they were said.
    function latest(lines) {
      var user = -1;
      var iter = -1;
      lines.forEach(function (l, i) {
        if (l.who === "iter") iter = i;
        else user = i;
      });
      return lines.filter(function (l, i) {
        return i === user || i === iter;
      });
    }

    function draw() {
      if (!list) return;
      var c = conversation();
      var key = JSON.stringify([expanded, c, expanded ? history.length : 0]);
      if (key === shown) return;
      shown = key;
      var items = [];
      if (expanded) {
        history
          .slice()
          .reverse()
          .forEach(function (h) {
            if (!c || h.id !== c.id) items = items.concat(conversationItems(h));
          });
        if (c) items = items.concat(conversationItems(c));
        if (!items.length && older === null) items.push(el("li", "voice-quiet", "No conversations yet."));
      } else if (c) {
        items = latest(c.lines).map(bubble);
      }
      list.replaceChildren.apply(list, items);
      if (fromBottom !== null && list.scrollHeight != null) {
        list.scrollTop = Math.max(0, list.scrollHeight - fromBottom);
        if (history.length || older === null) fromBottom = null;
      } else if (!expanded) {
        toBottom();
      }
      placeTools();
    }

    // The × and maximize sit on the row of the user's latest message, left of it, their top level
    // with its top (R41); with no user message on the first row; expanded at the list's top. The
    // CSS place (the chat's top) stays while nothing is drawn.
    function placeTools() {
      if (!tools || !open) return;
      var target = list;
      if (!expanded) {
        var users = list.querySelectorAll(".voice-bubble.user");
        target = users.length ? users[users.length - 1] : list.querySelector(".voice-bubble");
      }
      if (!target || !target.getBoundingClientRect) {
        tools.style.removeProperty("top");
        return;
      }
      var top = target.getBoundingClientRect().top - chat.getBoundingClientRect().top;
      tools.style.top = Math.round(Math.max(0, top)) + "px";
    }

    // iter listen's last log line tells of the closing ingest into the wiki.
    function ingesting(n) {
      return !n.listening && !!n.log && /\bingesting\b/i.test(n.log);
    }

    // A log line that is an error (not the closing ingest's line).
    function logError(n) {
      if (n.listening || !n.log || ingesting(n)) return null;
      return /^\s*error\b|\berror:/i.test(n.log) ? n.log : null;
    }

    // An error from /voice/now (a failed typed turn, or listen's) is a toast, once per distinct
    // error however many polls bring it again (R61); the last one toasted is kept across pages.
    function toastError(n) {
      var error = n.error || logError(n);
      if (!error) {
        if (toasted) {
          toasted = null;
          save();
        }
        return;
      }
      if (error === toasted) return;
      toasted = error;
      failed(error);
      save();
    }

    function drawBadge() {
      var waiting = (now && now.waiting) | 0;
      var words = waiting === 1 ? "1 agent waiting" : waiting + " agents waiting";
      // a dot, no number (R43): the count is in the button's label
      if (badge) badge.hidden = !waiting || open || onPage;
      if (!open && !onPage) button.setAttribute("aria-label", waiting ? label + ", " + words : label);
    }

    function render(answer) {
      now = answer || {};
      listening = !!now.listening || !!now.starting;
      mark("data-activity", now.activity || "idle");
      drawBadge();
      drawButton();
      toastError(now);
      draw();
      if (page) page.render(now);
    }

    // ---- polling ------------------------------------------------------------------------------------

    var inFlight = null;
    var timer = null;
    var round = 0;

    function refresh() {
      if (inFlight) return inFlight;
      if (document.hidden) return Promise.resolve();
      inFlight = getJson("/voice/now")
        .then(render)
        .catch(function () {
          // the next poll tries again
        })
        .then(function () {
          inFlight = null;
        });
      return inFlight;
    }

    function wait(r) {
      clearTimeout(timer);
      timer = setTimeout(
        function () {
          refresh().then(function () {
            if (r === round) wait(r);
          });
        },
        open || listening || page ? FAST : SLOW
      );
    }

    // Asks now, then polls at the pace the new state needs.
    function kick() {
      var r = ++round;
      clearTimeout(timer);
      refresh().then(function () {
        if (r === round) wait(r);
      });
    }

    document.addEventListener("visibilitychange", function () {
      if (!document.hidden) kick();
    });

    // ---- the composer ---------------------------------------------------------------------------

    // Sends a form's text without leaving the page; `sent` (if any) runs once the text is posted,
    // and `cleared` as soon as the field is emptied.
    function sender(form, text, cleared, sent) {
      return function (ev) {
        ev.preventDefault();
        var f = text();
        var value = f ? f.value.trim() : "";
        if (!value) return;
        f.value = "";
        if (cleared) cleared();
        save();
        post(form.getAttribute("action") || "/voice/send", new URLSearchParams({ text: value }))
          .then(sent)
          .then(kick)
          .catch(function (e) {
            if (f && !f.value) f.value = value;
            failed(e.message);
          });
      };
    }

    function submit(form) {
      if (form.requestSubmit) form.requestSubmit();
      else form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    }

    // Enter sends, Shift+Enter is a new line.
    function enterSends(form, f) {
      f.addEventListener("keydown", function (ev) {
        if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) {
          ev.preventDefault();
          submit(form);
        }
      });
    }

    var resumeAfter = false; // the loop typing paused resumes once the text reached it

    // Binds the composer (the bottom chat's, or the chat page's form): sent by a submit and Enter,
    // its text followed as a draft. A form is armed once (data-armed): on the chat page a live swap
    // brings a fresh form, armed again on iter:live (armPage), while the armed one is left alone.
    function armComposer() {
      if (!compose || compose.dataset.armed) return;
      compose.dataset.armed = "1";
      compose.addEventListener(
        "submit",
        sender(
          compose,
          function () {
            return field;
          },
          function () {
            resumeAfter = pausedByTyping;
            pausedByTyping = false;
            drafted();
            if (onPage) forgetDraft();
          },
          function () {
            if (resumeAfter) {
              resumeAfter = false;
              return hold(false);
            }
          }
        )
      );
      if (field) {
        enterSends(compose, field);
        field.addEventListener("input", function () {
          drafted();
          save();
        });
      }
    }
    armComposer();

    window.addEventListener("pagehide", save);
    window.addEventListener("resize", placeTools);

    // ---- the chat page ---------------------------------------------------------------------------

    var page = voicePage();
    if (onPage) document.addEventListener("iter:live", armPage);

    // A live swap of <main> (live.js, task 424) put a fresh section, log and composer in place of
    // those of the load: the composer is armed (once: data-armed), the page reads its log again,
    // and both are drawn as the state stands (the mic's mode, the draft, the open conversation).
    // live.js holds the swap while the composer is edited or focused; a draft the script put in it
    // (the bottom chat's, carried over) goes on to the fresh field.
    function armPage() {
      var form = document.querySelector("form[data-voice-page-send]");
      if (!form) return;
      var was = field;
      compose = form;
      field = form.querySelector("textarea");
      if (field && was && was !== field && was.value && !field.value) field.value = was.value;
      armComposer();
      if (page) page.arm();
      drafted();
      if (page && now) page.render(now);
    }

    function voicePage() {
      var main, log, newest, day;
      var drawn = null; // what the open conversation showed last
      // The page's section and log, read at load and again after a live swap (task 424).
      function find() {
        main = document.querySelector("[data-voice-page]");
        log = main && main.querySelector("[data-voice-log]");
        newest = !!main && !main.hasAttribute("data-voice-before");
        day = main && main.getAttribute("data-voice-day"); // the day shown; none on the empty /
        drawn = null;
      }
      find();
      if (!main) return null;
      var form = main.querySelector("form[data-voice-page-send]");
      var reloaded = reloadMark(); // the last reload for a later day's conversation (task 372)
      // the form is the composer (sent by the button and Enter, above); after a reload for a later
      // day's conversation it is as it was (its draft and focus); else the bottom chat's unsent
      // draft comes along (its maximize, R32), and goes once sent here (forgetDraft)
      if (form && field) {
        var kept = saved();
        var back = reloaded && typeof reloaded.draft === "string";
        if (back) field.value = reloaded.draft;
        else if (!field.value && kept && kept.draft) field.value = kept.draft;
        drafted();
        if (back && reloaded.focus) field.focus();
        // given back once: the id stays, against a second reload for the same conversation
        if (reloaded && (back || reloaded.focus)) setReloadMark({ id: reloaded.id });
      }
      function reloadMark() {
        try {
          var raw = window.sessionStorage.getItem(RELOAD);
          return raw ? JSON.parse(raw) : null;
        } catch (e) {
          return null;
        }
      }
      function setReloadMark(m) {
        try {
          window.sessionStorage.setItem(RELOAD, JSON.stringify(m));
          return true;
        } catch (e) {
          return false; // no storage: no reload either, it could not be told from a loop
        }
      }
      // The open conversation is of a later day than the page's (or the page has none): the page
      // reloads once for it, the composer kept, so the server shows it under Today (task 372).
      function later(c) {
        var of = String(c.started || c.id).slice(0, 10);
        if (day && !(of > day)) return;
        if (reloaded && reloaded.id === c.id) return;
        reloaded = { id: c.id, draft: field ? field.value : "", focus: !!field && document.activeElement === field };
        if (setReloadMark(reloaded)) window.location.replace(window.location.href);
      }
      // The log's newest item (a bubble).
      function last() {
        if (!log) return null;
        var items = log.querySelectorAll(".voice-bubble");
        return items.length ? items[items.length - 1] : null;
      }
      // Brings the newest item into view above the sticky composer (its scroll-margin-bottom),
      // never the end of the document, where the site footer is.
      function showNewest() {
        var x = last();
        if (x && x.scrollIntoView) x.scrollIntoView({ block: "end" });
      }
      // Whether the newest item shows (the reader follows the end of the conversation).
      function newestShows() {
        var x = last();
        if (!x || !x.getBoundingClientRect) return true;
        return x.getBoundingClientRect().bottom <= (window.innerHeight || 0) + 8;
      }
      if (newest) showNewest();
      return {
        // after a live swap: the fresh section and log, the open conversation drawn into it again
        arm: find,
        // the open conversation as it goes on: its bubbles replace the page's copy of it, or join
        // the page when it is new (only on the newest page)
        render: function (n) {
          var c = n.conversation;
          if (!newest || !log || !c || !c.lines) return;
          // only a conversation of the page's day is drawn here (task 372)
          if (!day || String(c.started || c.id).slice(0, 10) !== day) return later(c);
          var key = JSON.stringify(c);
          if (key === drawn) return;
          drawn = key;
          var head = log.querySelector('[data-voice-conversation="' + (window.CSS && CSS.escape ? CSS.escape(c.id) : c.id) + '"]');
          var atEnd = newestShows();
          if (head) {
            var x = head.nextSibling;
            while (x) {
              var next = x.nextSibling;
              log.removeChild(x);
              x = next;
            }
          } else {
            log.appendChild(heading(c, true));
          }
          c.lines.forEach(function (l) {
            log.appendChild(bubble(l));
          });
          if (atEnd) showNewest();
          // the log holds what it drew: chat.js gives a new session its tick (task 371)
          document.dispatchEvent(new CustomEvent("iter:voice-drawn"));
        },
      };
    }

    // ---- at load ----------------------------------------------------------------------------------

    var state = chat && !covered() ? saved() : null;
    if (state && state.open) {
      if (field && typeof state.draft === "string") {
        field.value = state.draft;
        drafting = field.value.trim() !== "";
        mark("data-draft", drafting);
      }
      if (typeof state.fromBottom === "number") fromBottom = state.fromBottom;
      // Back after a navigation: the button is already in the chat, so it lands there without
      // replaying the slide from the bar (R48).
      jump();
      openChat(state.mode === "talk" ? "talk" : "chat", { restore: true, focus: !!state.focus });
      if (state.expanded) expand(true);
    } else {
      // the chat is closed (or under a pop-up): the button rests in the bar, and the early mark of
      // an open chat goes
      html.classList.remove(EARLY);
      if (chat) setMode("chat");
      if (!onPage) seat(false, null);
    }
    mark("data-activity", root.getAttribute("data-activity") || "idle");
    drawButton();
    kick();
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
