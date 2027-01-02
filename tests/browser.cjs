// Optional browser integration test. No display or WebView is needed.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { once } = require("node:events");

async function test() {
  const env = { ...process.env };
  const fs = require("node:fs");
  const path = require("node:path");
  const tmp = fs.mkdtempSync(
    path.join(require("node:os").tmpdir(), "simp-browser-"),
  );
  env.HOME = tmp;
  env.LOCALAPPDATA = env.APPDATA = tmp;
  env.SIMPSDR_RECORDINGS = tmp;
  delete env.DISPLAY;
  delete env.WAYLAND_DISPLAY;
  const server = spawn(
    process.env.EXE || "target/release/SimpSDRdrv",
    ["--demo", "--headless"],
    { env, stdio: ["ignore", "pipe", "inherit"] },
  );
  let browser;
  const errors = [];
  try {
    const [data] = await once(server.stdout, "data");
    const url = String(data).trim().split(/\s+/).at(-1);
    browser = await chromium.launch({
      executablePath: process.env.CHROMIUM || "/usr/bin/ungoogled-chromium",
      headless: true,
      env,
    });
    const context = await browser.newContext({
      locale: "en-US",
      viewport: { width: 1120, height: 720 },
    });
    context.setDefaultTimeout(6000);
    context.on("page", (p) =>
      p.on("pageerror", (e) => {
        errors.push(e.message);
        console.error(e);
      }),
    );
    const main = await context.newPage();
    await main.goto(url);
    await main.waitForSelector('#focus [data-mode="CW"]');
    function workers() {
      const windows = process.platform === "win32";
      const lines = execFileSync(
        windows ? "powershell.exe" : "ps",
        windows
          ? ["-NoProfile", "-Command",
             `Get-CimInstance Win32_Process -Filter "ParentProcessId=${server.pid}" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }`]
          : ["--ppid", String(server.pid), "-o", "pid=,args="],
        { encoding: "utf8" },
      )
        .trim()
        .split(/\r?\n/);
      assert.equal(lines.length, 4, lines.join("\n"));
      for (const mode of ["CW", "FT8", "FT4", "WSPR"])
        assert.equal(
          lines.filter((l) => l.includes("--decoder " + mode)).length,
          1,
        );
      return lines.map((l) => l.trim().split(/\s+/)[0]).sort();
    }
    const before = workers();
    const chooseLanguage = async (value, lang) => {
      await main.click("#languageMenu");
      await main.click(`[data-language="${value}"]`);
      await main.waitForSelector(
        `html[lang="${lang}"] [data-language="${value}"][aria-checked="true"]`,
        { state: "attached" },
      );
    };
    assert.equal(await main.getAttribute('[data-language="system"]', "aria-checked"), "true");
    const chinese = await browser.newPage({ locale: "zh-CN" });
    await chinese.goto(url);
    await chinese.waitForSelector('html[lang="zh-CN"] #focus button');
    assert.equal(await chinese.textContent("#languageMenu"), "语言");
    await chooseLanguage("en", "en");
    await chinese.waitForSelector('html[lang="en"]');
    await chinese.reload();
    await chinese.waitForSelector('html[lang="en"] #focus button');
    await chooseLanguage("system", "en");
    await chinese.waitForSelector('html[lang="zh-CN"]');
    await chinese.close();
    await main.waitForSelector("#scaleAuto:enabled");
    assert.equal(await main.locator("#scale").count(), 0);
    const limits = (page) =>
      page.evaluate(() =>
        [$("lowValue").value, $("highValue").value].map(Number),
      );
    await main.locator("#scaleLow").press("ArrowRight");
    assert.deepEqual(await limits(main), [-124, -60]);
    await main.locator("#scaleHigh").press("Home");
    assert.deepEqual(await limits(main), [-124, -119]);
    await main.locator("#scaleLow").press("End");
    assert.deepEqual(await limits(main), [-124, -119]);
    const pixels = await main.evaluate(() => {
      // One transient should not set the scale for the whole band.
      for (let i = 0; i < 9; i++) fft([-110, -90, i === 8 ? 0 : -70]);
      const sample = () => w.getImageData(400, 6, 1, 1).data[1];
      const previous = sample();
      $("scaleAuto").click();
      const current = sample();
      for (let i = 0; i < 10; i++) fft([-150, -30]);
      return [previous, current];
    });
    assert.ok(pixels[0] > 220 && pixels[1] > 120 && pixels[1] < 130);
    assert.deepEqual(await limits(main), [-115, -65]);
    if (process.env.MAIN_SCREENSHOT)
      await main.screenshot({ path: process.env.MAIN_SCREENSHOT });
    await main.click("#hold");
    await main.waitForFunction(() => peaks.length > 0);
    await main.hover("#scope");
    await main.mouse.wheel(0, -120);
    await main.waitForFunction(() => zoom === 2);
    const scopeBox = await main.locator("#scope").boundingBox();
    await main.mouse.move(scopeBox.width / 2, scopeBox.y + 36);
    await main.mouse.down();
    await main.mouse.move(scopeBox.width / 2 + 80, scopeBox.y + 36);
    await main.mouse.up();
    await main.waitForFunction(() => pan < 0);
    await main.evaluate(() => changeZoom(16));
    await main.waitForFunction(() => spectrum.length === 9600);
    await main.click("#zoomReset");
    await main.click("#hold");
    await main.click("#healthBtn");
    await main.waitForSelector("#healthDialog[open]");
    await main.waitForFunction(() =>
      $("metrics").textContent.includes("Decoder"),
    );
    await main.keyboard.press("Escape");
    await main.click('#menus > div > button:text-is("Receiver")');
    await main.click("#stationMenu");
    await main.fill("#reference", "7029500");
    assert(await main.isChecked("#iqProfile"));
    assert(!(await main.isChecked("#iqBalance")));
    await main.uncheck("#iqProfile");
    await main.check("#iqBalance");
    await main.click("#stationForm button.primary");
    await main.waitForFunction(
      () => measured !== null && Math.abs(measured) < 0.1,
    );
    await main.waitForFunction(() => stationOptions[6] === "0");
    await main.selectOption("#recFormat", "2");
    await main.click("#recordBtn");
    await main.waitForFunction(
      () => recording && $("recordInfo").textContent.includes(".flac"),
    );
    await main.click("#recordBtn");
    await main.waitForFunction(
      () => !recording && $("recordInfo").textContent.includes("Saved"),
    );
    const openReports = async () => {
      await main.click('#menus > div > button:text-is("DX Cluster")');
      await main.click("#reportMenu");
      await main.waitForSelector("#reportDialog[open]");
    };
    await openReports();
    assert.match(await main.innerText("#reportState"), /Demo mode/);
    await main.check("#reportPsk");
    await main.check("#reportWspr");
    await main.click("#reportApply");
    await main.waitForSelector("#reportError:not(:empty)");
    await main.fill("#reportCall", "n0abc");
    await main.fill("#reportGrid", "fn42ab");
    await main.click("#reportApply");
    await main.waitForFunction(
      () => reportSettings.slice(1, 6).join() === "N0ABC,FN42AB,1,1,1",
    );
    const [cw] = await Promise.all([
      main.waitForEvent("popup"),
      main.click('#focus [data-mode="CW"]'),
    ]);
    await chooseLanguage("zh-CN", "zh-CN");
    await cw.waitForSelector('html[lang="zh-CN"] #cwFall');
    assert.equal(await cw.textContent("#audioBtn"), "监听");
    assert.equal(await main.textContent("#skimMenu"), "停止解码");
    assert.equal(await main.getAttribute("#gear", "aria-label"), "接收机设置");
    const second = await context.newPage();
    await second.goto(url + "#decoder-CW");
    await second.waitForFunction(
      () => reportSettings.slice(1, 6).join() === "N0ABC,FN42AB,1,1,1",
    );
    await openReports();
    assert.equal(await main.inputValue("#reportGrid"), "FN42AB");
    await main.click("#reportStop");
    await second.waitForFunction(
      () => reportSettings.slice(1, 5).join() === ",,0,0",
    );
    await second.waitForSelector('html[lang="zh-CN"] #cwFall');
    await chooseLanguage("system", "en");
    await cw.waitForSelector('html[lang="en"] #cwFall');
    assert.equal(await main.textContent("#skimMenu"), "Stop decoding");
    await cw.waitForSelector("#cwFall");
    await cw.evaluate(() => cwChart.reveal(7029500));
    await cw.waitForFunction(() => {
      const c = $("cwFall");
      return (
        c
          .getContext("2d")
          .getImageData(c.width - 1, Math.floor(c.height / 2), 1, 1).data[0] >
        200
      );
    });
    await cw.click("#scaleAuto");
    const cwRange = await limits(cw);
    assert.ok(cwRange[1] - cwRange[0] >= 30);
    const box = await cw.locator("#cwFall").boundingBox();
    await cw.mouse.click(
      box.x + box.width / 2,
      box.y + Math.floor(box.height / 2),
    );
    for (const page of [cw, main, second])
      await page.waitForFunction(
        () => locked?.confirmed && Math.abs(locked.freq - 7029500) < 10,
      );
    await main.waitForSelector(".marker.locked");
    await cw.click("#audioBtn");
    await cw.waitForFunction(
      () => audioContext?.state === "running" && audioStream,
    );
    await main.waitForFunction(() => lastHealth[6] === "1");
    await cw.click("#audioBtn");
    await cw.waitForFunction(() => !audioStream);
    await cw.click("#cwSettings");
    assert.equal(await cw.inputValue("#callLevel"), "1");
    await cw.selectOption("#callLevel", "3");
    await cw.click("#applyCalls");
    await main.waitForFunction(() => $("callLevel").value === "3");
    await cw.setInputFiles("#callFile", {
      name: "master.scp", mimeType: "text/plain",
      buffer: Buffer.from("K1ABC\n".repeat(1800) + "W9XYZ\n")
    });
    await main.waitForFunction(() => $("callCount").textContent === "2 master calls");
    await cw.click("#removeCalls");
    await main.waitForFunction(() => $("callCount").textContent === "0 master calls");
    await cw.selectOption("#callLevel", "1");
    await cw.click("#applyCalls");
    await main.waitForFunction(() => $("callLevel").value === "1");
    await cw.keyboard.press("Escape");
    const carrier = main.locator(".marker.locked");
    assert.equal(await carrier.textContent(), "");
    assert.equal(await carrier.getAttribute("title"), "CW carrier");
    await main.evaluate(() =>
      decode("CW|TEXT|7|7029500|17|21|CQ CQ DE K1ABC K1ABC K".split("|")),
    );
    assert.equal(await main.evaluate(() => tracks.get("7").call), "");
    await main.evaluate(() => decode("CW|CALL|7|7029500|17|21|K1ABC:2:0:CQ:1".split("|")));
    assert.equal(await carrier.textContent(), "K1ABC");
    assert.equal(await carrier.getAttribute("title"), "K1ABC · 21 WPM");
    const checkMarker = async () => {
      const marker = await main.locator(".marker.locked").boundingBox();
      const scope = await main.locator("#scope").boundingBox();
      assert.equal(marker.y, scope.y);
      assert.ok(marker.height > 0 && marker.height <= scope.height - 20);
      if (await main.isVisible("#water")) {
        const water = await main.locator("#water").boundingBox();
        const hit = await main.evaluate(
          ([x, y]) => document.elementFromPoint(x, y).id,
          [marker.x + marker.width / 2, water.y + 4],
        );
        assert.equal(hit, "water");
      }
    };
    await checkMarker();
    await main.evaluate(() => $("waterMenu").click());
    await checkMarker();
    await main.evaluate(() => $("waterMenu").click());
    await checkMarker();
    await main.setViewportSize({ width: 900, height: 640 });
    await checkMarker();
    await main.setViewportSize({ width: 1120, height: 720 });
    await cw.evaluate(() =>
      decode("CW|TEXT|7|7029500|17|21|CQ CQ DE K1ABC K1ABC K".split("|")),
    );
    assert.equal(await cw.evaluate(() => tracks.get("7").call), "");
    await cw.evaluate(() => decode("CW|CALL|7|7029500|17|21|K1ABC:2:0:CQ:1".split("|")));
    await cw.waitForSelector("#cwMap button");
    assert.match(await cw.innerText("#transcript"), /K1ABC/);
    await cw.waitForFunction(() => entity("K1ABC", regions).includes("CQ"));
    await cw.evaluate(() => {
      $("wanted").value = "K1*";
      $("wanted").oninput();
    });
    assert.ok(await cw.locator("#cwMap .wanted").count());
    if (process.env.SCREENSHOT)
      await cw.screenshot({ path: process.env.SCREENSHOT });
    await cw.keyboard.press("F4");
    await cw.waitForSelector("#cwList[open]");
    await cw.keyboard.press("Escape");
    await second.click("#unlock");
    await main.waitForFunction(() => !locked);
    for (const mode of ["FT8", "FT4", "WSPR", "CW"]) {
      await cw.click('#focus [data-mode="' + mode + '"]');
      await cw.waitForFunction((m) => selected === m, mode);
      if (mode === "CW") assert.deepEqual(await limits(cw), cwRange);
      else {
        assert.deepEqual(await limits(cw), [-125, -60]);
        await cw.click("#scaleAuto");
        const [low, high] = await limits(cw);
        assert.ok(low >= -155 && high <= 0 && high - low >= 30);
      }
    }
    await cw.click('#focus [data-mode="FT8"]');
    await cw.evaluate(() => {
      const row =
        "FT8|MSG|7075197|-3.1|0.8|CQ DX F5RXL IN94|1700000010000|0".split("|");
      decode(row);
      decode(row);
    });
    await cw.waitForFunction(() => $("digital").children.length === 2);
    await cw.check("#hideDup");
    await cw.waitForFunction(() => $("digital").children.length === 1);
    await cw.click("#statsBtn");
    assert.match(await cw.innerText("#statsText"), /FT8  2/);
    await cw.keyboard.press("Escape");
    const [download] = await Promise.all([
      cw.waitForEvent("download"),
      cw.click("#adif"),
    ]);
    assert.match(
      fs.readFileSync(await download.path(), "utf8"),
      /<CALL:5>F5RXL/,
    );
    await cw.click('#focus [data-mode="CW"]');
    assert.deepEqual(workers(), before);
    await second.close();
    assert.deepEqual(workers(), before);
    // The alternate 15 m window has all digital modes and no CW overlap.
    await main.evaluate(() => send("tune/21114000"));
    await cw.waitForFunction(() => hz === 21114000 && selected === "FT8");
    assert.deepEqual(await cw.evaluate(() => active), ["FT8", "FT4", "WSPR"]);
    assert.ok(await cw.isHidden("#cwPane"));
    await cw.click('#focus [data-mode="CW"]');
    await cw.waitForFunction(() => hz === 21054000 && selected === "CW");
    assert.deepEqual(await cw.evaluate(() => cwRange), [21006000, 21060000]);
    await cw.evaluate(() => send("pin/21060000"));
    await cw.waitForFunction(() => cwChart.hasSamples());
    assert.equal(await cw.evaluate(() => locked), null);
    await cw.close();
    assert.deepEqual(errors, []);
    console.log(
      "Shared CW lock, waterfall, transcript, mode switching and worker PIDs verified",
      before,
    );
  } finally {
    await browser?.close();
    if (server.kill()) await once(server, "exit");
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}
test().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
