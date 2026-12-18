const $W = (() => {
  // The compiler (wispc.wasm, next to the page) runs in a worker so builds never block typing.
  const src = `let w;const r=fetch(self.name).then(x=>x.arrayBuffer()).then(b=>WebAssembly.instantiate(b,{})).then(i=>w=i.instance.exports);
const E=new TextEncoder(),D=new TextDecoder();
onmessage=async({data:[id,op,entry,files]})=>{try{await r;const q=E.encode([entry,...Object.entries(files).flat()].join("\\0"));
const p=w.wisp_alloc(q.length);new Uint8Array(w.memory.buffer,p,q.length).set(q);w.wisp_run(op,p,q.length);w.wisp_free(p,q.length);
postMessage([id,JSON.parse(D.decode(new Uint8Array(w.memory.buffer,w.wisp_result_ptr(),w.wisp_result_len())))])}
catch(e){postMessage([id,{ok:false,out:"",crashed:true,diags:[{file:entry,line:1,col:1,len:1,msg:"compiler error: "+e.message,note:null}]}]);close()}}`;
  const url = URL.createObjectURL(new Blob([src], { type: "text/javascript" }));
  const waiting = new Map();
  let worker = null, seq = 0;
  function start() {
    worker = new Worker(url, { name: new URL("wispc.wasm", document.baseURI).href });
    worker.onmessage = ({ data: [id, r] }) => {
      if (r.crashed) worker = null;
      const done = waiting.get(id);
      waiting.delete(id);
      const ps = r.diags.map(d => ({ file: d.file, line: d.line, col: d.col, len: d.len, msg: d.msg, note: d.note || "" }));
      if (done) $R.batch(() => done(r.ok ? r.out : "", ps));
    };
  }
  function run(op, entry, files, done) {
    if (!worker) start();
    waiting.set(++seq, done);
    worker.postMessage([seq, op, entry, JSON.parse(JSON.stringify(files))]);
  }
  return { build: (entry, files, done) => run(0, entry, files, done), fmt: (source, done) => run(2, "fmt.wsp", { "fmt.wsp": source }, done) };
})();
