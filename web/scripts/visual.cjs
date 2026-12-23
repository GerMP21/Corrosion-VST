// Visual regression check of the editor (`add-test-infrastructure`). The web
// app draws the same egui editor as the plugin, so four fixed views of it in
// headless Chromium are compared with the reference images in
// tests/fixtures/visual/:
//   default    the default patch
//   kit        Kit mode, with three pads
//   friction   a bowed preset: the Bow's controls and the MSEG panel
//   browser    the preset browser, open
// The window and the pixel ratio are fixed, and audio is never started, so
// no meter moves. The presets are the legacy corpus's, which is never
// regenerated: a reseeded factory bank doesn't move the references.
//
// A pixel differs when a channel is more than TOLERANCE away; a view fails
// when more than MAX_SHARE of its pixels differ, or its size changed.
//
// Usage: node web/scripts/visual.cjs http://localhost:8787/ [--out dir]
//        node web/scripts/visual.cjs http://localhost:8787/ --update
// On a failure the captured, reference and difference images of the view are
// written to --out (web/visual-diff by default). --update rewrites the
// references: run it after an intended editor change, look at the images, and
// commit them with that change. CI never updates them.
const { chromium } = require("playwright");
const fs = require("fs");
const path = require("path");

const TOLERANCE = 16;
const MAX_SHARE = 0.002;
const ROOT = path.join(__dirname, "../..");
const REFERENCES = path.join(ROOT, "tests/fixtures/visual");
// The editor takes 80 % of the window: 1280 px wide, about 1410 tall.
const VIEWPORT = { width: 1600, height: 1600 };

const legacy = (name) =>
  JSON.parse(fs.readFileSync(path.join(ROOT, `tests/fixtures/presets/legacy/${name}.corrosion-preset`), "utf8"));

const kit = () => ({
  ...legacy("beam_drag"),
  name: "Visual Kit",
  play_mode: 1,
  kit: { pads: [36, 38, 42].map((key) => ({ key, tune: 0, level_db: 0, values: {} })) },
});

/** Load a preset the way a dropped file is loaded. */
const open = (page, preset) =>
  page.evaluate(async (json) => {
    const editor = await import("./corrosion_web_editor.js");
    editor.open_preset_file(json);
  }, JSON.stringify(preset));

const VIEWS = {
  default: async () => {},
  kit: (page) => open(page, kit()),
  friction: (page) => open(page, legacy("bow_on_beam")),
  browser: async (page) => {
    const box = await page.locator("#editor").boundingBox();
    // The preset bank's button, as in screenshots.cjs (of a 1280 px editor).
    await page.mouse.click(box.x + (563 * box.width) / 1280, box.y + (57 * box.width) / 1280);
  },
};

/** Screenshot the canvas until two in a row are the same bytes. */
async function settle(page, name) {
  const editor = page.locator("#editor");
  let last = await editor.screenshot();
  for (let i = 0; i < 20; i++) {
    await page.waitForTimeout(300);
    const next = await editor.screenshot();
    if (next.equals(last)) return next;
    last = next;
  }
  throw new Error(`${name}: the view never stopped changing`);
}

/** Compare two PNGs in the browser, which already decodes them. */
const compare = (page, reference, captured) =>
  page.evaluate(
    async ([a, b, tolerance]) => {
      const pixels = async (base64) => {
        const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
        const image = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
        const context = new OffscreenCanvas(image.width, image.height).getContext("2d");
        context.drawImage(image, 0, 0);
        return context.getImageData(0, 0, image.width, image.height);
      };
      const [x, y] = [await pixels(a), await pixels(b)];
      const size = (image) => `${image.width} x ${image.height}`;
      if (size(x) !== size(y)) return { resized: `${size(x)} -> ${size(y)}` };
      // The difference image: the capture, faded, with differing pixels red.
      const out = new ImageData(x.width, x.height);
      let differing = 0;
      for (let i = 0; i < x.data.length; i += 4) {
        const differs = [0, 1, 2].some((c) => Math.abs(x.data[i + c] - y.data[i + c]) > tolerance);
        differing += differs;
        for (let c = 0; c < 3; c++) out.data[i + c] = differs ? [255, 0, 0][c] : y.data[i + c] / 3;
        out.data[i + 3] = 255;
      }
      const canvas = new OffscreenCanvas(x.width, x.height);
      canvas.getContext("2d").putImageData(out, 0, 0);
      const png = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
      let text = "";
      for (const byte of png) text += String.fromCharCode(byte);
      return { share: differing / (x.width * x.height), diff: btoa(text) };
    },
    [reference.toString("base64"), captured.toString("base64"), TOLERANCE],
  );

(async () => {
  const args = process.argv.slice(2);
  const update = args.includes("--update");
  const outAt = args.indexOf("--out");
  const out = path.resolve(outAt >= 0 ? args[outAt + 1] : path.join(__dirname, "../visual-diff"));
  const base = args.find((arg) => arg.startsWith("http")) ?? "http://localhost:8787/";
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"] });
  const failures = [];
  for (const [name, prepare] of Object.entries(VIEWS)) {
    const page = await browser.newPage({ viewport: VIEWPORT, deviceScaleFactor: 1 });
    await page.goto(new URL("play/", base).href);
    await page.waitForFunction(() => window.corrosionEditorReady, null, { timeout: 30000 });
    await page.waitForTimeout(1000);
    await prepare(page);
    await page.waitForTimeout(500);
    const captured = await settle(page, name);
    const file = path.join(REFERENCES, `${name}.png`);
    if (update) {
      fs.mkdirSync(REFERENCES, { recursive: true });
      fs.writeFileSync(file, captured);
      console.log(`${name}: reference written`);
    } else if (!fs.existsSync(file)) {
      failures.push(`${name}: no reference image; run with --update and commit it`);
    } else {
      const reference = fs.readFileSync(file);
      const { share, diff, resized } = await compare(page, reference, captured);
      if (!resized) console.log(`${name}: ${(share * 100).toFixed(3)} % of pixels differ`);
      if (resized || share > MAX_SHARE) {
        failures.push(resized ? `${name}: size ${resized}` : `${name}: over ${MAX_SHARE * 100} % of pixels differ`);
        fs.mkdirSync(out, { recursive: true });
        fs.writeFileSync(path.join(out, `${name}-captured.png`), captured);
        fs.writeFileSync(path.join(out, `${name}-reference.png`), reference);
        if (diff) fs.writeFileSync(path.join(out, `${name}-diff.png`), Buffer.from(diff, "base64"));
      }
    }
    await page.close();
  }
  await browser.close();
  if (failures.length) {
    console.error(`FAIL\n  ${failures.join("\n  ")}\nImages in ${out}. If the editor was meant to change, rerun with --update.`);
    process.exit(1);
  }
  console.log(update ? `References in ${path.relative(process.cwd(), REFERENCES)}` : "Visual check passed");
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
