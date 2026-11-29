import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

const origin = "http://127.0.0.1:32146";
const root = fileURLToPath(new URL("../../..", import.meta.url));
const css = await readFile(new URL("../src/illustrations/styles.css", import.meta.url), "utf8");
// A two-second VP8 clip keeps playback independent of browser rendering load.
const sampleVideo = Buffer.from(
  "GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQJChYECGFOAZwEAAAAAAALDEU2bdLpNu4tTq4QVSalmU6yBoU27i1OrhBZU" +
  "rmtTrIHGTbuMU6uEElTDZ1OsggETTbuMU6uEHFO7a1OsggKt7AEAAAAAAABZAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" +
  "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmoCrXsYMPQkBNgIRM" +
  "YXZmV0GETGF2ZkSJiECfQAAAAAAAFlSua8iuAQAAAAAAAD/XgQFzxYgAAAAAAAAAAZyBACK1nIN1bmSIgQCGhVZfVlA4g4EBI+OD" +
  "hAnvIargkLCBILqBGJqBAlWwhFW5gQESVMNn0HNzzWPAi2PFiAAAAAAAAAABZ8iYRaOHRU5DT0RFUkSHi0xhdmMgbGlidnB4Z8ih" +
  "RaOIRFVSQVRJT05Eh5MwMDowMDowMi4wMDAwMDAwMDAAH0O2dUE/54EAo72BAACA0AIAnQEqIAAYAABHCIWFiIWEiAICAnWqA/gC" +
  "CCEIPQD+/00S//xYV/FhX8WFf/FhX/z8zu3F/OYAo5WBAKcAsQEABRCsABgAGFgv9AAIcACjlYEBTQCxAQAFEKwAGAAYWC/0AAhw" +
  "AKOVgQH0ALEBAAUQrAAYABhYL/QACHAAo5WBApsAsQEABRCsABgAGFgv9AAIcACjlYEDQQCxAQAFEKwAGAAYWC/0AAhwAKOVgQPo" +
  "ALEBAAUQrAAYABhYL/QACHAAo5WBBI8AsQEABRAQFGAAYWC/0AAhwACjlYEFNQCxAQAFEKwAGAAYWC/0AAhwAKOVgQXcALEBAAUQ" +
  "rAAYABhYL/QACHAAo5WBBoMAsQEABRCsABgAGFgv9AAIcACjlYEHKQCxAQAFEKwAGAAYWC/0AAhwABxTu2uRu4+zgQC3iveBAfGC" +
  "AWjwgQM=", "base64",
);
const client = await build({
  stdin: {
    loader: "tsx", resolveDir: root,
    contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { VideoPlayer } from "./apps/ui/src/illustrations/video-player";
      const mode = new URLSearchParams(location.search).get("mode");
      if (mode === "android" || mode === "android-web") {
        window.__TAURI_INTERNALS__ = {};
        Object.defineProperty(navigator, "userAgent", { value: "Android WebView" });
        window.__RENOVEL_WEB_IMPORT__ = mode === "android-web";
      } else if (mode === "denied") {
        Element.prototype.requestFullscreen = () => Promise.reject(new DOMException("Denied by host"));
      }
      createRoot(document.getElementById("sample")).render(<VideoPlayer src="/sample.webm" onClose={() => {}} onError={() => {}} />);
    `,
  },
  absWorkingDir: root, bundle: true, platform: "browser", format: "iife", write: false,
  define: { "process.env.NODE_ENV": '"production"' },
});

for (const mode of ["browser", "android-web", "android", "denied"]) {
  test(`video fullscreen keeps the same playing media in ${mode} mode`, { skip: !chromium }, async t => {
    const browser = await chromium.launch({ headless: true, ignoreDefaultArgs: ["--hide-scrollbars"], ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 840, height: 520 } });
    page.setDefaultTimeout(8000);
    await page.route(origin + "/**", async route => {
      const pathname = new URL(route.request().url()).pathname;
      if (pathname === "/player.js") return route.fulfill({ contentType: "text/javascript", body: client.outputFiles[0].text });
      if (pathname === "/styles.css") return route.fulfill({ contentType: "text/css", body: css });
      if (pathname === "/sample.webm") return route.fulfill({ contentType: "video/webm", body: sampleVideo });
      if (pathname === "/frame") return route.fulfill({
        contentType: "text/html",
        body: '<!doctype html><style>html { overflow-y: scroll; scrollbar-gutter: stable; }</style><link rel="stylesheet" href="/styles.css"><section class="renovel-illustrations" style="width:340px;height:380px;transform:translateZ(0)"><div id="sample"></div></section><script src="/player.js"></script>',
      });
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><iframe name="player" width="790" height="480" allow="fullscreen" allowfullscreen src="/frame?mode=${mode}"></iframe>` });
    });
    await page.goto(origin);
    const frame = page.frame({ name: "player" });
    const video = frame.locator("video");
    await video.evaluate(async element => { element.muted = true; await element.play(); });
    await frame.waitForFunction(() => document.querySelector("video")?.currentTime > 0.2);
    const position = await video.evaluate(element => {
      element.pause();
      element.dataset.fixture = "same-video";
      return element.currentTime;
    });
    await frame.getByRole("button", { name: "全屏播放", exact: true }).click();
    const leave = frame.getByRole("button", { name: "退出全屏", exact: true });
    await leave.waitFor();
    const browserFullscreen = mode === "browser" || mode === "android-web";
    assert.equal(await frame.evaluate(() => Boolean(document.fullscreenElement)), browserFullscreen);
    assert.equal(await frame.evaluate(() => Boolean(document.querySelector("dialog:modal"))), !browserFullscreen);
    const fillsViewport = await frame.evaluate(() => {
      const bounds = document.querySelector(".ri-video-player").getBoundingClientRect();
      return bounds.width >= innerWidth - 1 && bounds.height >= innerHeight - 1;
    });
    assert.equal(fillsViewport, true);
    await leave.click();
    await frame.getByRole("button", { name: "全屏播放", exact: true }).waitFor();
    assert.equal(await video.getAttribute("data-fixture"), "same-video");
    assert.equal(await video.evaluate(element => element.currentTime), position);
  });
}
