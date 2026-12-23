const colors = ['#1f6f62','#3a4f94','#8a3f7d','#55701f','#8a5220','#1f6a92','#7a6510'];
const rubric = '#b02a17', ink = '#2b241c', paper = '#f1e9d2';
const nameFont = '700 13px "Iowan Old Style","Palatino Linotype",Palatino,P052,"URW Palladio L",Georgia,serif';
const tallyFont = '600 11px "Avenir Next","Segoe UI",system-ui,Arial,sans-serif';
const shade = row => {
  const suffix = row.id.replace('spot_', '');
  const value = Number.isSafeInteger(Number(suffix)) ? Number(suffix) : parseInt(suffix.slice(-6), 16);
  return colors[value % colors.length || 0];
};
const clamp = (n,lo,hi) => Math.max(lo,Math.min(hi,n));

// Cells to the nearest cell of another kind, for engraving lines that follow the real edges.
function shoreDistance(kinds) {
  const near = new Float32Array(65536).fill(99);
  const before = [[-1,0,1],[0,-1,1],[-1,-1,1.4],[1,-1,1.4]];
  const after = before.map(([dx,dy,cost]) => [-dx,-dy,cost]);
  const relax = (i,steps) => {
    for(const [dx,dy,cost] of steps) {
      const x=(i&255)+dx, y=(i>>8)+dy;
      if(x<0||x>255||y<0||y>255) continue;
      const j=y*256+x;
      near[i]=Math.min(near[i],kinds[j]===kinds[i]?near[j]+cost:cost/2);
    }
  };
  for(let i=0;i<65536;i++) relax(i,before);
  for(let i=65535;i>=0;i--) relax(i,after);
  return near;
}

function sampleCells(field,u,v) {
  const x=clamp(u-.5,0,254.99), y=clamp(v-.5,0,254.99);
  const left=Math.floor(x), top=Math.floor(y), i=top*256+left, across=x-left, down=y-top;
  const upper=field[i]+(field[i+1]-field[i])*across;
  const lower=field[i+256]+(field[i+257]-field[i+256])*across;
  return upper+(lower-upper)*down;
}

// Slow variation of the paper, one value per cell.
function paperStains() {
  const seeds=Float32Array.from({length:65536}, (_,i) => (Math.imul(i+7,2654435761)>>>24)/128-1);
  return seeds.map((_,i) => {
    const x=i&255, y=i>>8;
    return 5*sampleCells(seeds,x/11,y/11)+3*sampleCells(seeds,40+x/3,y/3);
  });
}

// Light falls from the northwest. Lines and shadows are decoration, never extra terrain.
function engrave(kind,walls,shore,u,v) {
  const shadow=() => sampleCells(walls,u-.9,v-.9);
  if(kind===0) return -46*shadow();
  const edge=sampleCells(shore,u,v);
  if(kind===2) return (edge<.7 ? -44 : edge%1.7<.55 ? -26*Math.exp(-edge/9) : 0)-30*shadow();
  const lit=1-sampleCells(walls,u-.6,v-.6), dark=1-sampleCells(walls,u+.6,v+.6);
  return 34*lit-40*dark-12*Math.exp(-edge/2);
}

// Each pixel takes its pigment from its exact game cell.
function drawTerrain(map) {
  const detail=5, size=256*detail;
  const image=document.createElement('canvas');
  image.width=image.height=size;
  const ctx=image.getContext('2d');
  const pixels=ctx.createImageData(size,size);
  const kinds=Uint8Array.from(map.terrain, c => {
    const flags=parseInt(c,16);
    return flags===0 ? 0 : (flags & 13)===1 ? 2 : 1;
  });
  const walls=Float32Array.from(kinds, kind => kind===1 ? 1 : 0);
  const shore=shoreDistance(kinds), stains=paperStains();
  const pigments=[map.number===0?[207,199,158]:[186,201,174],[122,107,84],[111,158,171]];
  for(let y=0;y<size;y++) for(let x=0;x<size;x++) {
    const cell=Math.floor(y/detail)*256+Math.floor(x/detail), kind=kinds[cell];
    const u=(x+.5)/detail, v=(y+.5)/detail;
    let tone=stains[cell]+(Math.imul(x*73856093^y*19349663,83492791)>>>28)/3-2.5;
    if(kind===1&&(u+v)%2.5<.8) tone-=10;
    if(kind===2||shore[cell]<4) tone+=engrave(kind,walls,shore,u,v);
    const p=4*(y*size+x), pigment=pigments[kind];
    for(let c=0;c<3;c++) pixels.data[p+c]=pigment[c]+tone;
    pixels.data[p+3]=255;
  }
  ctx.putImageData(pixels,0,0);
  return image;
}

function mapEditor(canvas, api) {
  const ctx = canvas.getContext('2d');
  let w,h,minScale,view,mode='select',drag,cache,hover,hovered,frame;
  let labels = true, grid = true, targets = [];
  const corners = ['nw','ne','se','sw'];
  // The legend and zoom float over this strip, so labels stay out of it.
  const strip = 54;
  function schedule() {
    if(!frame) frame=requestAnimationFrame(() => {frame=null;paint();});
  }
  function fit() {
    view = {x:(w-minScale*256)/2,y:(h-minScale*256)/2-12,scale:minScale};
    schedule();
  }
  function limit() {
    const size = 256*view.scale;
    const cap = (p,range) => size <= range ? (range-size)/2 : clamp(p,range-size-24,24);
    view.x=cap(view.x,w);
    view.y=cap(view.y+12,h-24)-12;
    schedule();
  }
  function zoom(factor,x=w/2,y=h/2) {
    view=zoomAt(view,x,y,clamp(factor*view.scale,minScale,Math.max(44,minScale*12))/view.scale);
    if(view.scale<=minScale+.001) fit(); else limit();
  }
  function focus() {
    const row=api.selected();
    if(!row) return;
    const b=bounds(row);
    const scale=clamp(Math.min((w-70)/b.width,(h-100)/b.height),minScale,38);
    view={scale,x:w/2-(b.left+b.width/2)*scale,y:h/2-12-(b.top+b.height/2)*scale};
    limit();
  }
  function rect(row) {
    const b=bounds(row),s=view.scale;
    const x=view.x+b.left*s,y=view.y+b.top*s,width=b.width*s,height=b.height*s;
    return {x,y,width,height,points:[[x,y],[x+width,y],[x+width,y+height],[x,y+height]]};
  }
  function drawFrame() {
    const {x,y,scale:s}=view, size=256*s, band=6;
    ctx.save();
    if(size<=w) {ctx.shadowColor='#04060cb0';ctx.shadowBlur=24;ctx.shadowOffsetY=7;}
    ctx.fillStyle=paper;
    ctx.fillRect(x-band,y-band,size+2*band,size+2*band);
    ctx.restore();
    ctx.fillStyle=ink;
    for(let i=0;i<256;i+=32) {
      const from=i*s, length=16*s;
      for(const edge of [-band+1.5,size+1.5]) {
        ctx.fillRect(x+from,y+edge,length,band-3);
        ctx.fillRect(x+edge,y+from,band-3,length);
      }
    }
    ctx.strokeStyle=ink;ctx.lineWidth=1;
    ctx.strokeRect(x-.5,y-.5,size+1,size+1);
  }
  function drawGrid() {
    const {x,y,scale:s}=view;
    const step=s>=9?1:16;
    ctx.save();
    ctx.lineWidth=.8;
    for(let i=step;i<256;i+=step) {
      ctx.strokeStyle=ink+(i%32===0?'38':'1c');
      ctx.beginPath();ctx.moveTo(x+i*s,y);ctx.lineTo(x+i*s,y+256*s);
      ctx.moveTo(x,y+i*s);ctx.lineTo(x+256*s,y+i*s);ctx.stroke();
    }
    drawScale();
    ctx.restore();
  }
  function drawScale() {
    const {x,y,scale:s}=view;
    const step=[1,2,4,8,16,32].find(cells=>cells*s>=56)??64;
    const overMap={column:y<20,row:x<26};
    ctx.font=tallyFont;ctx.lineJoin='round';ctx.lineWidth=3;ctx.strokeStyle=paper;
    const number=(text,left,top,inside)=>{
      if(inside) ctx.strokeText(text,left,top);
      ctx.fillStyle=inside?ink:'#b9b7b0';
      ctx.fillText(text,left,top);
    };
    for(let i=0;i<256;i+=step) {
      const across=x+(i+.5)*s, down=y+(i+.5)*s;
      ctx.textAlign='center';
      if(!overMap.row||across>40) number(i,across,overMap.column?14:y-11,overMap.column);
      ctx.textAlign=overMap.row?'left':'right';
      if(i&&(!overMap.column||down>28)) number(i,overMap.row?5:x-9,down+4,overMap.row);
    }
  }
  function outline(row,state) {
    const {x,y,width,height}=rect(row);
    const tint=state==='active'?rubric:shade(row);
    ctx.fillStyle=tint+({active:'22',hover:'2b'}[state]??'0f');
    ctx.fillRect(x,y,width,height);
    if(state) {
      ctx.strokeStyle=paper+'e0';ctx.lineWidth=5.5;
      ctx.strokeRect(x,y,width,height);
    }
    ctx.strokeStyle=tint+(state?'':'c4');
    ctx.lineWidth=state?2.5:1.25;
    ctx.setLineDash(state?[]:[5,3]);
    ctx.strokeRect(x,y,width,height);
    ctx.setLineDash([]);
    if(state==='active') drawGrips(row);
  }
  function isTiny(row) {
    const {width,height}=rect(row);
    return Math.min(width,height)<20;
  }
  function drawGrips(row) {
    const {x,y,width,height,points}=rect(row);
    if(isTiny(row)) {
      const radius=Math.max(width,height)/2+10;
      for(const [color,line] of [[paper,5.5],[rubric,2.5]]) {
        ctx.strokeStyle=color;ctx.lineWidth=line;
        ctx.beginPath();ctx.arc(x+width/2,y+height/2,radius,0,2*Math.PI);ctx.stroke();
      }
      return;
    }
    ctx.fillStyle=paper;ctx.strokeStyle=rubric;ctx.lineWidth=2;
    for(const [cx,cy] of points) {
      ctx.fillRect(cx-4.5,cy-4.5,9,9);ctx.strokeRect(cx-4.5,cy-4.5,9,9);
    }
  }
  // Zoomed in, a zone keeps its marker in view even when its center is not.
  function anchor(row) {
    const {x,y,width,height}=rect(row);
    const middle=(from,length,limit)=>{
      const low=Math.max(from,0),high=Math.min(from+length,limit),inset=Math.min(24,(high-low)/2);
      return high<low?NaN:clamp(from+length/2,low+inset,high-inset);
    };
    const pin={cx:middle(x,width,w),cy:middle(y,height,h-strip)};
    return pin.cx>=0&&pin.cy>=0?pin:null;
  }
  function caption(row,state) {
    const name=state||view.scale*256>=440?api.name(row.monster):'';
    const {width,height}=bounds(row);
    const resizing=state==='active'&&drag?.preview;
    const tally='×'+row.count+(resizing?'  ·  '+width+' × '+height:'');
    ctx.font=nameFont;
    const indent=name?Math.ceil(ctx.measureText(name).width)+5:0;
    ctx.font=tallyFont;
    return {name,tally,indent,width:indent+Math.ceil(ctx.measureText(tally).width)};
  }
  function labelArea() {
    const {x,y,scale:s}=view;
    return {left:Math.max(5,x+4),top:Math.max(22,y+4),right:Math.min(w-5,x+256*s-4),bottom:Math.min(h-strip,y+256*s-4)};
  }
  function place({cx,cy},width,height,pins) {
    const area=labelArea(), row=height+2;
    const centered=clamp(cx-width/2,area.left,area.right-width);
    const spots=[[centered,cy-7-height],[centered,cy+7],[cx+9,cy-height/2],[cx-9-width,cy-height/2],
      [cx+6,cy-5-height],[cx-6-width,cy-5-height],[cx+6,cy+5],[cx-6-width,cy+5]];
    for(let ring=1;ring<4;ring++) spots.push([centered,cy-7-height-ring*row],[centered,cy+7+ring*row]);
    const boxes=spots.map(([left,top])=>({left,top,right:left+width,bottom:top+height})).filter(box=>
      box.left>=area.left&&box.right<=area.right&&box.top>=area.top&&box.bottom<=area.bottom&&
      !targets.some(t=>box.left<t.right+3&&box.right>t.left-3&&box.top<t.bottom+1&&box.bottom>t.top-1));
    const coversPin=box=>pins.some(p=>p.cx>box.left-3&&p.cx<box.right+3&&p.cy>box.top-3&&p.cy<box.bottom+3);
    return boxes.find(box=>!coversPin(box))??boxes[0];
  }
  function drawPin({cx,cy},tint,radius) {
    ctx.beginPath();
    ctx.moveTo(cx,cy-radius);ctx.lineTo(cx+radius,cy);ctx.lineTo(cx,cy+radius);ctx.lineTo(cx-radius,cy);
    ctx.closePath();
    ctx.strokeStyle=paper;ctx.lineWidth=2.5;ctx.stroke();
    ctx.fillStyle=tint;ctx.fill();
  }
  function drawLeader({cx,cy},box) {
    const end=box.top>cy?box.top:box.bottom;
    const crossed=targets.some(t=>cx>t.left&&cx<t.right&&t.top<Math.max(cy,end)&&t.bottom>Math.min(cy,end));
    if(crossed||Math.abs(end-cy)<12||cx<box.left||cx>box.right) return;
    ctx.strokeStyle=ink+'99';ctx.lineWidth=1;
    ctx.beginPath();ctx.moveTo(cx,cy);ctx.lineTo(cx,end);ctx.stroke();
  }
  function write({name,tally,indent},left,baseline,color,halo) {
    ctx.lineJoin='round';ctx.textAlign='left';
    for(const [font,text,start] of [[nameFont,name,left],[tallyFont,tally,left+indent]]) {
      ctx.font=font;
      if(halo) {ctx.strokeStyle=paper+'e6';ctx.lineWidth=3.5;ctx.strokeText(text,start,baseline);}
      ctx.fillStyle=color;ctx.fillText(text,start,baseline);
    }
  }
  function plate({left,top,right,bottom},tint) {
    const cut=4;
    ctx.beginPath();
    ctx.moveTo(left+cut,top);ctx.lineTo(right-cut,top);ctx.lineTo(right,top+cut);ctx.lineTo(right,bottom-cut);
    ctx.lineTo(right-cut,bottom);ctx.lineTo(left+cut,bottom);ctx.lineTo(left,bottom-cut);ctx.lineTo(left,top+cut);
    ctx.closePath();
    ctx.strokeStyle=paper;ctx.lineWidth=3;ctx.stroke();
    ctx.fillStyle=tint;ctx.fill();
  }
  function markSelected(row) {
    const pin=anchor(row);
    if(!pin) return;
    const text=caption(row,'active'), area=labelArea(), r=rect(row);
    const width=text.width+20, height=24, gap=isTiny(row)?16:9;
    const left=clamp(isTiny(row)?pin.cx-width/2:r.x-1,area.left,area.right-width);
    const above=r.y-gap-height;
    const top=above>=area.top?above:Math.max(area.top,isTiny(row)?r.y+r.height+gap:r.y+gap);
    const box={row,left,top,right:left+width,bottom:top+height};
    plate(box,rubric);
    write(text,left+10,top+16.5,'#fff8e6');
    targets.push(box);
  }
  function mark(row,state,pins) {
    const pin=anchor(row);
    if(!pin) return;
    drawPin(pin,shade(row),state?5.5:4.5);
    if(!labels&&!state) return;
    const text=caption(row,state), pad=state?9:0;
    const box=place(pin,text.width+2*pad,state?22:15,pins.filter(p=>p.cx!==pin.cx||p.cy!==pin.cy));
    if(!box) return;
    drawLeader(pin,box);
    if(state) plate(box,ink);
    write(text,box.left+pad,box.top+(state?15.5:12),state?paper:ink,!state);
    targets.push({row,...box});
  }
  function paint() {
    if(!view) return;
    const map=api.map();
    if(!cache||cache.map!==map) cache={map,image:drawTerrain(map)};
    const {x,y,scale:s}=view;
    ctx.clearRect(0,0,w,h);
    drawFrame();
    ctx.imageSmoothingQuality='high';
    ctx.drawImage(cache.image,x,y,s*256,s*256);
    if(grid) drawGrid();
    const active=drag?.preview??api.selected();
    const pointed=drag||hovered?.id===active?.id?null:hovered;
    const others=api.rows().filter(r=>r.id!==active?.id&&r.id!==pointed?.id);
    for(const row of others) outline(row);
    if(pointed) outline(pointed,'hover');
    if(active) outline(active,'active');
    const pins=[...others,pointed,active].map(row=>row&&anchor(row)).filter(Boolean);
    targets=[];
    if(active) markSelected(active);
    if(pointed) mark(pointed,'hover',pins);
    for(const row of others) mark(row,null,pins);
    const chosen=active&&anchor(active);
    if(chosen) drawPin(chosen,rubric,5.5);
    api.scale(Math.round(100*s/minScale));
  }
  function screen(event) {
    const box=canvas.getBoundingClientRect();
    const x=event.clientX-box.left,y=event.clientY-box.top;
    const a=Math.floor((x-view.x)/view.scale),b=Math.floor((y-view.y)/view.scale);
    return {x,y,a,b,cell:[clamp(a,0,255),clamp(b,0,255)],inside:a>=0&&a<=255&&b>=0&&b<=255};
  }
  function handle(p) {
    const row=api.selected();
    if(!row||isTiny(row)) return;
    const r=rect(row);
    const dx=Math.min(7,r.width*.36),dy=Math.min(7,r.height*.36);
    const i=r.points.findIndex(([x,y])=>Math.abs(x-p.x)<=dx&&Math.abs(y-p.y)<=dy);
    return corners[i];
  }
  function hits(p) {
    const label=targets.find(t=>p.x>=t.left&&p.x<=t.right&&p.y>=t.top&&p.y<=t.bottom);
    if(label) return [label.row];
    return hitZones(api.rows(),p.a,p.b);
  }
  function down(e) {
    if(drag||!view||e.button===2) return;
    const p=screen(e);
    const which = e.button===1 || e.shiftKey ? 'pan' : mode;
    const corner=which==='select'&&handle(p);
    let action=which,row;
    if(which==='select') {
      const selected=api.selected(),over=hits(p);
      row=corner?selected:over.find(r=>r.id===selected?.id)??over[0];
      if(!row) action='pan';
      else action=corner?'resize':'move';
    }else if(which==='draw'){
      if(!p.inside) return;
      row=api.newRow(p.cell);
    }
    drag={pointer:e.pointerId,p,action,row,corner,view};
    canvas.setPointerCapture(e.pointerId);
    canvas.style.cursor=action==='pan'?'grabbing':'crosshair';
  }
  function move(e) {
    if(!view) return;
    const p=screen(e);
    hover=p.inside?p.cell:null;
    api.position(hover);
    if(!drag) {
      const corner=mode==='select'&&handle(p);
      canvas.style.cursor=mode==='pan'||e.shiftKey?'grab':mode==='draw'?'crosshair':corner?corner+'-resize':hits(p).length?'move':'default';
      return;
    }
    if(e.pointerId!==drag.pointer) return;
    const {row,action,p:from}=drag;
    const dx=p.x-from.x,dy=p.y-from.y;
    if(!drag.moved && Math.hypot(dx,dy)<3) return;
    drag.moved=true;
    if(action==='pan'){
      view={...drag.view,x:drag.view.x+dx,y:drag.view.y+dy};limit();
    }else if(action==='draw') drag.preview={...row,end:p.cell};
    else if(action==='resize') drag.preview=resizeBy(row,drag.corner,Math.round(dx/view.scale),Math.round(dy/view.scale));
    else drag.preview=shiftZone(row,p.a-from.a,p.b-from.b);
    schedule();
  }
  function cancel() {
    if(drag&&canvas.hasPointerCapture(drag.pointer)) canvas.releasePointerCapture(drag.pointer);
    drag=null;canvas.style.cursor='';schedule();
  }
  function finish(e) {
    if(!drag||drag.pointer!==e.pointerId) return;
    move(e);
    const {action,row,preview,moved,p}=drag;
    cancel();
    if(action==='draw') api.edit(preview??row,true);
    else if(preview) api.edit(preview,false);
    else if(!moved && row) {
      const over=hits(p);
      const next=(over.findIndex(r=>r.id===api.selected()?.id)+1)%over.length;
      api.select(over[next]?.id??row.id);
    }
  }
  canvas.addEventListener('pointerdown',down);
  canvas.addEventListener('pointermove',move);
  canvas.addEventListener('pointerup',finish);
  canvas.addEventListener('pointercancel',cancel);
  canvas.addEventListener('lostpointercapture',e=>{if(drag?.pointer===e.pointerId)cancel()});
  canvas.addEventListener('pointerleave',()=>api.position(null));
  canvas.addEventListener('wheel',e=>{
    if(drag||!view)return;
    e.preventDefault();
    const {x,y}=screen(e);
    zoom(e.deltaY<0?1.25:.8,x,y);
  },{passive:false});
  new ResizeObserver(()=>{
    const ratio=window.devicePixelRatio||1;
    w=canvas.clientWidth;h=canvas.clientHeight;
    if(!w||!h) return;
    canvas.width=Math.round(w*ratio);canvas.height=Math.round(h*ratio);
    ctx.setTransform(ratio,0,0,ratio,0,0);
    minScale=Math.max(.5,Math.min(w-72,h-92)/256);
    fit();
  }).observe(canvas);
  return {fit,zoom,focus,schedule,cancel,dragging:()=>!!drag,mode:value=>{cancel();mode=value},
    setGrid:value=>{grid=value;schedule()},setLabels:value=>{labels=value;schedule()},
    hover:row=>{hovered=row;schedule()}};
}
