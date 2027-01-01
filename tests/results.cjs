// Run the embedded formatter with a minimal DOM and fixed UTC slots.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const fields = {};
const $ = (id) =>
  (fields[id] ??= {
    value: "",
    scrollTop: 0,
    clientHeight: 100,
    scrollHeight: 0,
    replaceChildren(...rows) {
      this.rows = rows;
    },
  });
const context = vm.createContext({
  $,
  tr: (text) => text, // English labels in this isolated formatter test.
  decoderWindow: false,
  replaying: true,
  selected: "FT8",
  hz: 7042000,
  plan: [7042000, 7074000, 7047500, 7038600],
  modeDial: (mode) => ({ FT8: 7074000, FT4: 7047500, WSPR: 7038600 })[mode],
  document: { createElement: () => ({}) },
  renderDetail: () => {},
});
vm.runInContext(fs.readFileSync("src/results.js", "utf8"), context);
context.decoderWindow = true;
context.readCountries(fs.readFileSync("engines/vendor/cty.dat", "utf8"));
$("myCall").value = "K1JT";
$("grid").value = "EM73";
$("separators").checked = true;
for (const line of [
  "FT8|MSG|7075197|-3|0.8|CQ F5RXL IN94|1700000010000|0",
  "FT8|MSG|7075500|-15|0.3|K1JT HA0DU KN07|1700000025000|0",
  "FT4|MSG|7048016|-5|0.3|CQ AD9DU EN52|1700000027500|0",
  "WSPR|MSG|7040064|-22|0.1|K2GP BL11 30|1700000040000|2",
])
  context.report(line.split("|"), Date.now());
context.filterMessages();
const rows = () => $("digital").rows;
assert.equal(
  rows()[0].textContent,
  "221330  -3  0.8 1197 ~  CQ F5RXL IN94       France",
);
assert.equal(rows()[0].className, "cq");
assert.equal(rows()[1].className, "divider");
assert.equal(rows()[2].className, "mine");
assert.equal($("rxLines").rows.length, 1);
rows()[0].ondblclick();
assert.equal($("rxHz").value, 1197);
assert.equal($("rxLines").rows.length, 2);
context.selected = "FT4";
context.filterMessages();
assert.equal(rows().length, 1);
assert.equal(
  rows()[0].textContent,
  "221347  -5  0.3  516 +  CQ AD9DU EN52       U.S.A.",
);
context.selected = "WSPR";
context.filterMessages();
assert.equal($("rxPane").hidden, true);
assert.equal(
  rows()[0].textContent,
  "2214  -22   0.1    7.040064    2   K2GP          BL11     30   7090",
);
$("grid").value = "";
context.filterMessages();
assert.ok(rows()[0].textContent.endsWith("30"));
context.clearReports();
assert.equal(rows().length, 0);
