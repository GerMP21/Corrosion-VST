// Headless Chromium check of the web app's canvas at device pixel ratios 1,
// 1.5 and 2 (`fix-web-canvas-dpr`). In the same 1600 x 1000 CSS px window,
// at every ratio:
//   - the canvas is at least as tall, in CSS px, as the editor's content
//     (the editor's own number, `corrosionContentHeight`), so every panel
//     and the keyboard can be scrolled to;
//   - its CSS height equals the one at ratio 1 within 2 CSS px (at ratio 1
//     CSS px and physical px are the same, so that height can't hide a
//     ratio bug);
//   - its drawing buffer is its CSS size times the ratio, within one pixel,
//     so text and lines are drawn at the screen's resolution.
// Each ratio is read three times, 400 ms apart, to catch a size that keeps
// changing. Exits non-zero naming the ratio and the numbers.
// Usage: node web/scripts/dpr.cjs http://localhost:8787/ (the site's base URL)
const { chromium } = require("playwright");

const RATIOS = [1, 1.5, 2];
const VIEWPORT = { width: 1600, height: 1000 };

const read = (page) =>
  page.evaluate(() => {
    const canvas = document.getElementById("editor");
    const rect = canvas.getBoundingClientRect();
    return {
      cssWidth: rect.width,
      cssHeight: rect.height,
      bufferWidth: canvas.width,
      bufferHeight: canvas.height,
      ratio: window.devicePixelRatio,
      content: window.corrosionContentHeight(),
      metrics: window.corrosionEditorMetrics(),
    };
  });

(async () => {
  const url = new URL("play/", process.argv[2] ?? "http://localhost:8787/").href;
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"] });
  const results = [];
  const failures = [];
  for (const ratio of RATIOS) {
    const context = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: ratio });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url);
    await page.waitForFunction(() => window.corrosionEditorReady, null, { timeout: 30000 });
    await page.waitForTimeout(1500);
    const samples = [];
    for (let i = 0; i < 3; i++) {
      samples.push(await read(page));
      await page.waitForTimeout(400);
    }
    await context.close();
    const last = samples[samples.length - 1];
    results.push({ ratio, ...last });
    const fail = (what) => failures.push(`ratio ${ratio}: ${what}`);
    if (Math.abs(last.ratio - ratio) > 1e-6) fail(`the page reports devicePixelRatio ${last.ratio}`);
    const heights = samples.map((s) => s.cssHeight);
    if (Math.max(...heights) - Math.min(...heights) > 1) fail(`the canvas height keeps changing: ${heights.join(", ")} CSS px`);
    if (last.cssHeight + 1 < last.content)
      fail(`the canvas is ${last.cssHeight} CSS px tall, the editor's content ${last.content.toFixed(1)} CSS px (cut off)`);
    for (const [axis, css, buffer] of [
      ["width", last.cssWidth, last.bufferWidth],
      ["height", last.cssHeight, last.bufferHeight],
    ]) {
      if (Math.abs(buffer - css * ratio) > 1)
        fail(`drawing buffer ${axis} ${buffer} px, CSS ${axis} ${css} x ${ratio} = ${(css * ratio).toFixed(1)} px`);
    }
    if (errors.length) fail(`page errors: ${errors.join("; ")}`);
  }
  await browser.close();
  const base = results[0];
  for (const r of results.slice(1)) {
    if (Math.abs(r.cssHeight - base.cssHeight) > 2)
      failures.push(`ratio ${r.ratio}: the canvas is ${r.cssHeight} CSS px tall, ${base.cssHeight} at ratio 1 (same window width)`);
  }
  console.log(JSON.stringify(results, null, 1));
  if (failures.length) {
    console.error("FAIL\n" + failures.join("\n"));
    process.exit(1);
  }
  console.log("PASS: the whole editor shows, sharp, at ratios " + RATIOS.join(", "));
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
