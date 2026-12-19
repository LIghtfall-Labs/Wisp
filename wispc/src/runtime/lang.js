const $L = (() => {
  const obj = v => v !== null && typeof v === "object";
  const eq = (a, b) => {
    if (a === b) return true;
    if (!obj(a) || !obj(b)) return false;
    if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((x, i) => eq(x, b[i]));
    const ka = Object.keys(a), kb = Object.keys(b);
    return ka.length === kb.length && ka.every(k => eq(a[k], b[k]));
  };
  const ci = (o, i, at) => {
    if (Number.isInteger(i) && i >= 0 && i < o.length) return i;
    throw new Error("wisp: index " + i + " is out of range (length " + o.length + ") at " + at);
  };
  class Bail { constructor(r) { this.r = r } }
  const tri = r => { if ("err" in r) throw new Bail(r); return r.ok };
  const caught = x => { if (x instanceof Bail) return x.r; throw x };
  class Fail extends Error {}
  const assert = (c, m, at) => { if (!c) throw new Fail("assert failed at " + at + (m === undefined ? "" : ": " + m)) };
  const range = (a, b) => { const r = []; for (let i = a; i < b; i++) r.push(i); return r };
  const pint = s => /^\s*[+-]?\d+\s*$/.test(s) ? { ok: Number(s) } : { err: "not an integer: \"" + s + "\"" };
  const pfloat = s => { const n = Number(s); return s.trim() !== "" && Number.isFinite(n) ? { ok: n } : { err: "not a number: \"" + s + "\"" } };
  return { eq, ci, tri, caught, Fail, assert, range, pint, pfloat };
})();
