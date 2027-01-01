// WSJT-X receive panes. Each line is one selectable, fixed-width record.
const reports = [],
  entities = new Map(),
  regions = new Map(),
  rx = { FT8: 1500, FT4: 1500 };
const pad = (value, width) => String(value).padStart(width);
const bandName = () =>
  (hz < 11000000 ? 40 : hz < 19000000 ? 20 : hz < 24000000 ? 15 : 10) + "m";
function readCountries(data) {
  for (const record of data.split(";")) {
    const fields = record.trim().split(":");
    if (fields.length < 9 || fields[7].trim().startsWith("*")) continue;
    const name = fields[0].trim().replace(/^United States$/, "U.S.A.");
    for (const token of fields[8].split(",")) {
      const prefix = token.trim().match(/^=?[A-Z0-9/]+/)?.[0];
      if (prefix) {
        entities.set(prefix, name);
        const zone = token.match(/\((\d+)\)/)?.[1] || fields[1].trim();
        const continent = token.match(/\{([A-Z]+)\}/)?.[1] || fields[3].trim();
        regions.set(prefix, name + " · " + continent + " · CQ " + zone);
      }
    }
  }
}
function entity(call, db = entities) {
  if (!call) return "";
  if (db.has("=" + call)) return db.get("=" + call);
  for (let i = call.length; i; i--) {
    const name = db.get(call.slice(0, i));
    if (name) return name;
  }
  return "";
}
function locationOf(grid) {
  const g = grid.toUpperCase();
  if (!/^[A-R]{2}[0-9]{2}([A-X]{2})?$/.test(g)) return null;
  return [0, 1].map((i) => {
    const fine = g.length === 6 ? (g.charCodeAt(i + 4) - 64.5) / 24 : 0.5;
    return (
      (((g.charCodeAt(i) - 65) * 10 + Number(g[i + 2]) + fine - 90) *
        (2 - i) *
        Math.PI) /
      180
    );
  });
}
function distance(grid) {
  const a = locationOf($("grid").value),
    b = locationOf(grid);
  if (!a || !b) return "";
  const x =
    Math.sin((b[1] - a[1]) / 2) ** 2 +
    Math.cos(a[1]) * Math.cos(b[1]) * Math.sin((b[0] - a[0]) / 2) ** 2;
  return Math.round(12742 * Math.asin(Math.sqrt(Math.min(1, x))));
}
function report(a, stamp) {
  const mode = a[0],
    dial = modeDial(mode);
  const period = { FT8: 15000, FT4: 7500, WSPR: 120000 }[mode];
  const slot = a[6] ? Number(a[6]) : (Math.floor(stamp / period) - 1) * period;
  reports.push({
    mode,
    dial,
    slot,
    freq: +a[2],
    db: Math.round(+a[3]),
    dt: Number(a[4]).toFixed(1),
    text: a[5].trim(),
    drift: Number(a[7] || 0),
  });
  if (reports.length > 900) reports.shift();
  if (!replaying && mode === selected) scheduleResults();
}
let scheduled = false;
function scheduleResults() {
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    filterMessages();
  });
}
function wsprLine(r, time) {
  const parts = r.text.split(/\s+/),
    call = parts.shift(),
    power = parts.pop() ?? "",
    grid = parts.shift() ?? "";
  return (
    time.slice(0, 4) +
    pad(r.db, 5) +
    pad(r.dt, 6) +
    pad((r.freq / 1e6).toFixed(6), 12) +
    pad(r.drift, 5) +
    "   " +
    call.padEnd(14) +
    grid.padEnd(6) +
    pad(power, 5) +
    pad(distance(grid), 7)
  );
}
function listen(freq) {
  if (!(selected in rx)) return;
  rx[selected] = Math.max(0, Math.min(6000, Math.round(freq)));
  $("rxHz").value = rx[selected];
  filterMessages();
  renderDetail();
}
function senderOf(r) {
  const words = r.text.toUpperCase().replace(/[<>]/g, "").split(/\s+/);
  const candidates =
    r.mode === "WSPR"
      ? words.slice(0, 1)
      : words.slice(1, words[0] === "CQ" ? 3 : 2);
  return (
    candidates.find(
      (w) =>
        /^(?=.{3,12}$)[A-Z0-9/]*[0-9][A-Z]+(?:\/[A-Z0-9]+)?$/.test(w) &&
        w !== "RR73",
    ) || ""
  );
}
function filterMessages() {
  if (!decoderWindow || selected === "CW" || !plan.length) return;
  const wspr = selected === "WSPR";
  $("rxPane").hidden = $("ftOptions").hidden = $("bandTitle").hidden = wspr;
  $("gridOption").hidden = !wspr;
  $("bandHead").textContent = wspr
    ? tr("UTC    dB   DT     Freq     Drift  Call          Grid    dBm    km")
    : tr("  UTC   dB   DT Freq    Message");
  $("rxHead").textContent = $("bandHead").textContent;
  $("rxHz").value = rx[selected] ?? 1500;
  const me = $("myCall").value.trim().toUpperCase();
  const rows = [[], []];
  let previous;
  const decoded = new Set();
  for (const r of reports) {
    if (r.mode !== selected || r.dial !== modeDial(selected)) continue;
    const key = r.text + "|" + Math.round(r.freq / 10);
    if ($("hideDup").checked && decoded.has(key)) continue;
    decoded.add(key);
    const time = new Date(r.slot)
      .toISOString()
      .slice(11, 19)
      .replaceAll(":", "");
    const offset = r.freq - r.dial;
    const words = r.text.split(/\s+/);
    const cq = words[0] === "CQ" || words[0] === "QRZ";
    const mine = me && words.some((w) => w.replace(/[<>]/g, "") === me);
    const call = senderOf(r);
    const line = wspr
      ? wsprLine(r, time)
      : time +
        pad(r.db, 4) +
        pad(r.dt, 5) +
        pad(offset, 5) +
        (selected === "FT4" ? " +  " : " ~  ") +
        (cq ? r.text.padEnd(20) + entity(call) : r.text);
    function makeRow() {
      const el = document.createElement("div");
      el.textContent = line.trimEnd();
      el.className = mine ? "mine" : cq ? "cq" : "";
      if (!wspr) {
        el.title = tr("Double-click to set Rx frequency");
        el.ondblclick = () => listen(offset);
      }
      return el;
    }
    if (!wspr && (mine || Math.abs(offset - rx[selected]) <= 10))
      rows[1].push(makeRow());
    if (!wspr && $("cqOnly").checked && !cq && !mine) continue;
    if (
      previous !== undefined &&
      r.slot !== previous &&
      $("separators").checked
    ) {
      const sep = document.createElement("div");
      sep.className = "divider";
      sep.textContent = wspr
        ? " " + "-".repeat(62) + " " + bandName()
        : "------ " + bandName() + " - " + selected + " ------";
      rows[0].push(sep);
    }
    rows[0].push(makeRow());
    previous = r.slot;
  }
  for (const [i, id] of ["digital", "rxLines"].entries()) {
    const el = $(id),
      bottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 4;
    el.replaceChildren(...rows[i]);
    if (bottom) el.scrollTop = el.scrollHeight;
  }
}
function clearReports() {
  reports.length = 0;
  $("digital").replaceChildren();
  $("rxLines").replaceChildren();
}
if (typeof fetch !== "undefined") {
  fetch("/cty.dat")
    .then((r) => r.text())
    .then((t) => {
      readCountries(t);
      filterMessages();
      markers();
    })
    .catch(() => {});
}
if (decoderWindow) {
  for (const id of ["myCall", "grid", "cqOnly", "separators", "hideDup"]) {
    const field = $(id);
    const key = "simpsdr." + id;
    const prop = field.type === "checkbox" ? "checked" : "value";
    if (localStorage.getItem(key) !== null)
      field[prop] = JSON.parse(localStorage.getItem(key));
    field.oninput = () => {
      localStorage.setItem(key, JSON.stringify(field[prop]));
      scheduleResults();
    };
  }
  $("rxHz").onchange = () => listen(+$("rxHz").value);
  $("erase").onclick = () => {
    for (let i = reports.length - 1; i >= 0; i--)
      if (reports[i].mode === selected) reports.splice(i, 1);
    filterMessages();
  };
  for (const id of ["detail", "fall"])
    $(id).onclick = (e) => listen((e.offsetX * 3000) / $(id).clientWidth);
  for (const id of ["digital", "rxLines"])
    $(id).onscroll = () =>
      ($(id === "digital" ? "bandHead" : "rxHead").scrollLeft =
        $(id).scrollLeft);
}
