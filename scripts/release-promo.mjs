import path from "node:path";
import { readFileSync } from "node:fs";

export function promoVideoArgument(args) {
  if (!args.length) return null;
  if (args.length !== 2 || args[0] !== "--promo-video" || !args[1]) throw new Error("Expected --promo-video <mp4>");
  return path.resolve(args[1]);
}

export function verifyPromoVideo(file) {
  const bytes = readFileSync(file);
  if (path.extname(file).toLowerCase() !== ".mp4" || bytes.length < 32 || bytes.length > 80 * 1024 * 1024 || bytes.toString("ascii", 4, 8) !== "ftyp") throw new Error("Promo video must be an MP4 no larger than 80 MiB");
  return bytes;
}
