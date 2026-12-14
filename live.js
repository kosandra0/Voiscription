/* Live parts of the Voiscription website: the totals, the leaderboard and the moving preview.
   The numbers come from the public cloud database through two read-only functions (leaderboard, site_totals). They hold only
   a display name, words and minutes, and totals. The key below is the public, read-only one: the app holds the same. */
(function () {
  "use strict";
  var API = "https://cysgsjcpfpikgytptscr.supabase.co/rest/v1/rpc/";
  var KEY = "sb_publishable_xZHHd7Xc4cfcJLh5eTdKbg_3fASVBva";
  var EVERY = 30000;
  var reduced = window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches;
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };

  function rpc(name, body) {
    return fetch(API + name, {
      method: "POST",
      headers: { apikey: KEY, "Content-Type": "application/json" },
      body: JSON.stringify(body || {}),
    }).then(function (r) { if (!r.ok) throw new Error(String(r.status)); return r.json(); });
  }
  function nf(n) { return Math.round(n).toLocaleString("en-US"); }
  function span(min) {
    min = Math.round(min);
    var h = Math.floor(min / 60), m = min % 60;
    return h ? h.toLocaleString("en-US") + " h " + (m < 10 ? "0" : "") + m + " min" : m + " min";
  }
  function clock() { var d = new Date(); return d.toLocaleTimeString("en-GB"); }

  // A number that glides from where it was to where it is now.
  function glide(el, from, to, ms, fmt) {
    if (el._glide) cancelAnimationFrame(el._glide);
    if (reduced || from === to) { el.textContent = fmt(to); return; }
    var t0 = performance.now();
    (function step(t) {
      var p = Math.min(1, (t - t0) / ms), e = 1 - Math.pow(1 - p, 3);
      el.textContent = fmt(from + (to - from) * e);
      if (p < 1) el._glide = requestAnimationFrame(step);
    })(t0);
  }
  function whenSeen(el, then) {
    if (!("IntersectionObserver" in window)) return then();
    var o = new IntersectionObserver(function (es) { if (es[0].isIntersecting) { o.disconnect(); then(); } }, { threshold: 0.35 });
    o.observe(el);
  }

  /* ---------- totals ---------- */
  var box = $("#spoken");
  var shown = { people: 0, words: 0, minutes: 0 }, seen = false;
  function showTotals(t) {
    var to = { people: +t.people || 0, words: +t.words || 0, minutes: +t.minutes || 0 };
    var go = function (ms) {
      glide($("#sp-people"), shown.people, to.people, ms, nf);
      glide($("#sp-words"), shown.words, to.words, ms, nf);
      glide($("#sp-time"), shown.minutes, to.minutes, ms, span);
      shown = to;
    };
    box.hidden = false;
    $("#spoken-when").textContent = "Updated " + clock();
    if (seen) return go(2200);
    seen = true;
    whenSeen(box, function () { go(2800); });
  }

  /* ---------- leaderboard ---------- */
  var list = $("#board-list"), last = "";
  function renderBoard(rows) {
    var key = JSON.stringify(rows);
    $("#board-when").textContent = "Updated " + clock();
    if (key === last) return;
    var first = last === "";
    last = key;
    list.textContent = "";
    if (!rows.length) {
      var empty = document.createElement("li");
      empty.className = "board-empty";
      empty.textContent = "Nobody is on the board yet. Be the first: sign in, turn on cloud sync and set your display name in the app.";
      list.appendChild(empty);
      return;
    }
    rows.forEach(function (r, i) {
      var li = document.createElement("li");
      li.className = "board-row" + (r.rank <= 3 ? " top" + r.rank : "");
      li.style.setProperty("--i", first ? i : 0);
      var rank = document.createElement("span"); rank.className = "board-rank"; rank.textContent = r.rank;
      var name = document.createElement("span"); name.className = "board-name"; name.textContent = r.name;
      var words = document.createElement("span"); words.className = "board-num";
      var wb = document.createElement("b"); wb.textContent = nf(r.words);
      var ws = document.createElement("small"); ws.textContent = "words";
      words.appendChild(wb); words.appendChild(ws);
      var time = document.createElement("span"); time.className = "board-num time";
      var tb = document.createElement("b"); tb.textContent = span(r.minutes);
      var ts = document.createElement("small"); ts.textContent = "dictating";
      time.appendChild(tb); time.appendChild(ts);
      li.appendChild(rank); li.appendChild(name); li.appendChild(words); li.appendChild(time);
      list.appendChild(li);
    });
  }
  function failBoard() {
    $("#board-when").textContent = "Not reachable";
    if (last === "") {
      list.textContent = "";
      var li = document.createElement("li");
      li.className = "board-empty";
      li.textContent = "The leaderboard could not be loaded right now. It will try again in a moment.";
      list.appendChild(li);
    }
  }

  function refresh() {
    rpc("site_totals").then(function (t) { if (t && t[0]) showTotals(t[0]); }).catch(function () {});
    rpc("leaderboard", { max_rows: 20 }).then(renderBoard).catch(failBoard);
  }
  if (window.fetch && box) {
    refresh();
    setInterval(function () { if (document.visibilityState === "visible") refresh(); }, EVERY);
    document.addEventListener("visibilitychange", function () { if (document.visibilityState === "visible") refresh(); });
  }

  /* ---------- the preview lives ---------- */
  var mic = $(".mic");
  if (mic && !reduced) {
    var bars = document.createElement("div");
    bars.className = "bars";
    bars.setAttribute("aria-hidden", "true");
    for (var k = 0; k < 13; k++) { var b = document.createElement("i"); b.style.setProperty("--k", k); bars.appendChild(b); }
    mic.appendChild(bars);
  }

  var stats = $$(".mstats b"), tick = 0, rows = 0, rowTimer = 0;
  var WORDS = 4820, DOCS = 38;
  function dashboard(on) {
    clearInterval(tick);
    if (!stats.length || reduced) return;
    if (!on) return;
    var w = WORDS - 140, d = DOCS - 4;
    stats[0].textContent = nf(w); stats[2].textContent = String(d);
    // the figures climb while the screen is shown, like a day of dictating
    tick = setInterval(function () {
      w += 7 + Math.floor(Math.random() * 18);
      if (w > WORDS + 400) { w = WORDS - 140; d = DOCS - 4; }
      if (Math.random() < 0.22) d += 1;
      stats[0].textContent = nf(w); stats[2].textContent = String(d);
    }, 700);
  }

  var SAMPLE = [
    ["Standup notes, Tuesday", "Voice typing · English · Enhanced"],
    ["Interview, part two", "File · Speaker 1, Speaker 2"],
    ["Dictation, 09:42", "Voice typing · Hindi · English"],
    ["Lecture 5: genetics", "Recording · English · Summary"],
    ["Voice note for Dad", "Voice typing · Bengali"],
    ["Podcast episode 12", "File · English · Subtitles"],
  ];
  function library(on) {
    clearInterval(rowTimer);
    var mrow = $(".mrow");
    if (!on || !mrow || reduced) return;
    rowTimer = setInterval(function () {
      var s = SAMPLE[rows++ % SAMPLE.length], d = document.createElement("div"), t = document.createElement("b");
      d.className = "fresh";
      t.textContent = s[0];
      d.appendChild(t);
      d.appendChild(document.createTextNode(s[1]));
      mrow.insertBefore(d, mrow.firstChild);
      while (mrow.children.length > 4) mrow.removeChild(mrow.lastChild);
    }, 2400);
  }
  document.addEventListener("mockslide", function (e) {
    dashboard(e.detail === 0);
    library(e.detail === 2);
  });
  dashboard(true);
})();
