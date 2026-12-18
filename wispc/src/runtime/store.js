const $S = {
  save: (k, v) => { try { localStorage.setItem("wisp:" + k, JSON.stringify(v)) } catch (e) { console.error("wisp: save failed", e) } },
  load: (k, d) => { try { const s = localStorage.getItem("wisp:" + k); return s === null ? d : JSON.parse(s, (_, v) => v && typeof v === "object" && !Array.isArray(v) ? Object.assign(Object.create(null), v) : v) } catch (e) { return d } },
};
