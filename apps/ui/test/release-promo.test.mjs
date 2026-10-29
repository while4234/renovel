import assert from "node:assert/strict";
import test from "node:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { promoVideoArgument, verifyPromoVideo } from "../../../scripts/release-promo.mjs";

test("release media is optional and accepts exactly one explicit MP4", t => {
  assert.equal(promoVideoArgument([]), null);
  assert.throws(() => promoVideoArgument(["--promo-video"]));
  assert.throws(() => promoVideoArgument(["--other", "clip.mp4"]));
  assert.throws(() => promoVideoArgument(["--promo-video", "a.mp4", "b.mp4"]));
  const folder = mkdtempSync(path.join(tmpdir(), "renovel-promo-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const file = path.join(folder, "intro.mp4"), bytes = Buffer.alloc(64);
  bytes.write("ftyp", 4);writeFileSync(file, bytes);
  assert.equal(promoVideoArgument(["--promo-video", file]), file);
  assert.deepEqual(verifyPromoVideo(file), bytes);
  writeFileSync(file, "not a movie");
  assert.throws(() => verifyPromoVideo(file), /MP4/);
  writeFileSync(path.join(folder, "intro.exe"), bytes);
  assert.throws(() => verifyPromoVideo(path.join(folder, "intro.exe")), /MP4/);
});
