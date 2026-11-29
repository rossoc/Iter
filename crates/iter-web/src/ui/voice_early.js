// The open chat before the first paint (task 351, R53). Loaded synchronously at the top of every
// page's <body>, before #voice is parsed: when the chat was open on the last page (sessionStorage
// `iter.voice`, kept by voice.js), it puts `voice-open` on <html>, so voice.css places the AI button
// in the chat from the first frame, with no slide and nothing in the bar moving. voice.js takes it
// off once the chat is closed, or when a pop-up covers the page.
(function () {
  "use strict";
  try {
    var saved = JSON.parse(window.sessionStorage.getItem("iter.voice") || "null");
    if (saved && saved.open === true) document.documentElement.classList.add("voice-open");
  } catch (e) {
    // no storage, or a broken saved chat: the page starts with the chat closed
  }
})();
