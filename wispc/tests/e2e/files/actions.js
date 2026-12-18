$F.zip({ "p/a.wsp": "widget A", "p/sub/b.wsp": "widget B", "p/c.txt": "skip" }).arrayBuffer()
  .then(b => $F.unzip(b, n => n.endsWith(".wsp")))
  .then(r => document.body.insertAdjacentHTML("beforeend", "<p>unzip: " + JSON.stringify(r) + "</p>"));
