(function(){
if(location.protocol!=="file:"&&/\.html$/.test(location.pathname))history.replaceState(null,"",location.pathname.replace(/(index)?\.html$/,"")+location.search+location.hash);
const H=document.documentElement,B=H.dataset.base||"",calme=matchMedia("(prefers-reduced-motion: reduce)").matches;
const $=id=>document.getElementById(id);

const bg=$("burger"),menu=$("menu");
if(bg)bg.addEventListener("click",()=>{const v=menu.classList.toggle("ouvert");bg.setAttribute("aria-expanded",v)});

const rig=$("rig");
if(rig&&!calme&&matchMedia("(pointer:fine)").matches){
addEventListener("pointermove",e=>{const x=e.clientX/innerWidth-.5,y=e.clientY/innerHeight-.5;rig.style.transform="rotateX("+(12-y*8)+"deg) rotateY("+(-10+x*18)+"deg)"})}

const car=$("carrousel");
 if(car){const imgs=[...car.querySelectorAll("img")],cap=$("carrousel-cap");let k=0,pause=false;
 car.addEventListener("pointerenter",()=>pause=true);car.addEventListener("pointerleave",()=>pause=false);car.addEventListener("focusin",()=>pause=true);car.addEventListener("focusout",()=>pause=false);
 const montre=n=>{imgs[k].classList.remove("on");k=n;imgs[k].classList.add("on");cap.textContent=imgs[k].dataset.cap};
 car.addEventListener("click",()=>montre((k+1)%imgs.length));
 car.addEventListener("keydown",e=>{if(e.key==="Enter"||e.key===" "){e.preventDefault();montre((k+1)%imgs.length)}});
if(!calme)setInterval(()=>{if(!pause&&!document.hidden)montre((k+1)%imgs.length)},4000)}

const dd=$("d-data");
if(dd){const D=JSON.parse(dd.textContent),jeu=$("d-jeu"),pan=$("d-panneau"),fen=$("d-fen-panneau"),kim=$("d-triches"),kfen=$("d-fen-triches"),cur=$("d-curseur"),btn=$("d-btn"),st=$("d-statut"),fin=$("d-fin");
const A=B+"assets/demo/",S=D.steps;
const pre=new Set();S.forEach(t=>{if(t.a)pre.add(t.a+".webp");pre.add(t.f);t.ev.forEach(([,x])=>{const v=x.split(":")[1];if(/\.(jpg|png)$/.test(v))pre.add(v)})});
Object.values(D.clicks).forEach(c=>{pre.add(c[2]);pre.add(c[3])});pre.forEach(u=>{const i=new Image();i.src=A+u});
let etape=0,occupe=false,timers=[],ct=[],fait=new Set();
const flash=f=>{f.classList.remove("maj");void f.offsetWidth;f.classList.add("maj")};
const range=()=>{cur.style.opacity=0;cur.style.left="55%";cur.style.top="105%";cur.classList.remove("clic")};
const clic=(k,vite)=>{const[x,y,i1,i2]=D.clicks[k];if(vite||calme){kim.src=A+i2;return}
cur.classList.remove("clic");cur.style.opacity=1;cur.style.left=x+"%";cur.style.top=y+"%";
ct.push(setTimeout(()=>{cur.classList.add("clic");kim.src=A+i1;flash(kfen)},900));ct.push(setTimeout(()=>cur.classList.remove("clic"),1150));
ct.push(setTimeout(range,1800));ct.push(setTimeout(()=>{kim.src=A+i2},3000))};
const action=(x,n,vite)=>{const id=n+":"+x;if(fait.has(id))return;fait.add(id);const[t,v]=x.split(":");
if(t==="p"){pan.src=A+v;flash(fen)}else if(t==="k")kim.src=A+v;else if(t==="g")jeu.src=A+v;else if(t==="click")clic(v,vite)};
const etat=()=>{btn.hidden=etape>=S.length;btn.textContent=occupe?D.skip:D.labels[S[Math.min(etape,S.length-1)].btn];btn.classList.toggle("contour",occupe);btn.classList.toggle("jaune",!occupe)};
const finEtape=n=>{const vite=occupe&&timers.length>0;timers.forEach(clearTimeout);timers=[];S[n].ev.forEach(([,x])=>action(x,n,true));jeu.src=A+S[n].f;st.textContent=D.s[n+1];etape=n+1;occupe=false;etat();
if(etape>=S.length){fin.hidden=false;rig.classList.add("fini");requestAnimationFrame(()=>fin.classList.add("on"));if(matchMedia("(max-width:980px)").matches)fin.firstElementChild.scrollIntoView({block:"center",behavior:calme?"auto":"smooth"});$("d-rejouer").focus({preventScroll:true})}else btn.focus({preventScroll:true})};
const reset=()=>{timers.forEach(clearTimeout);ct.forEach(clearTimeout);timers=[];ct=[];etape=0;occupe=false;fait.clear();fin.classList.remove("on");fin.hidden=true;rig.classList.remove("fini");
jeu.src=A+"f_route.png";pan.src=A+"q0.jpg";kim.src=A+"kD.jpg";range();st.textContent=D.s[0];etat();btn.focus({preventScroll:true})};
btn.addEventListener("click",()=>{if(occupe){finEtape(etape);return}if(etape>=S.length)return;
const n=etape,t=S[n];occupe=true;etat();if(t.a)jeu.src=A+t.a+".webp?"+Date.now();
t.ev.forEach(([ms,x])=>timers.push(setTimeout(()=>action(x,n),ms)));timers.push(setTimeout(()=>finEtape(n),t.d))});
$("d-rejouer").addEventListener("click",reset);
etat()}

const liste=$("liste");
if(liste){const bs=[...liste.querySelectorAll("button")],img=$("v-img"),txt=$("v-txt"),lien=$("v-lien");
const montre=k=>{bs.forEach((b,j)=>{b.setAttribute("aria-selected",j===k);b.tabIndex=j===k?0:-1});const b=bs[k];
img.src=B+"assets/"+b.dataset.img;img.alt=b.querySelector("b").textContent;img.style.animation="none";void img.offsetWidth;img.style.animation="";
txt.textContent=b.dataset.txt;lien.href=liste.dataset.aide+"#"+b.dataset.aide;lien.textContent=liste.dataset.lire+" "+b.querySelector("b").textContent};
bs.forEach((b,k)=>{b.addEventListener("click",()=>montre(k));b.addEventListener("keydown",e=>{
let n=null;if(e.key==="ArrowDown"||e.key==="ArrowRight")n=(k+1)%bs.length;if(e.key==="ArrowUp"||e.key==="ArrowLeft")n=(k+bs.length-1)%bs.length;
if(n!==null){e.preventDefault();montre(n);bs[n].focus()}})});montre(0)}

const nav=$("nav-aide");
if(nav){const arts=[...document.querySelectorAll("article[id]")],liens=[...nav.querySelectorAll("a")],q=$("q"),vide=$("vide"),prec=$("prec"),suiv=$("suiv"),fil=$("fil");
const ouvre=()=>{let id=location.hash.slice(1);if(!arts.some(a=>a.id===id))id=arts[0].id;
arts.forEach(a=>a.hidden=a.id!==id);liens.forEach(l=>l.getAttribute("href")==="#"+id?l.setAttribute("aria-current","page"):l.removeAttribute("aria-current"));
const k=liens.findIndex(l=>l.getAttribute("href")==="#"+id),cur=liens[k];
fil.textContent=cur.dataset.groupe+" / "+cur.textContent;document.title=cur.textContent+" · "+nav.dataset.titre;
const p=liens[k-1],s=liens[k+1];prec.hidden=!p;suiv.hidden=!s;
if(p){prec.href=p.getAttribute("href");prec.querySelector("span").textContent=p.textContent}
if(s){suiv.href=s.getAttribute("href");suiv.querySelector("span").textContent=s.textContent}
$("content").focus({preventScroll:true});scrollTo(0,0);$("cote").classList.remove("ouvert")};
addEventListener("hashchange",ouvre);ouvre();addEventListener("load",()=>setTimeout(()=>scrollTo(0,0),0));
q.addEventListener("input",()=>{const v=q.value.trim().toLowerCase();let n=0;
liens.forEach(l=>{const a=$(l.getAttribute("href").slice(1));const ok=!v||l.textContent.toLowerCase().includes(v)||a.textContent.toLowerCase().includes(v);l.hidden=!ok;if(ok)n++});
nav.querySelectorAll("h2").forEach(h=>{let e=h.nextElementSibling,vis=false;while(e&&e.tagName==="A"){if(!e.hidden)vis=true;e=e.nextElementSibling}h.hidden=!vis});vide.hidden=n>0});
const om=$("ouvre-menu");om.addEventListener("click",()=>{const v=$("cote").classList.toggle("ouvert");om.setAttribute("aria-expanded",v)})}

document.querySelectorAll(".langues a").forEach(a=>a.addEventListener("click",()=>{localStorage.setItem("pk-langue",a.hreflang);if(a.dataset.hash!==undefined&&location.hash)a.href=a.getAttribute("href").split("#")[0]+location.hash}));
const bandeau=$("bandeau-langue");
if(bandeau&&!localStorage.getItem("pk-langue")){const n=(navigator.language||"").slice(0,2),cible=bandeau.querySelector('a[hreflang="'+n+'"]');
if(cible&&n!==H.lang){cible.hidden=false;bandeau.hidden=false;bandeau.querySelector("button").addEventListener("click",()=>{localStorage.setItem("pk-langue",H.lang);bandeau.hidden=true})}}
})();
