// Controls shared by desktop WebViews and headless browsers.
let recording = false,
  referenceHz = 0,
  measured = null,
  stationOptions = [],
  lastHealth = [];
const showDialog = (id) => $(id).showModal();
$("stationMenu").onclick = () => {
  fillStation();
  showDialog("stationDialog");
};
$("cancelStation").onclick = () => $("stationDialog").close();
$("healthBtn").onclick = $("healthMenu").onclick = () =>
  showDialog("healthDialog");
$("displayMenu").onclick = () => showDialog("displayDialog");
$("recordBtn").onclick = () =>
  send("record/" + (recording ? 0 : $("recFormat").value));
$("logBtn").onclick = async () => {
  $("logText").hidden = false;
  $("logText").textContent =
    (await (await fetch("/diagnostics")).text()).slice(-8000) || tr("No entries.");
  $("logText").scrollTop = $("logText").scrollHeight;
};
$("ntp").onclick = () => {
  uiText("clockCheck", () => tr("Checking UTC…"));
  send("clock");
};
function fillStation() {
  const a = stationOptions;
  $("iqProfile").checked = a[6] !== "0";
  $("iqBalance").checked = a[1] === "1";
  $("rigPort").value = +a[2] || "";
  $("udpPort").value = +a[3] || "";
  $("reference").value = +a[4] || "";
  $("schedule").value = (a[5] || "")
    .split(",")
    .filter(Boolean)
    .map((pair) => {
      const [m, b] = pair.split(":");
      return (
        [Math.floor(m / 60), m % 60]
          .map((v) => String(v).padStart(2, "0"))
          .join(":") +
        " " +
        b
      );
    })
    .join(", ");
  $("stationError").textContent = "";
  if (lastHealth.length) summary(lastHealth);
}
async function saveOption(key, value) {
  const r = await fetch("/" + key, {
    method: "POST",
    headers: { "X-SimpSDR": "1", "X-Settings": value },
  });
  if (!r.ok) throw new Error(tr("Could not save settings."));
}
$("stationForm").onsubmit = async (e) => {
  e.preventDefault();
  try {
    const times = $("schedule")
      .value.split(",")
      .filter((s) => s.trim())
      .map((s) => {
        const parts = s
          .trim()
          .match(/^([01]?\d|2[0-3]):([0-5]\d)\s+(40|20|15|10)m?$/i);
        if (!parts) throw new Error(tr("Use HH:MM followed by the band."));
        return +parts[1] * 60 + +parts[2] + ":" + parts[3];
      });
    if (new Set(times.map((t) => t.split(":")[0])).size !== times.length)
      throw new Error(tr("Select one band per minute."));
    await saveOption(
      "options",
      [
        +$("iqBalance").checked,
        +$("rigPort").value,
        +$("udpPort").value,
        +$("reference").value,
        times.join(","),
        +$("iqProfile").checked,
      ].join("/"),
    );
    $("stationDialog").close();
  } catch (err) {
    $("stationError").textContent = err.message;
  }
};
$("calibrate").onclick = () => {
  if (
    measured === null ||
    !referenceHz ||
    remote ||
    +$("reference").value !== referenceHz
  )
    return;
  const value = Math.round(10 * (+$("ppm").value - (measured * 1e6) / hz));
  if (Math.abs(value) > 2000) return;
  send("ppm/" + value);
};
function summary(a) {
  lastHealth = a;
  measured = a[7] ? Number(a[7]) : null;
  uiText("drift", () => measured !== null
      ? tr("{0} Hz reference · {1} Hz error", referenceHz, a[7])
      : tr("Use a stable reference in the passband within 50 Hz of its expected frequency."));
  $("calibrate").disabled =
    remote ||
    measured === null ||
    !referenceHz ||
    +$("reference").value !== referenceHz;
  uiText("metrics", () => [
    tr("Input overflows     ") + a[1],
    tr("Peak decoder queue  ") + a[2] + tr(" / 50 blocks"),
    tr("Decoder restarts    ") + a[3],
    tr("PLL relocks         ") + a[4],
    tr("Web sessions        ") + a[5],
    tr("Audio listeners     ") + a[6] + " / 8",
    $("drift").textContent,
  ].join("\n"));
  $("healthBtn").classList.toggle(
    "warn",
    +a[1] > 0 || +a[2] > 25 || +a[3] > 0 || +a[4] > 0,
  );
}
function toolEvent(a) {
  switch (a[0]) {
    case "live":
    case "demo":
    case "wait":
    case "boot":
      measured = null;
      lastHealth = [];
      uiText("metrics", () => tr("Waiting for samples"));
      $("calibrate").disabled = true;
      return false;
    case "validation":
      $("callLevel").value = a[1];
      $("contestCq").checked = a[2] === "1";
      $("clusterCq").checked = a[3] === "1";
      $("aging").value = a[4];
      uiText("callCount", () => tr("{0} master calls", Number(a[5]).toLocaleString()));
      $("callLevel").onchange();
      for (const t of tracks.values()) if (t.row) setLabels(t, "");
      markers();
      cwChart.update();
      break;
    case "health":
      summary(a);
      break;
    case "links":
      uiText("linkStatus", () => [
        "Hamlib " + (+a[1] < 0 ? tr("port busy") : +a[1] || tr("off")),
        tr("{0} clients", a[3]),
        "WSJT-X " + (+a[2] < 0 ? tr("unavailable") : +a[2] || tr("off")),
      ].join(" · "));
      break;
    case "clock":
      uiText("clockCheck", () => a[1]
        .replace(/^([+-]\d+) ms UTC offset/, (_, ms) => tr("{0} ms UTC offset", ms))
        .replace(" · Check system clock", tr(" · Check system clock"))
        .replace("NTP unavailable", tr("NTP unavailable")));
      $("clockCheck").classList.toggle("warn", a[1].includes("Check"));
      break;
    case "options":
      stationOptions = a;
      if (referenceHz !== +a[4]) {
        measured = null;
        lastHealth = [];
        $("calibrate").disabled = true;
      }
      referenceHz = +a[4];
      break;
    case "record": {
      recording = a[1] === "1";
      $("recFormat").disabled = recording;
      $("recordBtn").setAttribute("aria-pressed", String(recording));
      $("recordBtn").textContent = recording ? "■ " + a[3] + "s" : "● IQ";
      const recordMessage = () => {
        if (a[2].startsWith("Saved ")) return tr("Saved {0}", a[2].slice(6));
        if (a[2].startsWith("Recording failed: "))
          return tr("Recording failed: {0}", a[2].slice("Recording failed: ".length));
        return tr(a[2]);
      };
      uiText("recordInfo", () => recordMessage() + " · " + a[3] + " s");
      $("recordStatus").hidden = recording || a[2].startsWith("Saved ");
      uiText("recordStatus", () => ($("recordStatus").title = recordMessage()));
      break;
    }
    case "decoder":
    case "display":
      restoreView(a);
      break;
    default:
      return false;
  }
  return true;
}
const plot = $("plot");
let zoomStream = null,
  detailTime = -Infinity;
function highResolution() {
  if (zoom <= 4) {
    zoomStream?.close();
    zoomStream = null;
    detailTime = -Infinity;
  } else if (!zoomStream) {
    zoomStream = new EventSource("/events/cw");
    zoomStream.onmessage = (e) => {
      const split = e.data.indexOf("|");
      if (+e.data.slice(0, split) !== hz || performance.now() - detailTime < 48)
        return;
      const row = e.data.slice(split + 1);
      if (row.length !== rate / 10) return;
      detailTime = performance.now();
      fft(Array.from(row, (c) => 2 * (c.charCodeAt(0) - 33) - 160));
    };
  }
}
function changeZoom(value, anchor = 0.5, origin = pan) {
  const next = Math.min(256, Math.max(1, value));
  const limit = 0.5 - 0.5 / next;
  pan = Math.max(
    -limit,
    Math.min(limit, origin + (anchor - 0.5) * (1 / zoom - 1 / next)),
  );
  zoom = next;
  highResolution();
  $("zoomReset").textContent = zoom + "×";
  $("span").textContent = rate / zoom / 1000 + " kHz";
  waterfall(water, "receiver", true);
  layout();
}
function fraction(e) {
  return (e.clientX - plot.getBoundingClientRect().left) / plot.clientWidth;
}
plot.addEventListener(
  "wheel",
  (e) => {
    if ($("controls").disabled) return;
    e.preventDefault();
    changeZoom(zoom * (e.deltaY > 0 ? 0.5 : 2), fraction(e));
  },
  { passive: false },
);
let dragPlot = null,
  clickTimer;
plot.onpointerdown = (e) => {
  if (e.button !== 0 || $("controls").disabled || e.target.closest(".marker"))
    return;
  dragPlot = { start: fraction(e), p: pan, moved: false };
  plot.setPointerCapture(e.pointerId);
};
plot.addEventListener("pointermove", (e) => {
  if (!dragPlot) return;
  const delta = dragPlot.start - fraction(e);
  if (Math.abs(delta) * plot.clientWidth > 3) dragPlot.moved = true;
  if (dragPlot.moved) changeZoom(zoom, 0.5, dragPlot.p + delta / zoom);
});
plot.onpointerup = (e) => {
  if (dragPlot && !dragPlot.moved && $("clickTune").checked && !remote) {
    const freq = Math.round(rfAt(fraction(e)));
    clearTimeout(clickTimer);
    clickTimer = setTimeout(() => send("tune/" + freq), 300);
  }
  dragPlot = null;
};
plot.onpointercancel = () => (dragPlot = null);
plot.ondblclick = (e) => {
  if (!e.target.closest(".marker")) {
    clearTimeout(clickTimer);
    changeZoom(1);
  }
};
$("zoomReset").onclick = () => changeZoom(1);
$("hold").onclick = () => {
  const on = $("hold").getAttribute("aria-pressed") !== "true";
  $("hold").setAttribute("aria-pressed", String(on));
  peaks = on ? spectrum.slice() : [];
  draw(spectrum);
  saveView();
};
$("palette").onchange = () => waterfall(water, "receiver", true);
const fields = decoderWindow
  ? [
      "tone",
      "widthHz",
      "volume",
      "snap",
      "autoListen",
      "wanted",
      "cwSize",
      "cwLabels",
      "cwSpan",
      "myCall",
      "grid",
      "separators",
      "hideDup",
      "cqOnly",
    ]
  : ["recFormat", "average", "palette", "speed", "clickTune", "wantedMain"];
let saveTimer;
function saveView() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    const data = {
      ranges: [...ranges],
      water: !water.hidden,
      hold: $("hold").getAttribute("aria-pressed") === "true",
    };
    for (const id of fields) {
      const el = $(id);
      data[id] = el.type === "checkbox" ? el.checked : el.value;
    }
    saveOption(
      decoderWindow ? "decoder" : "display",
      encodeURIComponent(JSON.stringify(data)),
    ).catch((err) => ($("error").textContent = err.message));
  }, 200);
}
function restoreView(a) {
  if (a[0] !== (decoderWindow ? "decoder" : "display")) return;
  try {
    const data = JSON.parse(decodeURIComponent(a[1]));
    for (const id of fields) {
      const el = $(id);
      if (el.type === "checkbox") el.checked = data[id] === true;
      else if (
        typeof data[id] === "string" &&
        (!el.options || [...el.options].some((o) => o.value === data[id]))
      )
        el.value = data[id];
    }
    for (const [key, r] of data.ranges || [])
      if (
        [...modes, "receiver"].includes(key) &&
        Number.isInteger(r.low) &&
        Number.isInteger(r.high) &&
        r.low >= -155 &&
        r.high <= 0 &&
        r.high - r.low >= 5
      )
        ranges.set(key, r);
    if (!decoderWindow) {
      water.hidden = data.water === false;
      $("hold").setAttribute("aria-pressed", String(data.hold === true));
    } else $("cwSize").oninput();
    syncLevels();
    layout();
  } catch {}
}
for (const id of fields) $(id).addEventListener("change", saveView);
for (const id of ["scaleLow", "scaleHigh"])
  $(id).addEventListener("input", saveView);
for (const id of ["scaleAuto", "waterMenu", "resetView"])
  $(id).addEventListener("click", saveView);

let audioStream = null,
  audioContext = null,
  volumeNode = null;
function stopAudio() {
  audioStream?.abort();
  audioStream = null;
  audioContext?.close();
  audioContext = null;
  volumeNode = null;
  uiText("audioBtn", () => tr("Listen"));
  $("audioBtn").setAttribute("aria-pressed", "false");
}
async function playAudio() {
  if (!locked || !decoderWindow) return;
  stopAudio();
  const stream = (audioStream = new AbortController());
  try {
    const context = (audioContext = new AudioContext());
    const gain = (volumeNode = context.createGain());
    gain.connect(context.destination);
    gain.gain.value = +$("volume").value / 100;
    const tone = Math.max(
      300,
      Math.min(1200, Math.round(+$("tone").value || 650)),
    );
    uiText("audioBtn", () => tr("Mute"));
    $("audioBtn").setAttribute("aria-pressed", "true");
    await context.resume();
    const response = await fetch("/listen/" + tone + "/" + $("widthHz").value, {
      signal: stream.signal,
    });
    if (!response.ok) throw Error();
    const reader = response.body.getReader();
    let next = 0,
      block = new Float32Array(600),
      i = 0,
      low = null;
    while (!stream.signal.aborted) {
      const { value, done } = await reader.read();
      if (done) break;
      for (const byte of value) {
        if (low === null) {
          low = byte;
          continue;
        }
        block[i++] = ((((byte << 8) | low) << 16) >> 16) / 32768;
        low = null;
        if (i !== block.length) continue;
        i = 0;
        if (next > context.currentTime + 0.4) continue;
        const buffer = context.createBuffer(1, block.length, 12000);
        buffer.copyToChannel(block, 0);
        const src = context.createBufferSource();
        src.buffer = buffer;
        src.connect(gain);
        if (next < context.currentTime) next = context.currentTime + 0.08;
        src.start(next);
        next += buffer.duration;
      }
    }
  } catch (e) {
    if (!stream.signal.aborted)
      $("error").textContent =
        tr("Listening unavailable. Check the selected carrier and audio device.");
  } finally {
    if (audioStream === stream) stopAudio();
  }
}
$("audioBtn").onclick = () => (audioStream ? stopAudio() : playAudio());
$("volume").oninput = () => {
  if (volumeNode) volumeNode.gain.value = +$("volume").value / 100;
};
for (const id of ["tone", "widthHz"])
  $(id).onchange = () => {
    if (audioStream) playAudio();
  };
$("zero").onclick = () => {
  if (!locked) return;
  const target = cwChart.peakAt(locked.freq);
  if (target !== locked.freq) lock(pendingTrack(target));
};
function soundControls() {
  $("audioBtn").disabled = $("zero").disabled = !locked;
  if (!locked && audioStream) stopAudio();
}

let spots = [];
function showSpots() {
  const q = $("spotSearch").value.toUpperCase(),
    mode = $("spotMode").value;
  $("spotText").textContent =
    spots
      .filter(
        (s) =>
          s.toUpperCase().includes(q) &&
          (!mode || s.includes(" " + mode + " ")),
      )
      .join("\n") || tr("No matching spots");
}
$("spotSearch").oninput = $("spotMode").onchange = showSpots;
$("spotRefresh").onclick = async () => {
  spots = (await (await fetch("/spots")).text()).trimEnd().split(/\r?\n/);
  showSpots();
};
$("spotMenu").onclick = () => {
  showDialog("spotDialog");
  $("spotRefresh").click();
};
function stats() {
  const totals = new Map(),
    slots = new Map();
  for (const r of reports) {
    const label = new Date(r.slot).toISOString().slice(11, 19) + "   " + r.mode;
    slots.set(label, (slots.get(label) || 0) + 1);
    totals.set(r.mode, (totals.get(r.mode) || 0) + 1);
  }
  $("statsText").textContent =
    [...totals].map(([m, n]) => m + "  " + n).join("   ") +
    "\n\n" +
    [...slots]
      .reverse()
      .map(([m, n]) => m.padEnd(20) + n)
      .join("\n");
}
$("statsBtn").onclick = () => {
  stats();
  showDialog("statsDialog");
};
$("adif").onclick = () => {
  const tag = (name, value) => "<" + name + ":" + value.length + ">" + value;
  let text = "SimpSDRdrv received signals <EOH>\r\n";
  for (const r of reports) {
    if (r.mode !== selected) continue;
    const call = senderOf(r);
    if (!call) continue;
    const stamp = new Date(r.slot).toISOString().replace(/\D/g, "");
    text +=
      tag("CALL", call) +
      tag("QSO_DATE", stamp.slice(0, 8)) +
      tag("TIME_ON", stamp.slice(8, 14)) +
      tag("FREQ", (r.freq / 1e6).toFixed(6)) +
      tag("BAND", bandName()) +
      tag("MODE", r.mode === "FT4" ? "MFSK" : r.mode) +
      (r.mode === "FT4" ? tag("SUBMODE", "FT4") : "") +
      tag("SWL", "Y") +
      tag("COMMENT", r.text) +
      "<EOR>\r\n";
  }
  const link = document.createElement("a");
  link.href = URL.createObjectURL(
    new Blob([text], { type: "application/octet-stream" }),
  );
  link.download = "SimpSDRdrv-" + selected + ".adi";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
};
for (const id of ["wanted", "wantedMain"])
  $(id).oninput = () => {
    for (const t of tracks.values()) {
      t.row.classList.toggle("wanted", isWanted(t.call));
    }
    markers();
    cwChart.update();
  };
function clusterClients(a) {
  const old = $("clients").value;
  $("clients").replaceChildren(
    ...(a[12] || "")
      .split(",")
      .filter(Boolean)
      .map((c) => new Option(c, c.split(" ")[0])),
  );
  if ([...$("clients").options].some((o) => o.value === old))
    $("clients").value = old;
  $("disconnect").disabled = !$("clients").value;
  uiText("rbnState", () => a[11] || (a[9] ? a[9] + " · " + a[10] + " · " + tr("Listening") : tr("Off")));
  uiText("rbnBtn", () => a[9] ? tr("Stop feed") : tr("Start feed"));
}
$("rbnBtn").onclick = async () => {
  try {
    await saveOption(
      "rbn",
      dx[9]
        ? "OFF"
        : $("rbnCall").value.trim() + " " + $("rbnGrid").value.trim(),
    );
  } catch {
    uiText("rbnState", () => tr("Check callsign and Maidenhead grid."));
  }
};
$("disconnect").onclick = () => saveOption("disconnect", $("clients").value);

$("callLevel").onchange = () => {
  uiText("callHelp", () => [
    tr("One clear copy of any plausible call."),
    tr("One clear copy for a listed call, two for an unlisted call."),
    tr("One clear copy for a listed call, three for an unlisted call."),
    tr("Two clear copies and a match in the master list."),
  ][+$("callLevel").value]);
};
$("applyCalls").onclick = async () => {
  if (!$("aging").reportValidity() || !$("aging").value) return;
  try {
    await saveOption("calls", [$("callLevel").value, +$("contestCq").checked,
      +$("clusterCq").checked, $("aging").value].join("/"));
    $("callInfo").textContent = tr("Validation settings applied.");
  } catch (e) { $("callInfo").textContent = e.message; }
};
async function changeCalls(value, body) {
  $("callInfo").textContent = tr("Updating callsign database…");
  try {
    const r = await fetch("/calls/file", {
      method: "POST", headers: { "X-SimpSDR": "1", "X-Settings": value }, body,
    });
    if (!r.ok) throw new Error(value === "update" ? tr("SCP update unavailable. Check your connection and exit demo mode.") : tr("Use a readable callsign list up to 16 MiB."));
    $("callInfo").textContent = tr("Callsign database updated.");
  } catch (e) { $("callInfo").textContent = e.message; }
}
$("importCalls").onclick = () => $("callFile").click();
$("callFile").onchange = e => {
  const file = e.target.files[0];
  if (file) changeCalls(file.name.toLowerCase().endsWith(".dta") ? "dta" : "text", file);
  e.target.value = "";
};
$("removeCalls").onclick = () => changeCalls("remove");
$("updateCalls").onclick = () => changeCalls("update");
