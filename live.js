/* Live parts of the Voiscription website: the totals, the leaderboard and the moving preview.
   The numbers come from the public cloud database through two read-only functions (leaderboard, site_totals). They hold only
   a display name, words and minutes, and totals. The key below is the public, read-only one: the app holds the same. */
(function () {
  "use strict";
  var API = "https://cysgsjcpfpikgytptscr.supabase.co/rest/v1/rpc/";
  var KEY = "sb_publishable_xZHHd7Xc4cfcJLh5eTdKbg_3fASVBva";
  var EVERY = 15000;
  var reduced = window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches;
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };

  function rpc(name, body) {
    return fetch(API + name, {
      method: "POST",
      cache: "no-store",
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
  // "Updated 7 s ago": counts up every second, and each change slides the old text up and the new one in from below.
  var ages = [];
  function ageText(s) {
    var p = function (n) { return (n < 10 ? "0" : "") + n; };
    return p(Math.floor(s / 3600)) + ":" + p(Math.floor(s / 60) % 60) + ":" + p(s % 60);
  }
  function ager(el) {
    var a = { el: el, at: 0, shown: "", failed: false };
    el.textContent = "";
    var pre = document.createElement("span"); pre.textContent = "Updated ";
    var val = document.createElement("span"); val.className = "age-val";
    var post = document.createElement("span"); post.textContent = " ago";
    a.pre = pre; a.post = post; a.val = val;
    el.appendChild(pre); el.appendChild(val); el.appendChild(post);
    a.slots = [];
    // Only the characters that changed slide: the old one goes up, the new one comes in from below.
    a.show = function (text, slide) {
      if (text === a.shown) return;
      var same = a.shown.length === text.length;
      if (!same) { val.textContent = ""; a.slots = []; }
      for (var k = 0; k < text.length; k++) {
        var ch = text.charAt(k), slot = a.slots[k];
        if (!slot) {
          slot = document.createElement("span"); slot.className = "age-ch";
          slot.appendChild(document.createElement("span")).className = "age-in";
          slot.firstChild.textContent = ch;
          val.appendChild(slot); a.slots[k] = slot; continue;
        }
        if (slot.lastChild.textContent === ch) continue;
        var fresh = document.createElement("span"), old = slot.lastChild;
        fresh.textContent = ch;
        if (slide && !reduced) {
          fresh.className = "age-in"; old.className = "age-out";
          slot.appendChild(fresh);
          (function (o) { setTimeout(function () { if (o.parentNode) o.parentNode.removeChild(o); }, 520); })(old);
        } else { slot.textContent = ""; slot.appendChild(fresh); }
      }
      a.shown = text;
    };
    a.stamp = function () { a.at = Date.now(); a.failed = false; pre.hidden = post.hidden = false; a.tick(false); };
    a.fail = function () { a.failed = true; pre.hidden = post.hidden = true; val.textContent = "Not reachable"; a.slots = []; a.shown = ""; };
    a.tick = function (slide) {
      if (!a.at || a.failed) return;
      a.show(ageText(Math.max(0, Math.floor((Date.now() - a.at) / 1000))), slide !== false);
    };
    el.setAttribute("aria-label", "Time since the numbers were fetched");
    ages.push(a);
    return a;
  }
  setInterval(function () { ages.forEach(function (a) { a.tick(true); }); }, 1000);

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
  var spokenAge = ager($("#spoken-when")), boardAge = ager($("#board-when"));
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
    spokenAge.stamp();
    if (seen) return go(2200);
    seen = true;
    whenSeen(box, function () { go(2800); });
  }

  /* ---------- leaderboard ---------- */
  var list = $("#board-list"), last = "";
  var pics = {};   // fingerprint -> picture address, fetched once and kept until the person changes the picture
  var PIC = /^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+\/=]+$/;
  function avatar(r) {
    var a = document.createElement("span");
    a.className = "board-avatar";
    a.textContent = (Array.from(r.name)[0] || "?").toUpperCase();
    if (r.pic) {
      var apply = function (src) {
        if (typeof src !== "string" || src.length > 60000 || !PIC.test(src)) return;
        var img = new Image();
        img.alt = ""; img.decoding = "async"; img.src = src;
        img.onload = function () { a.textContent = ""; a.appendChild(img); a.classList.add("has-pic"); };
      };
      if (pics[r.pic]) apply(pics[r.pic]);
      else rpc("leaderboard_picture", { fingerprint: r.pic }).then(function (s) { if (s) { pics[r.pic] = s; apply(s); } }).catch(function () {});
    }
    return a;
  }
  function cell(cls, big, small) {
    var c = document.createElement("span"); c.className = cls;
    var b = document.createElement("b"); b.textContent = big; c.appendChild(b);
    return c;
  }
  function renderBoard(rows) {
    var key = JSON.stringify(rows);
    boardAge.stamp();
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
    var top = Math.max.apply(null, rows.map(function (r) { return +r.words || 0; })) || 1;
    rows.forEach(function (r, i) {
      var li = document.createElement("li");
      li.className = "board-row" + (r.rank <= 3 ? " top" + r.rank : "");
      li.style.setProperty("--i", first ? i : 0);
      var rank = document.createElement("span"); rank.className = "board-rank"; rank.textContent = r.rank;
      var who = document.createElement("span"); who.className = "board-who";
      var name = document.createElement("span"); name.className = "board-name"; name.textContent = r.name; name.title = r.name;
      var names = document.createElement("span"); names.className = "board-names";
      var bar = document.createElement("span"); bar.className = "board-bar"; bar.setAttribute("aria-hidden", "true");
      var fill = document.createElement("i"); fill.style.setProperty("--share", Math.max(0.03, Math.min(1, (+r.words || 0) / top)));
      bar.appendChild(fill); names.appendChild(name); names.appendChild(bar);
      who.appendChild(avatar(r)); who.appendChild(names);
      li.appendChild(rank); li.appendChild(who);
      li.appendChild(cell("board-num", nf(r.words)));
      li.appendChild(cell("board-num time", span(r.minutes)));
      list.appendChild(li);
    });
  }
  function failBoard() {
    boardAge.fail();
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
