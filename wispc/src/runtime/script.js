const $R = (() => {
  const sig = v => ({ v });
  const get = s => s.v;
  const set = (s, v) => { s.v = v };
  const map = o => Object.assign(Object.create(null), o);
  const num = s => { const n = Number(s); return Number.isFinite(n) ? n : 0 };
  const int = s => Math.trunc(num(s));
  return { sig, get, set, batch: f => f(), after: (ms, f) => setTimeout(f, ms), reactive: x => x, map, num, int };
})();
