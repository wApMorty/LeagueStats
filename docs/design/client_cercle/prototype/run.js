// Prototype jetable du thème Cercle d'invocation : sert la build de démo avec un CSS transformé, capture en
// headless. Prérequis : `cd rust && cargo xtask shots --screens home` (remplit rust/target/shots-dist).
// node run.js [scènes]        -> captures/<scène>-<l>x<h>-cercle.jpg ; AVANT=1 garde Alchimie (-avant.jpg)
const http=require('http'),fs=require('fs'),path=require('path'),{spawn}=require('child_process'),os=require('os');
const P=__dirname,D=path.join(P,'../../../../rust/target/shots-dist'),OUT=path.join(P,'../captures'),AVANT=!!process.env.AVANT;
const {fix}=require('./map.js');
function css(){ // règle par règle : le camp ou la valeur, selon le sélecteur
  const src=fs.readFileSync(path.join(D,'static/style.css'),'utf8');
  const good=/card-delta|tone-win|chip|\.dot|ed-|lo-|axis|verdict|impact|ok\b|up\b/;
  const out=src.replace(/([^{}]+)\{([^{}]*)\}/g,(m,s,b)=>{const ally=/\.(d-|f-|tr-|g-|ig-ally|ig-duel-ally)/.test(s)&&!good.test(s);
    let b2=fix(b,ally?'ally':'good'); if(ally) b2=b2.replace(/var\(--mint\)/g,'var(--ally)'); return s+'{'+b2+'}';});
  return out+fs.readFileSync(path.join(P,'cercle.css'),'utf8');
}
const inject=`<script>${fs.readFileSync(path.join(P,'map.js'),'utf8')}
const paint=n=>{ if(n.nodeType!==1) return; for(const e of [n,...n.querySelectorAll('*')]) for(const k of ['style','fill','stroke','stop-color']){const v=e.getAttribute(k); if(v&&v.includes('oklch(')){const w=fix(v,'good'); if(w!==v) e.setAttribute(k,w);}}
 const g=document.getElementById('d-bal-fill'); if(g){const m=/scaleY\\(([\\d.]+)/.exec(g.style.transform); if(m) g.closest('.d-balance').style.setProperty('--p',m[1]);} };
new MutationObserver(l=>l.forEach(r=>r.type==='attributes'?paint(r.target):r.addedNodes.forEach(paint))).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['style','fill','stroke']});</script>`;
const T={'.css':'text/css','.js':'text/javascript','.wasm':'application/wasm','.woff2':'font/woff2','.html':'text/html'};
const srv=http.createServer((q,r)=>{const u=decodeURIComponent(q.url.split('?')[0]),f=path.join(D,u);
  if(u==='/static/style.css'&&!AVANT){r.setHeader('content-type','text/css');return r.end(css());}
  if(u!=='/'&&f.startsWith(D)&&fs.existsSync(f)&&fs.statSync(f).isFile()){r.setHeader('content-type',T[path.extname(f)]||'application/octet-stream');return r.end(fs.readFileSync(f));}
  if(path.extname(u)){r.statusCode=404;return r.end();}
  r.setHeader('content-type','text/html');r.end(fs.readFileSync(path.join(D,'index.html'),'utf8').replace('<head>','<head>'+(AVANT?'':inject)));});
const R={accueil:'/',file:'/',trouvee:'/','draft-bans':'/draft','draft-pick':'/draft','draft-lock':'/draft',chargement:'/en-partie','en-partie':'/en-partie',fin:'/en-partie',donnees:'/donnees','donnees-en-cours':'/donnees',pool:'/pool',meta:'/meta',plans:'/plans',strategies:'/strategies',parties:'/parties',partie:'/parties/8072516393',postgame:'/postgame',rang:'/rang',progression:'/progression',calibrage:'/calibration',profil:'/profil',historique:'/historique','historique-partie':'/historique/8004676222',collection:'/collection',social:'/social',lobby:'/lobby','lobby-choix':'/lobby',grimoire:'/draft','editeur-runes':'/draft'};
// Deux calques qui s'ouvrent au clic : [scène, bouton]
const CLICK={grimoire:['draft-pick','[data-open-grid]'],'editeur-runes':['draft-lock','.lo-page']};
const sleep=t=>new Promise(r=>setTimeout(r,t));
(async()=>{
  await new Promise(r=>srv.listen(0,'127.0.0.1',r)); const base='http://127.0.0.1:'+srv.address().port;
  const prof=fs.mkdtempSync(path.join(os.tmpdir(),'cercle-'));
  const edge=spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',['--headless=new','--remote-debugging-port=0','--no-first-run','--user-data-dir='+prof,'about:blank'],{stdio:['ignore','ignore','pipe']});
  const ws=await new Promise(r=>{let b='';edge.stderr.on('data',d=>{b+=d;const m=/ws:\/\/\S+/.exec(b);if(m)r(m[0]);});});
  const port=new URL(ws).port; let want=process.argv.slice(2); if(!want.length) want=Object.keys(R);
  const js=[]; for(const s of want) for(const z of [[1906,972],[1280,800]]) js.push([s,z]);
  async function one([s,[w,h]]){
    const t=await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`,{method:'PUT'})).json();
    const c=new WebSocket(t.webSocketDebuggerUrl); await new Promise(r=>c.onopen=r); let i=0;const w8={};
    c.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){w8[m.id](m.result||m);}};
    const send=(method,params={})=>new Promise(r=>{w8[++i]=r;c.send(JSON.stringify({id:i,method,params}));});
    await send('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:1,mobile:false});
    await send('Page.navigate',{url:base+R[s]+'?scene='+(CLICK[s]?.[0]??s)});
    let last='',st=0; for(let k=0;k<100&&st<4;k++){await sleep(250);
      const v=(await send('Runtime.evaluate',{awaitPromise:true,returnByValue:true,expression:`(async()=>{await document.fonts.ready;const I=[...document.images];I.forEach(x=>x.loading='eager');return [!!document.querySelector('.titlebar'),I.filter(x=>!x.complete).length,document.getElementsByTagName('*').length].join(':')})()`})).result?.value;
      st=v&&v.startsWith('true:0:')&&v===last?st+1:0; last=v;}
    if(CLICK[s]){await send('Runtime.evaluate',{expression:`document.querySelector('${CLICK[s][1]}').click()`});await sleep(2500);}
    const g=await send('Page.captureScreenshot',{format:'jpeg',quality:82});
    fs.writeFileSync(path.join(OUT,`${s}-${w}x${h}-${AVANT?'avant':'cercle'}.jpg`),Buffer.from(g.data,'base64'));
    if(st<4) console.log('[ALERTE] pas stable',s,w,last);
    c.close(); await fetch(`http://127.0.0.1:${port}/json/close/${t.id}`);
  }
  await Promise.all([0,1,2,3].map(async()=>{while(js.length) await one(js.shift());}));
  edge.kill(); srv.close(); console.log('[OK]',want.length,'scènes'); process.exit(0);
})();
