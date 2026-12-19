/* Voiscription website behaviour. Plain JavaScript, no libraries, no cookies, no analytics. The page asks GitHub for the
   newest version, and (live.js) asks the cloud database for the public totals and the leaderboard. */
(function () {
  "use strict";
  var reduced = window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches;
  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };
  var REPO = "kosandra0/Voiscription";

  /* ---------- header: solid after scrolling, progress bar, back to top ---------- */
  var top = $("#top"), bar = $("#progress"), toTop = $("#to-top");
  function onScroll() {
    var y = window.scrollY, max = document.documentElement.scrollHeight - innerHeight;
    top.classList.toggle("solid", y > 24);
    toTop.classList.toggle("show", y > 700);
    bar.style.transform = "scaleX(" + (max > 0 ? Math.min(1, y / max) : 0) + ")";
  }
  addEventListener("scroll", onScroll, { passive: true });
  onScroll();
  toTop.addEventListener("click", function () { scrollTo({ top: 0, behavior: reduced ? "auto" : "smooth" }); });

  /* ---------- mobile menu ---------- */
  var burger = $("#burger"), menu = $("#menu");
  burger.addEventListener("click", function () {
    var open = menu.classList.toggle("open");
    burger.setAttribute("aria-expanded", String(open));
  });
  $$("#menu a").forEach(function (a) { a.addEventListener("click", function () { menu.classList.remove("open"); burger.setAttribute("aria-expanded", "false"); }); });

  /* ---------- menu highlight glides to the section being read ---------- */
  var pill = $("#pill"), links = $$("#menu a[href^='#']").filter(function (a) { return !a.classList.contains("btn"); });
  function movePill(a) {
    if (!a) { pill.style.opacity = "0"; return; }
    pill.style.opacity = "1";
    pill.style.width = a.offsetWidth + "px";
    pill.style.transform = "translateX(" + a.offsetLeft + "px)";
    if (!pill.classList.contains("ready")) requestAnimationFrame(function () { requestAnimationFrame(function () { pill.classList.add("ready"); }); });
  }
  var current = null;
  function setActive(id) {
    var a = links.filter(function (l) { return l.getAttribute("href") === "#" + id; })[0] || null;
    if (a === current) return;
    current = a;
    links.forEach(function (l) { l.classList.toggle("on", l === a); });
    movePill(a);
  }
  var sections = ["features", "uses", "how", "preview", "why", "leaderboard", "versions", "download", "developer", "faq"].map(function (id) { return document.getElementById(id); }).filter(Boolean);
  var alias = { uses: "features", how: "features", faq: "developer" };
  function trackSection() {
    var line = innerHeight * 0.35, found = "";
    sections.forEach(function (s) { if (s.getBoundingClientRect().top <= line) found = s.id; });
    setActive(alias[found] || found);
  }
  addEventListener("scroll", trackSection, { passive: true });
  addEventListener("resize", function () { movePill(current); });
  trackSection();

  /* ---------- reveal on scroll ---------- */
  var reveal = $$("[data-reveal]");
  if ("IntersectionObserver" in window && !reduced) {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) { if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); } });
    }, { threshold: 0.12, rootMargin: "0px 0px -6% 0px" });
    reveal.forEach(function (el) { io.observe(el); });
  } else {
    reveal.forEach(function (el) { el.classList.add("in"); });
  }

  /* ---------- count-up numbers ---------- */
  var counters = $$("[data-count]");
  function count(el) {
    var to = +el.getAttribute("data-count"), t0 = performance.now(), dur = 1400;
    if (reduced || !to) { el.textContent = to; return; }
    (function step(t) {
      var p = Math.min(1, (t - t0) / dur), e = 1 - Math.pow(1 - p, 3);
      el.textContent = Math.round(to * e);
      if (p < 1) requestAnimationFrame(step);
    })(t0);
  }
  if ("IntersectionObserver" in window) {
    var cio = new IntersectionObserver(function (es) { es.forEach(function (e) { if (e.isIntersecting) { count(e.target); cio.unobserve(e.target); } }); }, { threshold: 0.6 });
    counters.forEach(function (c) { c.textContent = "0"; cio.observe(c); });
  }

  /* ---------- gentle parallax and tilt (mouse only, never on touch or reduced motion) ---------- */
  var fine = window.matchMedia && matchMedia("(pointer: fine)").matches;
  if (fine && !reduced) {
    var art = $("#hero-art"), logo = $("#logo-big");
    var queued = false, mx = 0, my = 0;
    addEventListener("mousemove", function (e) {
      mx = (e.clientX / innerWidth - 0.5); my = (e.clientY / innerHeight - 0.5);
      if (queued) return; queued = true;
      requestAnimationFrame(function () {
        queued = false;
        if (logo) logo.style.transform = "translate(" + mx * 22 + "px," + my * 18 + "px) rotate(" + mx * 3 + "deg)";
        $$(".orb").forEach(function (o, i) { o.style.translate = (-mx * (30 + i * 20)) + "px " + (-my * (26 + i * 14)) + "px"; });
      });
    }, { passive: true });
    var win = $("#window");
    if (win) {
      win.parentNode.addEventListener("mousemove", function (e) {
        var r = win.getBoundingClientRect(), x = (e.clientX - r.left) / r.width - 0.5, y = (e.clientY - r.top) / r.height - 0.5;
        win.style.transform = "rotateY(" + x * 5 + "deg) rotateX(" + -y * 4 + "deg)";
      });
      win.parentNode.addEventListener("mouseleave", function () { win.style.transform = ""; });
    }
  }

  /* ---------- button ripple ---------- */
  document.addEventListener("click", function (e) {
    var b = e.target.closest && e.target.closest(".btn");
    if (!b || reduced) return;
    var r = b.getBoundingClientRect(), d = Math.max(r.width, r.height), s = document.createElement("span");
    s.className = "ripple"; s.style.width = s.style.height = d + "px";
    s.style.left = e.clientX - r.left - d / 2 + "px"; s.style.top = e.clientY - r.top - d / 2 + "px";
    b.appendChild(s); setTimeout(function () { s.remove(); }, 650);
  });

  /* ---------- app preview: sliding menu and slides, typing effect ---------- */
  var SAMPLES = ["Meeting moved to Friday at ten. Please send the notes to everyone.", "Reminder: dentist on Thursday at four. Call the clinic in the morning.", "Thank you for your patience. The new version is ready, and the files are attached."], sampleAt = 0;
  var mockBtns = $$("#mock-side button"), slides = $("#mock-slides"), mpill = $("#mock-pill"), typed = $("#typed"), typeTimer = 0;
  function placeMockPill(btn) { mpill.style.transform = "translateY(" + btn.offsetTop + "px)"; }
  function showSlide(i) {
    mockBtns.forEach(function (b, n) { b.classList.toggle("on", n === i); });
    slides.style.transform = "translateX(" + (-i * 33.3333) + "%)";
    mockNow = i;
    placeMockPill(mockBtns[i]);
    document.dispatchEvent(new CustomEvent("mockslide", { detail: i }));
    clearInterval(typeTimer);
    if (i === 1 && typed) {
      var text = SAMPLES[sampleAt++ % SAMPLES.length], n = 0;
      typed.textContent = reduced ? text : "";
      // Types one sentence after another while the screen is shown, like a person dictating.
      if (!reduced) typeTimer = setInterval(function () {
        typed.textContent = text.slice(0, ++n);
        if (n >= text.length) { clearInterval(typeTimer); setTimeout(function () { if (mockNow === 1) showSlide(1); }, 2600); }
      }, 38);
    }
  }
  mockBtns.forEach(function (b, i) { b.addEventListener("click", function () { showSlide(i); }); });
  var mockNow = 0;
  function settleMockPill() { mpill.style.transition = "none"; placeMockPill(mockBtns[mockNow]); void mpill.offsetWidth; mpill.style.transition = ""; }
  if (mockBtns.length) { settleMockPill(); addEventListener("load", settleMockPill); addEventListener("resize", settleMockPill); if (document.fonts && document.fonts.ready) document.fonts.ready.then(settleMockPill); }
  // The preview lives: it walks through the three screens by itself while it is on screen. A click pauses it for a while.
  var pausedUntil = 0, auto = 0;
  mockBtns.forEach(function (b) { b.addEventListener("click", function () { pausedUntil = Date.now() + 20000; }); });
  if ("IntersectionObserver" in window && !reduced && $("#window")) {
    var aio = new IntersectionObserver(function (es) {
      es.forEach(function (e) {
        clearInterval(auto);
        if (e.isIntersecting) { auto = setInterval(function () { if (Date.now() >= pausedUntil) showSlide((mockNow + 1) % 3); }, 5600); }
      });
    }, { threshold: 0.4 });
    aio.observe($("#window"));
  }

  /* ---------- version history ---------- */
  var windowsLog = window.VOISCRIPTION_RELEASES || [], androidLog = window.VOISCRIPTION_ANDROID_RELEASES || [];
  // The Android download: android/latest.json names the APK beside it (the app reads the same file for updates).
  (function () {
    var dl = document.getElementById("and-dl");
    function show(id, j) {
      if (!j || !j.apk || !/^[\w.-]+\.apk$/.test(j.apk)) return false;
      document.getElementById(id + "-dl").href = "android/" + j.apk;
      document.getElementById(id + "-ver").textContent = j.version ? "v" + j.version : "";
      if (j.sha256) document.getElementById(id + "-sum").textContent = (j.size ? (j.size / 1048576).toFixed(1) + " MB · " : "") + "SHA-256 " + j.sha256;
      return true;
    }
    if (!dl || !window.fetch) return;
    fetch("android/latest.json", { cache: "no-store" }).then(function (r) { return r.ok ? r.json() : null; }).then(function (j) {
      show("and", j);
      if (j) show("dir", j.direct);
    }).catch(function () {});
  })();
  var data = windowsLog, platform = "windows", tl = $("#timeline"), filter = "all";
  var GROUPS = [["added", "New"], ["improved", "Improved"], ["fixed", "Fixed"], ["known", "Still open"]];
  function el(tag, cls, html) { var e = document.createElement(tag); if (cls) e.className = cls; if (html != null) e.innerHTML = html; return e; }
  function esc(s) { return String(s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; }); }
  function dateText(iso) { var d = new Date(iso + "T00:00:00"); return isNaN(d) ? esc(iso) : d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" }); }
  function installerUrl(r) { return r.installer ? "https://github.com/" + REPO + "/releases/download/v" + r.version + "/" + r.installer : ""; }
  function render() {
    tl.innerHTML = "";
    data.forEach(function (r, idx) {
      var groups = GROUPS.filter(function (g) { return r[g[0]] && r[g[0]].length && (filter === "all" || filter === g[0] || g[0] === "known" && filter === "all"); });
      if (filter !== "all" && !groups.length) return;
      var v = el("article", "ver" + (idx === 0 && filter === "all" ? " open" : ""));
      var head = el("button", "", "");
      head.type = "button"; head.setAttribute("aria-expanded", idx === 0 && filter === "all" ? "true" : "false");
      head.innerHTML = '<span class="vnum">' + esc(r.version) + '</span><span class="vtitle">' + esc(r.title) + (idx === 0 ? '<span class="vtag">Latest</span>' : "") + "<small>" + dateText(r.date) + " · build " + r.build + '</small></span><svg class="chev" viewBox="0 0 24 24"><use href="#i-chev"/></svg>';
      var body = el("div", "vbody"), inner = el("div", ""), pad = el("div", "vin");
      groups.forEach(function (g) {
        var box = el("div", ""); box.appendChild(el("h4", "", g[1]));
        var ul = el("ul"); r[g[0]].forEach(function (t) { ul.appendChild(el("li", "", esc(t))); }); box.appendChild(ul); pad.appendChild(box);
      });
      var url = platform === "windows" ? installerUrl(r) : "", links = el("div", "vlinks");
      if (url) links.appendChild(el("a", "btn small", "Download " + esc(r.version)));
      if (url) links.lastChild.href = url;
      var notes = el("a", "btn small", "Release notes"); notes.href = "https://github.com/" + REPO + "/releases/tag/v" + r.version; if (url) links.appendChild(notes);
      pad.appendChild(links); inner.appendChild(pad); body.appendChild(inner);
      head.addEventListener("click", function () { var o = v.classList.toggle("open"); head.setAttribute("aria-expanded", String(o)); });
      v.appendChild(head); v.appendChild(body); tl.appendChild(v);
    });
  }
  render();
  $$("#vtools [data-filter]").forEach(function (b) {
    b.addEventListener("click", function () { filter = b.getAttribute("data-filter"); $$("#vtools [data-filter]").forEach(function (x) { x.classList.toggle("on", x === b); }); render(); });
  });
  var expand = $("#expand"), allOpen = false;
  // Windows and Android each have their own log and numbers: one list at a time, never mixed.
  function count(log) { return log.length ? " · " + log.length + (log.length === 1 ? " version" : " versions") : ""; }
  $("#plat-win").textContent = count(windowsLog); $("#plat-and").textContent = count(androidLog);
  $$(".platforms [data-platform]").forEach(function (b) {
    b.addEventListener("click", function () {
      platform = b.getAttribute("data-platform"); data = platform === "android" ? androidLog : windowsLog;
      $$(".platforms [data-platform]").forEach(function (x) { x.classList.toggle("on", x === b); x.setAttribute("aria-selected", String(x === b)); });
      allOpen = false; expand.textContent = "Expand all"; render();
    });
  });
  expand.addEventListener("click", function () {
    allOpen = !allOpen; expand.textContent = allOpen ? "Collapse all" : "Expand all";
    $$("#timeline .ver").forEach(function (v) { v.classList.toggle("open", allOpen); v.firstChild.setAttribute("aria-expanded", String(allOpen)); });
  });

  /* ---------- downloads: older versions, and the newest version from GitHub ---------- */
  var old = $("#old-list");
  var seen = {}, newest = windowsLog.filter(function (r) { return r.installer; })[0];
  windowsLog.forEach(function (r) {
    if (!r.installer || seen[r.version] || r === newest) return; seen[r.version] = 1;
    var a = el("a", "", "Version " + esc(r.version) + "<span>" + dateText(r.date) + "</span>"); a.href = installerUrl(r); old.appendChild(a);
  });
  function showLatest(version, url, notes, hash) {
    $("#hero-version").textContent = "Version " + version;
    $("#dl-title").textContent = "Version " + version;
    $("#dl-btn").href = url; $("#dl-notes").href = notes;
    $("#hash-val").textContent = hash || "Shown on the release page, under the installer.";
    $("#copy-hash").style.display = hash ? "" : "none";
  }
  // The page ships with the newest version known when it was published. If GitHub knows a newer one, show that.
  if (window.fetch) {
    fetch("https://api.github.com/repos/" + REPO + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (j) {
        if (!j || !j.tag_name) return;
        var version = String(j.tag_name).replace(/^v/, ""), shipped = "1.12.0";
        if (version === shipped) return;
        var asset = (j.assets || []).filter(function (a) { return /-setup\.exe$/.test(a.name); })[0];
        if (!asset) return;
        showLatest(version, asset.browser_download_url, j.html_url, "");
        $("#dl-sub").textContent = "64-bit installer, about " + Math.round(asset.size / 1048576) + " MB. Installs for your user only.";
      }).catch(function () {});
  }
  $("#copy-hash").addEventListener("click", function (e) {
    var b = e.currentTarget, t = $("#hash-val").textContent;
    (navigator.clipboard ? navigator.clipboard.writeText(t) : Promise.reject()).then(function () { b.textContent = "Copied"; setTimeout(function () { b.textContent = "Copy"; }, 1600); }).catch(function () { b.textContent = "Select it"; });
  });
  $("#copy-discord").addEventListener("click", function () {
    var t = $("#discord-text");
    (navigator.clipboard ? navigator.clipboard.writeText("3.11.17") : Promise.reject()).then(function () { t.textContent = "Copied. Add this name as a friend."; }).catch(function () { t.textContent = "3.11.17 (add as a friend)"; });
    setTimeout(function () { t.textContent = "3.11.17"; }, 2600);
  });
})();
