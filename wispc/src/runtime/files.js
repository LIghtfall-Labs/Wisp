const $F = (() => {
  const T = new Uint32Array(256).map((_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0 });
  const crc = b => { let c = ~0; for (const x of b) c = T[(c ^ x) & 255] ^ (c >>> 8); return ~c >>> 0 };
  function download(name, data) {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(data instanceof Blob ? data : new Blob([data], { type: "text/plain" }));
    a.download = name; a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  function zip(files) {
    const enc = new TextEncoder(), parts = [], cd = [];
    let off = 0, n = 0;
    for (const path of Object.keys(files)) {
      const name = enc.encode(path), data = enc.encode(files[path]), c = crc(data);
      const h = new DataView(new ArrayBuffer(30)), d = new DataView(new ArrayBuffer(46));
      h.setUint32(0, 0x04034b50, true); h.setUint16(4, 20, true); h.setUint16(6, 0x800, true); h.setUint16(12, 0x21, true);
      h.setUint32(14, c, true); h.setUint32(18, data.length, true); h.setUint32(22, data.length, true); h.setUint16(26, name.length, true);
      d.setUint32(0, 0x02014b50, true); d.setUint16(4, 20, true); d.setUint16(6, 20, true); d.setUint16(8, 0x800, true); d.setUint16(14, 0x21, true);
      d.setUint32(16, c, true); d.setUint32(20, data.length, true); d.setUint32(24, data.length, true); d.setUint16(28, name.length, true); d.setUint32(42, off, true);
      parts.push(new Uint8Array(h.buffer), name, data); cd.push(new Uint8Array(d.buffer), name);
      off += 30 + name.length + data.length; n++;
    }
    const e = new DataView(new ArrayBuffer(22));
    e.setUint32(0, 0x06054b50, true); e.setUint16(8, n, true); e.setUint16(10, n, true);
    e.setUint32(12, cd.reduce((s, p) => s + p.length, 0), true); e.setUint32(16, off, true);
    return new Blob([...parts, ...cd, new Uint8Array(e.buffer)], { type: "application/zip" });
  }
  async function unzip(buf, keep) {
    const v = new DataView(buf), u = new Uint8Array(buf), dec = new TextDecoder(), out = {};
    let e = buf.byteLength - 22;
    while (e >= 0 && v.getUint32(e, true) !== 0x06054b50) e--;
    if (e < 0) throw new Error("not a zip file");
    let p = v.getUint32(e + 16, true);
    for (let i = v.getUint16(e + 10, true); i > 0; i--) {
      if (v.getUint32(p, true) !== 0x02014b50) throw new Error("damaged zip file");
      const m = v.getUint16(p + 10, true), size = v.getUint32(p + 20, true), lo = v.getUint32(p + 42, true), nl = v.getUint16(p + 28, true);
      const name = dec.decode(u.subarray(p + 46, p + 46 + nl)).replace(/\\/g, "/").replace(/^\/+/, "");
      p += 46 + nl + v.getUint16(p + 30, true) + v.getUint16(p + 32, true);
      if (name.endsWith("/") || name.split("/").includes("..") || !keep(name)) continue;
      const s = lo + 30 + v.getUint16(lo + 26, true) + v.getUint16(lo + 28, true);
      let d = u.subarray(s, s + size);
      if (m === 8) d = new Uint8Array(await new Response(new Blob([d]).stream().pipeThrough(new DecompressionStream("deflate-raw"))).arrayBuffer());
      else if (m !== 0) throw new Error(name + ": unsupported compression");
      out[name] = dec.decode(d);
    }
    const ks = Object.keys(out), top = ks.length && ks[0].split("/")[0] + "/";
    return ks.length > 1 && ks.every(k => k.startsWith(top)) ? Object.fromEntries(ks.map(k => [k.slice(top.length), out[k]])) : out;
  }
  function pick(accept, done) {
    const exts = accept.split(",").map(s => s.trim().toLowerCase()).filter(s => s && s !== ".zip");
    const keep = n => !exts.length || exts.some(x => n.toLowerCase().endsWith(x));
    const inp = document.createElement("input");
    inp.type = "file"; inp.multiple = true; inp.accept = accept;
    inp.onchange = async () => {
      const got = Object.create(null);
      try {
        for (const f of inp.files) {
          if (f.name.toLowerCase().endsWith(".zip")) Object.assign(got, await unzip(await f.arrayBuffer(), keep));
          else got[f.name] = await f.text();
        }
      } catch (e) { console.error("wisp: " + e.message) }
      $R.batch(() => done(got));
    };
    inp.click();
  }
  return { download, downloadZip: (name, files) => download(name, zip(files)), pick, zip, unzip };
})();
