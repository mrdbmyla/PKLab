(function(){
if(location.protocol!=="file:"&&/\.html$/.test(location.pathname))history.replaceState(null,"",location.pathname.replace(/(index)?\.html$/,"")+location.search+location.hash);
const H=document.documentElement,B=H.dataset.base||"",calme=matchMedia("(prefers-reduced-motion: reduce)").matches;
const $=id=>document.getElementById(id);

const bg=$("burger"),menu=$("menu");
if(bg)bg.addEventListener("click",()=>{const v=menu.classList.toggle("ouvert");bg.setAttribute("aria-expanded",v)});

const car=$("carrousel");
 if(car){const imgs=[...car.querySelectorAll("img")],cap=$("carrousel-cap");let k=0,pause=false;
 car.addEventListener("pointerenter",()=>pause=true);car.addEventListener("pointerleave",()=>pause=false);car.addEventListener("focusin",()=>pause=true);car.addEventListener("focusout",()=>pause=false);
 const montre=n=>{imgs[k].classList.remove("on");k=n;imgs[k].classList.add("on");cap.textContent=imgs[k].dataset.cap};
 car.addEventListener("click",()=>montre((k+1)%imgs.length));
 car.addEventListener("keydown",e=>{if(e.key==="Enter"||e.key===" "){e.preventDefault();montre((k+1)%imgs.length)}});
if(!calme)setInterval(()=>{if(!pause&&!document.hidden)montre((k+1)%imgs.length)},4000)}

const dd=$("d-data");
if(dd){const D=JSON.parse(dd.textContent),appli=$("d-appli"),ecran=$("d-ecran"),cale=$("d-cale"),cadre=$("d-cadre"),btn=$("d-btn"),plein=$("d-plein"),st=$("d-statut"),fin=$("d-fin");
let etat={step:0,busy:false,running:true},retour=0;
const dis=t=>{if(st.textContent!==t)st.textContent=t};
const peint=()=>{const bout=etat.step>=D.labels.length;clearTimeout(retour);
dis(etat.running?D.s[etat.step]:D.stopped);
btn.textContent=!etat.running?D.back:bout?D.again:etat.busy?D.skip:D.labels[etat.step];
btn.classList.toggle("contour",etat.busy);btn.classList.toggle("jaune",!etat.busy);fin.hidden=!(etat.running&&bout)};
const taille=()=>{const w=ecran.clientWidth,seul=document.fullscreenElement===appli;if(!w)return;
const z=Math.min(1,Math.max(.6,w/1240)),l=Math.max(w/z,1240),h=seul?ecran.clientHeight/z:Math.max(700,Math.min(820,l*.6));
cadre.style.width=l+"px";cadre.style.height=h+"px";cadre.style.transform="scale("+z+")";cale.style.width=l*z+"px";cale.style.height=h*z+"px"};
addEventListener("message",e=>{if(e.source!==cadre.contentWindow||!e.data||!e.data.pklab)return;
if(e.data.onlyApp){dis(D.only);clearTimeout(retour);retour=setTimeout(peint,5000);return}
etat=e.data;btn.disabled=false;peint()});
const envoie=m=>cadre.contentWindow.postMessage({pklabDemo:m},"*");
cadre.addEventListener("load",()=>envoie("hello"));envoie("hello");
btn.addEventListener("click",()=>envoie("next"));
if(!appli.requestFullscreen)plein.hidden=true;
plein.addEventListener("click",()=>document.fullscreenElement?document.exitFullscreen():appli.requestFullscreen().catch(()=>{}));
document.addEventListener("fullscreenchange",()=>{plein.textContent=document.fullscreenElement?D.small:D.full;taille()});
new ResizeObserver(taille).observe(ecran);taille()}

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
