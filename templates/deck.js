// hermes-wrapped deck: navigation, colour reveals, parallax and the share card.
(function () {
  "use strict";
  var slides = Array.prototype.slice.call(document.querySelectorAll(".slide"));
  var bar = document.getElementById("bar");
  var frame = document.getElementById("frame");
  var deck = document.getElementById("deck");
  var cur = 0, started = false;

  slides.forEach(function () {
    bar.appendChild(document.createElement("i"));
  });
  var segs = bar.children;
  var calm = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  var WIPE = 640, timer = 0, counters = [];

  function themeOf(el) {
    var m = /\bt-([a-z]+)/.exec(el.className);
    return m ? m[1] : "pink";
  }

  // Count-up: numeric figures climb from zero to their value and always
  // finish on the exact text the server rendered from the JSON.
  var NUMERIC = { int: 1, raw: 1, f1: 1, pct: 1, pcti: 1, usd: 1, compact: 1 };
  function stopCounts() {
    counters.forEach(function (c) {
      cancelAnimationFrame(c.raf);
      c.el.textContent = c.text;
    });
    counters = [];
  }
  function countUp(slide, lead) {
    var els = slide.querySelectorAll(".big .n, .mid .n, .stat .n");
    var t0 = performance.now();
    Array.prototype.forEach.call(els, function (el, k) {
      if (!NUMERIC[el.dataset.f]) return;
      var text = el.textContent;
      var m = /^([^\d]*)([\d,]+(?:\.\d+)?)(.*)$/.exec(text);
      if (!m) return;
      var target = parseFloat(m[2].replace(/,/g, ""));
      if (!isFinite(target) || target <= 0) return;
      var dec = (m[2].split(".")[1] || "").length, sep = m[2].indexOf(",") >= 0;
      var big = !el.closest(".stat");
      var delay = lead + (big ? 160 : 420 + k * 50), dur = big ? 1300 : 900;
      el.style.minWidth = el.getBoundingClientRect().width + "px";
      var c = { el: el, text: text, raf: 0 };
      var step = function (now) {
        var p = Math.min(1, Math.max(0, (now - t0 - delay) / dur));
        if (p >= 1) {
          el.textContent = text;
          return;
        }
        var e = 1 - Math.pow(1 - p, 4);
        var v = (target * e).toFixed(dec);
        if (sep) v = group(v, dec);
        el.textContent = m[1] + v + m[3];
        c.raf = requestAnimationFrame(step);
      };
      el.textContent = m[1] + (0).toFixed(dec) + m[3];
      c.raf = requestAnimationFrame(step);
      counters.push(c);
    });
  }

  // Slide change: the next colour floods out of the tap point (or the edge
  // you are heading to) as a disc over the old slide, whose content fades
  // first, so no text from one slide is ever seen over another. Every other
  // slide is hidden at once, and a fast key press cuts a running reveal
  // short instead of queueing.
  function show(i, ox, oy) {
    if (i < 0 || i >= slides.length) return;
    var from = slides[cur], to = slides[i], moving = from !== to && started;
    clearTimeout(timer);
    stopCounts();
    slides.forEach(function (s) {
      s.classList.remove("on", "out", "enter", "play");
      s.setAttribute("aria-hidden", "true");
    });
    var back = i < cur;
    to.style.setProperty("--ox", (ox === undefined ? (back ? 0 : 100) : ox) + "%");
    to.style.setProperty("--oy", (oy === undefined ? 50 : oy) + "%");
    void to.offsetWidth;
    to.classList.add("on", "play");
    to.setAttribute("aria-hidden", "false");
    if (moving) {
      from.classList.add("out");
      to.classList.add("enter");
      timer = setTimeout(function () {
        from.classList.remove("out");
        to.classList.remove("enter");
      }, WIPE);
    }
    bar.className = "t-" + themeOf(to);
    for (var k = 0; k < segs.length; k++) segs[k].classList.toggle("done", k <= i);
    cur = i;
    started = true;
    if (history.replaceState) history.replaceState(null, "", "#" + (i + 1));
    if (to.dataset.key === "share") drawCard();
    if (!calm) countUp(to, moving ? 210 : 0);
  }
  function next(ox, oy) { show(cur + 1, ox, oy); }
  function prev(ox, oy) { show(cur - 1, ox, oy); }

  document.addEventListener("keydown", function (e) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    var k = e.key;
    if (k === "ArrowRight" || k === "PageDown" || (k === " " && e.target.tagName !== "BUTTON")) {
      e.preventDefault();
      next();
    } else if (k === "ArrowLeft" || k === "PageUp") {
      e.preventDefault();
      prev();
    } else if (k === "Home") {
      show(0);
    } else if (k === "End") {
      show(slides.length - 1);
    }
  });

  // Tap or click: left third goes back, the rest goes forward, and the
  // colour reveal starts where you tapped. A horizontal drag over 40 px
  // counts as a swipe.
  var sx = null, sy = null, swiped = false;
  function at(e) {
    var r = frame.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * 100, ((e.clientY - r.top) / r.height) * 100, r];
  }
  frame.addEventListener("pointerdown", function (e) {
    sx = e.clientX;
    sy = e.clientY;
    swiped = false;
  });
  frame.addEventListener("pointerup", function (e) {
    if (sx === null) return;
    var dx = e.clientX - sx, dy = e.clientY - sy;
    sx = null;
    if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(dy)) {
      swiped = true;
      if (dx < 0) next(); else prev();
    }
  });
  frame.addEventListener("click", function (e) {
    if (swiped) { swiped = false; return; }
    if (e.target.closest("button, a, canvas")) return;
    var p = at(e);
    if (p[0] < 100 / 3) prev(p[0], p[1]); else next(p[0], p[1]);
  });
  var go = document.getElementById("go");
  if (go) {
    go.addEventListener("click", function (e) {
      var p = at(e);
      next(e.detail ? p[0] : undefined, e.detail ? p[1] : undefined);
    });
  }

  // Parallax: shapes drift against the pointer, depth set per shape. One
  // write per frame, on the active slide only.
  var pending = false, px = 0, py = 0;
  if (!calm && window.matchMedia && window.matchMedia("(pointer: fine)").matches) {
    frame.addEventListener("pointermove", function (e) {
      var p = at(e);
      px = (p[0] - 50) / 50;
      py = (p[1] - 50) / 50;
      if (pending) return;
      pending = true;
      requestAnimationFrame(function () {
        pending = false;
        var s = slides[cur].querySelector(".shapes");
        if (!s) return;
        s.style.setProperty("--px", (-px).toFixed(3));
        s.style.setProperty("--py", (-py).toFixed(3));
      });
    });
  }

  // Share card: anonymous figures only, from #share-data, drawn in the
  // colourways from #ways-data with the matching Runciter lockup.
  function readJson(id, dflt) {
    try {
      return JSON.parse(document.getElementById(id).textContent) || dflt;
    } catch (err) {
      return dflt;
    }
  }
  var data = readJson("share-data", {});
  var WAYS = readJson("ways-data", []);
  var way = 0;
  var DISPLAY = '"Anton", Impact, "Arial Narrow", sans-serif';
  var MONO = '"Space Mono", ui-monospace, Menlo, monospace';

  function ok(v) { return v !== null && v !== undefined && v !== "" && !(typeof v === "number" && !isFinite(v)); }
  function group(n, d) {
    var s = Number(n).toFixed(d || 0);
    var parts = s.split(".");
    parts[0] = parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, ",");
    return parts.join(".");
  }
  function compact(n) {
    var a = Math.abs(n), u = [[1e12, "T"], [1e9, "B"], [1e6, "M"], [1e3, "K"]];
    for (var i = 0; i < u.length; i++) if (a >= u[i][0]) return (n / u[i][0]).toFixed(1) + u[i][1];
    return group(n, 0);
  }
  function fit(ctx, text, max, size, family, weight) {
    var s = size;
    do {
      ctx.font = (weight ? weight + " " : "") + s + "px " + family;
      if (ctx.measureText(text).width <= max) break;
      s -= 4;
    } while (s > 24);
    return s;
  }
  function star(ctx, cx, cy, r, n, inner, rot) {
    ctx.beginPath();
    for (var i = 0; i < n * 2; i++) {
      var rr = i % 2 ? r * inner : r, a = Math.PI * i / n - Math.PI / 2 + rot;
      ctx[i ? "lineTo" : "moveTo"](cx + rr * Math.cos(a), cy + rr * Math.sin(a));
    }
    ctx.closePath();
    ctx.fill();
  }
  function rrect(ctx, x, y, w, h, r) {
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + h, r);
    ctx.arcTo(x + w, y + h, x, y + h, r);
    ctx.arcTo(x, y + h, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
    ctx.closePath();
    ctx.fill();
  }

  function drawCard() {
    var c = document.getElementById("card");
    if (!c || !c.getContext || !WAYS.length) return;
    var ctx = c.getContext("2d"), W = 1080, H = 1920, w = WAYS[way];
    ctx.fillStyle = w.bg;
    ctx.fillRect(0, 0, W, H);
    // Shapes bleeding off the edges.
    ctx.fillStyle = w.a1;
    star(ctx, W * 0.92, H * 0.2, 560, 16, 0.74, 0.1);
    ctx.fillStyle = w.a2;
    ctx.beginPath();
    ctx.arc(W * 0.04, H * 0.98, 380, 0, Math.PI * 2);
    ctx.fill();

    var x = 90, y = 210;
    ctx.textBaseline = "alphabetic";
    // Label pill.
    var label = ("HERMES WRAPPED " + (ok(data.year) && data.year > 0 ? data.year : "")).trim();
    ctx.font = "700 34px " + MONO;
    var lw = ctx.measureText(label).width + 64;
    ctx.fillStyle = w.card;
    rrect(ctx, x, y - 52, lw, 74, 37);
    ctx.fillStyle = w.cfg;
    ctx.fillText(label, x + 32, y - 3);

    y += 60;
    if (ok(data.personality)) {
      var pname = String(data.personality).toUpperCase();
      ctx.fillStyle = w.hl;
      var ps = fit(ctx, pname, W - 2 * x, 200, DISPLAY);
      y += ps * 0.95;
      ctx.fillText(pname, x, y);
      if (ok(data.tagline)) {
        ctx.fillStyle = w.fg;
        fit(ctx, data.tagline, W - 2 * x, 46, '"Helvetica Neue", Arial, sans-serif', "800");
        ctx.fillText(data.tagline, x, y + 76);
      }
      y += 110;
    }

    if (ok(data.hours_with_ai)) {
      var hs = group(data.hours_with_ai, 1);
      ctx.fillStyle = w.hl;
      var bs = fit(ctx, hs, W - 2 * x - 140, 420, DISPLAY);
      y += bs * 0.98;
      ctx.fillText(hs, x, y);
      var hw = ctx.measureText(hs).width;
      ctx.fillStyle = w.fg;
      ctx.font = Math.round(bs * 0.42) + "px " + DISPLAY;
      ctx.fillText("H", x + hw + 14, y);
      ctx.font = "700 36px " + MONO;
      ctx.fillText("HOURS WITH AI", x, y + 64);
      y += 64;
    }

    // Stat tiles: rounded cards in a two-column grid.
    var cells = [];
    if (ok(data.sessions)) cells.push(["SESSIONS", group(data.sessions, 0)]);
    if (ok(data.tokens)) cells.push(["TOKENS", compact(data.tokens)]);
    if (ok(data.active_days)) cells.push(["ACTIVE DAYS", group(data.active_days, 0)]);
    if (ok(data.longest_streak)) cells.push(["LONGEST STREAK", group(data.longest_streak, 0) + " D"]);
    if (ok(data.peak_hour)) cells.push(["PEAK HOUR", (data.peak_hour < 10 ? "0" : "") + data.peak_hour + ":00"]);
    if (ok(data.top_model)) cells.push(["TOP MODEL", String(data.top_model).toUpperCase()]);
    cells = cells.slice(0, 6);
    var gap = 28, colW = (W - 2 * x - gap) / 2, th = 196;
    var rows = Math.ceil(cells.length / 2);
    var gy = Math.max(y + 70, H - 190 - rows * (th + gap));
    cells.forEach(function (cell, i) {
      var full = i === cells.length - 1 && cells.length % 2 === 1;
      var cx = x + (i % 2) * (colW + gap), cy = gy + Math.floor(i / 2) * (th + gap);
      var cwid = full ? W - 2 * x : colW;
      ctx.fillStyle = w.card;
      rrect(ctx, cx, cy, cwid, th, 40);
      ctx.fillStyle = w.cfg;
      ctx.font = "700 28px " + MONO;
      ctx.fillText(cell[0], cx + 36, cy + 58);
      fit(ctx, cell[1], cwid - 72, 96, DISPLAY);
      ctx.fillText(cell[1], cx + 36, cy + th - 34);
    });
    drawLogo(ctx, W, H, w.logo);
  }

  // The Runciter lockups: the page's own untouched data: URIs, drawn as
  // images at 28 px tall, centred at the bottom of every colourway.
  var logos = {}, waiting = 0, logoWaiters = [];
  ["on-dark", "on-light"].forEach(function (v) {
    var raw = getComputedStyle(document.documentElement).getPropertyValue("--logo-" + v);
    var m = /url\(["']?([^"')]+)["']?\)/.exec(raw);
    if (!m) return;
    waiting++;
    var img = new Image();
    var done = function () {
      waiting--;
      if (!waiting) {
        drawCard();
        logoWaiters.splice(0).forEach(function (f) { f(); });
      }
    };
    img.onload = function () {
      logos[v] = img;
      done();
    };
    img.onerror = done;
    img.src = m[1];
  });
  var fontsReady = false;
  function whenLogo(f) {
    var go = function () {
      if (!waiting) f(); else logoWaiters.push(f);
    };
    if (fontsReady || !document.fonts) go();
    else document.fonts.ready.then(go);
  }
  if (document.fonts && document.fonts.load) {
    Promise.all([document.fonts.load("100px " + DISPLAY), document.fonts.load("700 30px " + MONO)]).then(function () {
      fontsReady = true;
      drawCard();
    });
  }
  function drawLogo(ctx, W, H, v) {
    var img = logos[v];
    if (!img) return;
    var lh = 28, lw = lh * 560 / 206;
    ctx.save();
    ctx.globalAlpha = 0.8;
    ctx.drawImage(img, Math.round((W - lw) / 2), H - 64 - lh, lw, lh);
    ctx.restore();
  }

  var cw = document.querySelectorAll(".cw button");
  function pick(i) {
    way = i;
    for (var k = 0; k < cw.length; k++) {
      cw[k].setAttribute("role", "radio");
      cw[k].setAttribute("aria-checked", k === i ? "true" : "false");
    }
    drawCard();
  }
  for (var k = 0; k < cw.length; k++) {
    cw[k].addEventListener("click", (function (i) {
      return function () { pick(i); };
    })(k));
  }
  var dl = document.getElementById("dl");
  if (dl) {
    dl.addEventListener("click", function () {
      whenLogo(download);
    });
  }
  function download() {
    drawCard();
    var c = document.getElementById("card");
    var name = "hermes-wrapped-" + (ok(data.year) ? data.year : "card") + "-" + way + ".png";
    var save = function (url) {
      var a = document.createElement("a");
      a.href = url;
      a.download = name;
      document.body.appendChild(a);
      a.click();
      a.remove();
    };
    if (c.toBlob) {
      c.toBlob(function (b) {
        var u = URL.createObjectURL(b);
        save(u);
        setTimeout(function () { URL.revokeObjectURL(u); }, 4000);
      }, "image/png");
    } else {
      save(c.toDataURL("image/png"));
    }
  }
  // Test hooks for headless rendering: #N opens slide N, ?cw=N picks a colourway.
  window.hermesWrapped = { show: show, pick: pick, draw: drawCard, count: slides.length, ready: whenLogo };
  var m = /[?&]cw=(\d)/.exec(location.search);
  if (cw.length) pick(m ? Math.min(3, +m[1]) : 0);
  var h = parseInt((location.hash || "").slice(1), 10);
  show(h >= 1 && h <= slides.length ? h - 1 : 0);
  frame.focus({ preventScroll: true });
})();
