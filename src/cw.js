// The receiver owns the Vail session and pin. A browser owns only its
// viewport, chart history, and presentation of the shared transcript.
const cwChart = (() => {
  const fall = $("cwFall"),
    axis = $("cwAxis"),
    scope = $("cwScope"),
    map = $("cwMap");
  let center = 0,
    stream = null,
    drag = null,
    bins = [],
    peak = 0,
    fastest = 0;
  const history = [],
    seen = new Set(),
    palette = new Uint8ClampedArray(81 * 4);
  const span = () =>
    Math.min(+$("cwSpan").value || rate, cwRange[1] - cwRange[0]);
  const showing = () =>
    decoderWindow &&
    selected === "CW" &&
    active.includes("CW") &&
    !$("panels").hidden &&
    !document.hidden;
  const yOf = (f) => (0.5 + (center - f) / span()) * fall.height;
  const freqAt = (y) => Math.round(center + (0.5 - y / fall.height) * span());
  const clamp = (f) => Math.max(cwRange[0], Math.min(cwRange[1] - 1, f));

  function colors() {
    const { low, high } = levels("CW");
    const stops = [
      [3, 33, 43],
      [0, 104, 135],
      [0, 239, 243],
      [255, 244, 37],
      [255, 84, 12],
    ];
    for (let i = 0; i <= 80; i++) {
      const v =
        4 * Math.min(1, Math.max(0, (2 * i - 160 - low) / (high - low)));
      const j = Math.min(3, Math.floor(v));
      for (let k = 0; k < 3; k++)
        palette[4 * i + k] =
          stops[j][k] + (stops[j + 1][k] - stops[j][k]) * (v - j);
      palette[4 * i + 3] = 255;
    }
  }
  function paintColumn(strip, x, line) {
    const step = span() / fall.height / 10;
    let p = line.length / 2 + (center - hz + span() / 2) / 10;
    for (let y = 0; y < fall.height; y++, p -= step) {
      const end = Math.max(0, Math.round(p - step));
      let best = 0;
      for (let i = Math.min(line.length - 1, Math.round(p)); i >= end; i--)
        best = Math.max(best, line.charCodeAt(i) - 33);
      const pos = (y * strip.width + x) * 4;
      for (let j = 0; j < 4; j++) strip.data[pos + j] = palette[best * 4 + j];
    }
  }
  function waterfall(redraw) {
    const g = fall.getContext("2d"),
      w = fall.width,
      h = fall.height;
    if (!w || !h) return;
    const n = Math.min(history.length, redraw ? Math.ceil(w / 2) : 1);
    if (redraw) g.clearRect(0, 0, w, h);
    else g.drawImage(fall, -2, 0);
    if (!n) return;
    const strip = g.createImageData(n * 2, h);
    for (let x = 0; x < n; x++) {
      paintColumn(strip, x * 2, history[history.length - n + x]);
      for (let y = 0; y < h; y++) {
        const at = (y * strip.width + 2 * x) * 4;
        strip.data.copyWithin(at + 4, at, at + 4);
      }
    }
    g.putImageData(strip, w - n * 2, 0);
  }
  function labels() {
    const ctx = axis.getContext("2d"),
      h = axis.height;
    ctx.clearRect(0, 0, axis.width, h);
    ctx.font = "12px monospace";
    const step =
      [50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000].find(
        (s) => (s * h) / span() >= 36,
      ) || 50000;
    for (
      let f = Math.ceil(freqAt(h) / step) * step;
      f <= freqAt(0);
      f += step
    ) {
      const y = Math.round(yOf(f));
      ctx.fillStyle = "#829caa";
      ctx.fillRect(0, y, 6, 1);
      ctx.fillStyle = "#e1e6ea";
      if (y > 6 && y < h - 5) ctx.fillText((f / 1000).toFixed(2), 9, y + 4);
    }
    const kind = $("cwLabels").value;
    const stations = [...tracks.values()].filter(
      (t) =>
        t !== locked &&
        Date.now() - t.last < +$("aging").value * 1000 &&
        (kind !== "cq" || t.labels?.some(v => v[3] === "CQ")),
    );
    if (locked) stations.unshift(locked);
    const used = [],
      stale = new Set(map.children);
    for (const t of stations) {
      const y = Math.round(yOf(t.freq));
      if (y < 0 || y >= h) continue;
      let top = Math.max(0, Math.min(y - 9, h - 18));
      while (used.some((v) => Math.abs(v - top) < 18)) top += 18;
      if (top > h - 18) continue;
      used.push(top);
      const b = (t.label ??= document.createElement("button"));
      stale.delete(b);
      b.className = t === locked ? "pinned" : "";
      b.classList.toggle("wanted", isWanted(t.call));
      b.style.opacity =
        t === locked
          ? "1"
          : String(
              Math.max(
                0.3,
                1 - (Date.now() - t.last) / (+$("aging").value * 1000),
              ),
            );
      b.style.top = top + "px";
      b.title =
        t.freq +
        " Hz · " +
        entity(t.call, regions) +
        " · " +
        (t.text.slice(-100) || tr("Waiting for signal"));
      b.textContent =
        (live(t) ? "● " : "○ ") +
        (kind === "raw" && t.text
          ? t.text.slice(-32)
          : t.labels?.filter(v => kind !== "cq" || v[3] === "CQ")
              .map(([name,,,role]) => (role === "CQ" ? "CQ " : "") + name).join(" ") || stationName(t));
      b.onclick = () => lock(t);
      if (!b.parentNode) map.append(b);
      ctx.strokeStyle =
        t === locked ? "#ffad50" : live(t) ? "#55dc9e" : "#909ba4";
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(7, y);
      ctx.moveTo(78, y);
      ctx.lineTo(axis.width, top + 9);
      ctx.stroke();
    }
    for (const item of stale) item.remove();
    $("cwChart").style.setProperty(
      "--pitch",
      locked ? yOf(locked.freq) + "px" : "-10px",
    );
  }
  function bandScope() {
    if (!showing() || scope.hidden || !scope.width) return;
    const g = scope.getContext("2d"),
      w = scope.width,
      h = scope.height;
    const { low, high } = levels("CW");
    const x = (f) => w * (0.5 + (f - hz) / rate);
    g.clearRect(0, 0, w, h);
    g.fillStyle = "#172a43";
    g.fillRect(x(cwRange[0]), 0, (w * (cwRange[1] - cwRange[0])) / rate, h);
    g.fillStyle = "#15434e";
    g.fillRect(x(center - span() / 2), 0, (w * span()) / rate, h);
    g.strokeStyle = "#62d6c4";
    g.beginPath();
    bins.forEach((v, i) =>
      g.lineTo(
        (w * i) / bins.length,
        (h - 17) * Math.max(0, Math.min(1, (high - v) / (high - low))),
      ),
    );
    g.stroke();
    g.fillStyle = "#a6bdc7";
    g.font = "11px monospace";
    for (let i = 0; i <= 6; i++) {
      g.textAlign = i === 0 ? "left" : i === 6 ? "right" : "center";
      g.fillText(
        ((hz + rate * (i / 6 - 0.5)) / 1000).toFixed(1),
        (i * w) / 6,
        h - 4,
      );
    }
    if (locked) {
      g.fillStyle = "#ffaf4c";
      g.fillRect(x(locked.freq), 0, 1, h - 16);
    }
  }
  function move(f) {
    const half = span() / 2;
    center = Math.max(cwRange[0] + half, Math.min(cwRange[1] - half, f));
    if (!showing()) return;
    waterfall(true);
    labels();
    bandScope();
  }
  function sync() {
    if (!showing()) {
      stream?.close();
      stream = null;
      return;
    }
    for (const c of [fall, axis, scope]) {
      c.width = c.clientWidth;
      c.height = c.clientHeight;
    }
    move(center || (cwRange[0] + cwRange[1]) / 2);
    if (stream) return;
    stream = new EventSource("/events/cw");
    stream.onmessage = (e) => {
      const split = e.data.indexOf("|");
      if (Number(e.data.slice(0, split)) !== hz) return;
      const line = e.data.slice(split + 1);
      if (line.length !== rate / 10) return;
      history.push(line);
      if (showing()) $("scaleAuto").disabled = false;
      if (history.length > 900) history.shift();
      waterfall(false);
    };
  }
  function update() {
    if (!decoderWindow) return;
    $("cwQsy").disabled = !locked || remote || !decoding;
    if (!showing()) return;
    const active = [...tracks.values()].filter(live).length;
    peak = Math.max(peak, active);
    $("cwMetrics").textContent = [
      tr("Live tracks    ") + active,
      tr("Peak tracks    ") + peak,
      tr("Callsigns      ") + seen.size,
      tr("Fastest CW     ") + (fastest ? fastest + " WPM" : "—"),
      "DX cluster     " + dx[6] + tr(" spots · ") + dx[5] + tr(" connected"),
    ].join("\n");
    labels();
    bandScope();
  }
  function peakAt(freq, radius = 80) {
    if (!history.length) return clamp(freq);
    const rows = history.slice(-8);
    const index = Math.round((freq - hz + rate / 2) / 10);
    let peak = -1,
      best = freq,
      floor = Infinity;
    const n = Math.ceil(radius / 10);
    for (let i = index - n; i <= index + n; i++) {
      const rf = hz - rate / 2 + 10 * i;
      if (rf < cwRange[0] || rf >= cwRange[1]) continue;
      const power = rows.reduce((s, r) => s + r.charCodeAt(i), 0);
      if (power > peak) {
        peak = power;
        best = rf;
      }
      floor = Math.min(floor, power);
    }
    return clamp(peak - floor >= rows.length * 3 ? best : freq);
  }
  function pin(freq, exact) {
    let target = null,
      best = exact ? 0 : Math.max(20, (span() * 5) / fall.height);
    for (const t of tracks.values()) {
      const d = Math.abs(t.freq - freq);
      if (d <= best) {
        target = t;
        best = d;
      }
    }
    lock(
      target ||
        pendingTrack(
          !exact && $("snap").checked ? peakAt(freq, 30) : clamp(freq),
        ),
    );
  }
  for (const c of [fall, axis]) {
    c.onpointerdown = (e) => {
      if (e.button !== 0) return;
      drag = { start: e.clientY, center, moved: false };
      c.setPointerCapture(e.pointerId);
    };
    c.onpointermove = (e) => {
      $("cwCursor").textContent =
        (freqAt(e.offsetY) / 1000).toFixed(3) + " kHz";
      if (!drag) return;
      const delta = e.clientY - drag.start;
      if (Math.abs(delta) > 3) drag.moved = true;
      if (drag.moved) move(drag.center + (delta * span()) / fall.height);
    };
    c.onpointerup = (e) => {
      if (drag && !drag.moved) pin(freqAt(e.offsetY), e.shiftKey);
      drag = null;
    };
    c.onpointercancel = () => (drag = null);
    c.onpointerleave = () => ($("cwCursor").textContent = "");
    c.onwheel = (e) => {
      e.preventDefault();
      move(center - Math.sign(e.deltaY) * span() * 0.1);
    };
  }
  scope.onclick = (e) => move(hz + rate * (e.offsetX / scope.width - 0.5));
  $("cwScopeToggle").onclick = () => {
    scope.hidden = !scope.hidden;
    $("cwScopeToggle").setAttribute("aria-pressed", String(!scope.hidden));
    sync();
  };
  $("cwSpan").onchange = () => move(locked?.freq || center);
  $("cwLabels").onchange = update;
  $("cwSize").oninput = () =>
    ($("transcript").style.fontSize = $("cwSize").value + "px");
  $("cwCalls").onclick = () => $("cwList").showModal();
  $("cwStats").onclick = () => $("cwSummary").showModal();
  $("cwSettings").onclick = () => $("cwOptions").showModal();
  $("cwReset").onclick = () => send("clear/1");
  $("cwQsy").onclick = () => {
    if (locked && !remote) send("tune/" + locked.freq);
  };
  $("cwTune").onclick = () => {
    $("cwHz").value = hz;
    $("cwFrequency").showModal();
    $("cwHz").select();
  };
  $("cwCancel").onclick = () => $("cwFrequency").close();
  $("cwTuneForm").onsubmit = (e) => {
    e.preventDefault();
    if (!remote) send("tune/" + $("cwHz").value);
    $("cwFrequency").close();
  };
  if (decoderWindow) {
    document.addEventListener("visibilitychange", sync);
    document.addEventListener("keydown", (e) => {
      if (
        selected !== "CW" ||
        e.repeat ||
        document.querySelector("dialog[open]")
      )
        return;
      const id =
        e.ctrlKey && e.key.toLowerCase() === "f"
          ? "cwTune"
          : {
              F2: "skimToggle",
              F3: "cwScopeToggle",
              F4: "cwCalls",
              F5: "cwStats",
            }[e.key];
      if (id) {
        e.preventDefault();
        $(id).click();
      }
    });
    new ResizeObserver(sync).observe($("cwChart"));
  }
  colors();
  return {
    sync,
    update,
    peakAt,
    hasSamples: () => history.length > 0,
    samples() {
      const start = Math.max(
        0,
        Math.round((rate / 2 + center - hz - span() / 2) / 10),
      );
      const end = Math.round((rate / 2 + center - hz + span() / 2) / 10);
      return history
        .slice(-9)
        .map((line) =>
          Array.from(
            line.slice(start, end),
            (c) => 2 * (c.charCodeAt(0) - 33) - 160,
          ),
        );
    },
    rescale() {
      colors();
      waterfall(true);
      bandScope();
    },
    scope(data) {
      bins = data;
      bandScope();
    },
    observe(t) {
      if (t.call) seen.add(t.call);
      fastest = Math.max(fastest, +t.wpm || 0);
    },
    reveal(freq) {
      if (!center || Math.abs(freq - center) > span() * 0.45) move(freq);
    },
    reset() {
      center = 0;
      history.length = 0;
      if (showing()) $("scaleAuto").disabled = true;
      bins = [];
      peak = fastest = 0;
      seen.clear();
      map.replaceChildren();
      sync();
    },
  };
})();
