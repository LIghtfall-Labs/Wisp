const $R = (() => {
  let cur = null, owner = null, depth = 0, flushing = false;
  const queue = new Set();
  const sig = v => ({ v, subs: new Set() });
  const get = s => { if (cur) { s.subs.add(cur); cur.deps.add(s) } return s.v };
  const set = (s, v) => { if (s.v !== v) { s.v = v; for (const e of s.subs) queue.add(e); if (!depth) flush() } };
  function flush() {
    if (flushing) return;
    flushing = true;
    let n = 0;
    try {
      while (queue.size) {
        if (++n > 1e5) { queue.clear(); throw new Error("wisp: reactive update loop") }
        const [e] = queue; queue.delete(e); run(e);
      }
    } finally { flushing = false }
  }
  const batch = f => { depth++; try { return f() } finally { if (!--depth) flush() } };
  function clean(e) { for (const s of e.deps) s.subs.delete(e); e.deps.clear(); for (const d of e.owned.splice(0)) d() }
  function run(e) { if (e.dead) return; clean(e); const pc = cur, po = owner; cur = owner = e; try { e.fn() } finally { cur = pc; owner = po } }
  const onDispose = d => { if (owner) owner.owned.push(d) };
  function effect(fn) { const e = { fn, deps: new Set(), owned: [], dead: false }; onDispose(() => { e.dead = true; clean(e) }); run(e) }
  function root(fn) { const o = { owned: [] }, pc = cur, po = owner; cur = null; owner = o; try { fn() } finally { cur = pc; owner = po } return () => { for (const d of o.owned.splice(0)) d() } }
  const untrack = fn => { const pc = cur; cur = null; try { return fn() } finally { cur = pc } };
  function el(p, tag, cls) { const e = document.createElement(tag); if (cls) e.className = cls; p.append(e); return e }
  const txt = (e, f) => effect(() => { e.textContent = f() });
  const prop = (e, k, f) => effect(() => { const v = f(); if (e[k] !== v) e[k] = v });
  const css = (e, k, f) => effect(() => e.style.setProperty(k, f()));
  // handlers run as the widget instance that registered them, so timers they start end with it
  const as = (o, f) => { const po = owner; owner = o; try { return batch(f) } finally { owner = po } };
  const on = (e, ev, f) => { const o = owner; e.addEventListener(ev, x => as(o, () => f(x))) };
  const hover = (e, f) => { on(e, "mouseenter", () => f(true)); on(e, "mouseleave", () => f(false)) };
  const enter = (e, f) => { const o = owner; e.addEventListener("keydown", x => { if (x.key === "Enter") as(o, f) }) };
  const mods = ["Control", "Alt", "Shift", "Meta"];
  const combo = x => (x.ctrlKey ? "ctrl+" : "") + (x.altKey ? "alt+" : "") + (x.shiftKey ? "shift+" : "") + (x.metaKey ? "meta+" : "") + (x.key === " " ? "space" : x.key.toLowerCase());
  function key(e, k, f) {
    const o = owner;
    const h = x => { if (mods.includes(x.key)) return; const c = combo(x); if (k === null) as(o, () => f(c)); else if (c === k) { x.preventDefault(); as(o, f) } };
    e.addEventListener("keydown", h);
    if (e === document) onDispose(() => e.removeEventListener("keydown", h));
  }
  function after(ms, f) {
    const o = owner;
    let d = null;
    const t = setTimeout(() => { if (d) { const i = o.owned.indexOf(d); if (i >= 0) o.owned.splice(i, 1) } as(o, f) }, ms);
    if (o) { d = () => clearTimeout(t); o.owned.push(d) }
    return t;
  }
  function message(e, f) { const h = x => { if (x.source === e.contentWindow && typeof x.data === "string") batch(() => f(x.data)) }; addEventListener("message", h); onDispose(() => removeEventListener("message", h)) }
  function ext(e, w, props) {
    let inst = null;
    effect(() => { const v = {}; for (const k in props) v[k] = props[k](); untrack(() => { if (!inst) inst = w(e, v) || {}; else if (inst.update) inst.update(v) }) });
    onDispose(() => inst && inst.destroy && inst.destroy());
  }
  function bind(e, s) { effect(() => { const v = get(s); if (e.value !== v) e.value = v }); on(e, "input", () => set(s, e.value)) }
  function show(p, c, a, b) {
    const s = document.createComment(""), t = document.createComment("");
    p.append(s, t);
    let d = null, last;
    onDispose(() => d && d());
    effect(() => {
      const v = !!c();
      if (v === last) return;
      last = v;
      untrack(() => {
        if (d) d();
        d = null;
        while (s.nextSibling !== t) s.nextSibling.remove();
        const br = v ? a : b;
        if (br) { const f = document.createDocumentFragment(); d = root(() => br(f)); t.parentNode.insertBefore(f, t) }
      });
    });
  }
  function at(n, build) { const t = document.querySelector('template[data-w="' + n + '"]'); const f = document.createDocumentFragment(); build(f); t.replaceWith(f) }
  const theme = n => { document.documentElement.dataset.theme = n };
  const px = v => v + "px";
  const box = v => (Array.isArray(v) ? v : [v]).map(px).join(" ");
  const map = o => Object.assign(Object.create(null), o);
  const num = s => { const n = Number(s); return Number.isFinite(n) ? n : 0 };
  const int = s => Math.trunc(num(s));
  return { sig, get, set, batch, effect, root, untrack, onDispose, el, txt, prop, css, on, hover, enter, key, after, message, ext, bind, show, at, theme, px, box, map, num, int };
})();
