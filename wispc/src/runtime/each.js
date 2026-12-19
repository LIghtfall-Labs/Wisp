$R.each = (p, list, row) => {
  const end = document.createComment("");
  p.append(end);
  let rows = new Map();
  $R.onDispose(() => { for (const r of rows.values()) r.d() });
  const drop = r => { r.d(); let n = r.a; while (n !== r.b) { const x = n.nextSibling; n.remove(); n = x } r.b.remove() };
  $R.effect(() => {
    const items = [...list()];
    $R.untrack(() => {
      // objects match by identity; numbers, strings and enum values by value when all differ, else by position
      const val = it => it !== null && typeof it === "object" && "$" in it ? JSON.stringify(it) : it;
      const vals = items.map(val);
      const uniq = new Set(vals).size === vals.length;
      const next = new Map(), order = [];
      items.forEach((it, i) => {
        let k = (it !== null && typeof it === "object" && !("$" in it)) ? it : uniq ? vals[i] : i;
        if (next.has(k)) { console.error("wisp: two items in a for loop have the same key", k); k = Symbol() }
        let r = rows.get(k);
        if (r) { rows.delete(k); $R.set(r.s, it) }
        else {
          r = { s: $R.sig(it), a: document.createComment(""), b: document.createComment(""), f: document.createDocumentFragment() };
          r.f.append(r.a);
          r.d = $R.root(() => row(r.f, r.s));
          r.f.append(r.b);
        }
        next.set(k, r);
        order.push(r);
      });
      for (const r of rows.values()) drop(r);
      rows = next;
      let ref = end;
      for (let i = order.length - 1; i >= 0; i--) {
        const r = order[i];
        if (r.f) { end.parentNode.insertBefore(r.f, ref); r.f = null }
        else if (r.b.nextSibling !== ref) {
          const f = document.createDocumentFragment();
          let n = r.a;
          while (n !== r.b) { const x = n.nextSibling; f.append(n); n = x }
          f.append(r.b);
          end.parentNode.insertBefore(f, ref);
        }
        ref = r.a;
      }
    });
  });
};
