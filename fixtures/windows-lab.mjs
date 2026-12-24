// Disposable Windows test data. No remote content or external packages.
import {createServer} from "node:http";
import {createHash} from "node:crypto";
import {mkdtempSync,writeFileSync,readFileSync,readdirSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {spawn} from "node:child_process";

const mode=process.argv[2];
const fixture=mkdtempSync(join(tmpdir(),"OrbitLab-"));
const digest=()=>Object.fromEntries(readdirSync(fixture).map(n=>[n,createHash("sha256").update(readFileSync(join(fixture,n))).digest("hex")]));
if(mode==="files"){
  for(const name of ["alpha.pdf","beta.pdf","gamma.pdf","image.png","note.txt"]){
    writeFileSync(join(fixture,name),"Orbit synthetic inventory: "+name);
  }
  const before=digest();
  console.log(fixture,before);
  spawn(join(process.env.WINDIR,"explorer.exe"),["/n,",fixture],{windowsHide:false,stdio:"ignore"});
  setTimeout(()=>{
    if(JSON.stringify(before)!==JSON.stringify(digest()))throw Error("Fixture inventory changed");
    console.log("Five file hashes unchanged after 90 seconds");
  },90_000);
}else if(mode==="web"){
  const variant=process.argv[3]??"base";
  const samples={base:["42","2026-01-01"],second:["317","2026-10-24"],third:["9","2025-09-09"],missing:["0",""]};
  const [amount,date]=samples[variant]??samples.base;
  const server=createServer((req,res)=>{
    const path=req.url;
    const root="http://127.0.0.1:"+server.address().port;
    if(req.headers.host!==new URL(root).host){res.writeHead(403).end();return}
    if(variant==="controls"){
      res.writeHead(200,{"Content-Type":"text/html; charset=utf-8","Cache-Control":"no-store","Content-Security-Policy":"default-src 'none'; base-uri 'none'; form-action 'none'"});
      const page=path==="/a"?'<a href="/detail">Details</a>':'<p>Item details</p><label>Title<input aria-label="Title"></label>';
      console.log("visited",path);
      res.end('<title>OrbitLab-Controls</title><main>'+page+'</main>');
      return;
    }
    const ok=path==="/a"||path==="/detail";
    res.writeHead(ok?200:path==="/unavailable"?503:404,{"Content-Type":"text/html; charset=utf-8","Cache-Control":"no-store","Content-Security-Policy":"default-src 'none'; base-uri 'none'; form-action 'none'"});
    const title=ok?"OrbitLab-Source":"OrbitLab-Unavailable";
    res.end('<title>'+title+'</title><main>'+(ok?
      '<p>Orbit Test A | '+date+' | '+amount+' USD | '+root+'/a</p><a href="/detail">Details</a>':
      '<p>Source unavailable</p>')+'<p><a href="/unavailable">Unavailable</a></p></main>');
  });
  server.listen(0,"127.0.0.1",()=>{
    const url="http://127.0.0.1:"+server.address().port+(variant==="missing"?"/unavailable":"/a");
    console.log(url,fixture);
    spawn(join(process.env.ProgramFiles,"Google","Chrome","Application","chrome.exe"),[
      "--user-data-dir="+fixture,"--no-first-run","--no-default-browser-check","--disable-background-networking","--disable-sync",
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1","--force-renderer-accessibility","--window-position=180,110","--window-size=880,660","--app="+url
    ],{stdio:"ignore"}).unref();
  });
  setTimeout(()=>server.close(),240_000);
}else throw Error("Use files or web");
