(() => {
  const P = new WeakMap(), RAW = new WeakMap(), V = new WeakMap();
  const obj = v => v !== null && typeof v === "object";
  const ver = t => { let s = V.get(t); if (!s) V.set(t, s = $R.sig(0)); return s };
  const touch = t => $R.get(ver(t));
  const bump = t => { const s = ver(t); $R.set(s, s.v + 1) };
  const H = {
    get(t, k, r) { touch(t); const v = Reflect.get(t, k, r); return obj(v) ? wrap(v) : v },
    has(t, k) { touch(t); return Reflect.has(t, k) },
    ownKeys(t) { touch(t); return Reflect.ownKeys(t) },
    set(t, k, v, r) { const ok = Reflect.set(t, k, RAW.get(v) || v, r); bump(t); return ok },
    deleteProperty(t, k) { const ok = Reflect.deleteProperty(t, k); bump(t); return ok },
  };
  function wrap(v) {
    if (!obj(v) || RAW.has(v)) return v;
    let p = P.get(v);
    if (!p) { p = new Proxy(v, H); P.set(v, p); RAW.set(p, v) }
    return p;
  }
  $R.reactive = wrap;
})();
