import { readFileSync } from "node:fs";
export function read_text(path) {
  try { return { ok: readFileSync(path, "utf8") }; }
  catch (e) { return { err: String(e.message) }; }
}
