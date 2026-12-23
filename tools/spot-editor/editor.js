const $ = id => document.getElementById(id);
const data = JSON.parse($('data').textContent);
const {maps,connected} = data;
const token = new URLSearchParams(location.hash.slice(1)).get('token');
const icons = {
  pointer:'M5 3l15 11-7 1-4 6z',draw:'M3 9V4h5m8 0h5v5m0 6v5h-5m-8 0H3v-5M12 8v8M8 12h8',
  pan:'M6 13V6a1.5 1.5 0 0 1 3 0v5-7a1.5 1.5 0 0 1 3 0v7-6a1.5 1.5 0 0 1 3 0v7-4a1.5 1.5 0 0 1 3 0v8q0 5-5 5h-2q-2 0-4-2l-5-6q1-3 4 0z',
  upload:'M4 15v5h16v-5M12 15V3m-5 5 5-5 5 5',download:'M4 15v5h16v-5M12 3v12m-5-5 5 5 5-5',
  undo:'M4 10h10a6 6 0 0 1 6 6v2M9 5l-5 5 5 5',redo:'M20 10H10a6 6 0 0 0-6 6v2m11-13 5 5-5 5',
  search:'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 6 6',
  history:'M3 5v5h5M3.5 10a9 9 0 1 1 2 8M12 7v5l3 2',
  help:'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0zM9.5 9a2.5 2.5 0 0 1 5 0c0 2-2.5 2-2.5 4m0 3v.1',
  map:'M2 5l7-2 6 2 7-2v16l-7 2-6-2-7 2zM9 3v16m6 2V5',
  label:'M3 4h9l9 9-8 8-10-10zM8 8v.5',
  focus:'M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z',
  plus:'M12 5v14M5 12h14', minus:'M5 12h14', x:'M5 5l14 14M5 19 19 5',
  grid:'M3 3h18v18H3zM9 3v18m6 0V3M3 9h18M3 15h18',
  copy:'M9 9h12v12H9zM15 6V3H3v12h3',trash:'M3 6h18m-13 0V3h8v3m-11 0 1 15h12l1-15M10 10v7m4-7v7'
};
if(connected){
  $('review').textContent='Publish';
  $('review').dataset.icon='upload';
  $('history').hidden=$('backup').hidden=false;
}
for(const node of document.querySelectorAll('[data-icon]')){
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  const path=document.createElementNS(svg.namespaceURI,'path');
  path.setAttribute('d',icons[node.dataset.icon]);
  svg.setAttribute('viewBox','0 0 24 24');
  svg.setAttribute('aria-hidden','true');
  svg.setAttribute('stroke','currentColor');
  svg.setAttribute('fill','none');
  svg.setAttribute('stroke-width','1.7');
  svg.setAttribute('stroke-linejoin','round');
  svg.setAttribute('stroke-linecap','round');
  svg.append(path);node.prepend(svg);
  if(node.title) node.setAttribute('aria-label',node.title);
}

const make=(tag,text,cls)=>{
  const node=document.createElement(tag);
  if(text!==undefined)node.textContent=text;
  if(cls)node.className=cls;
  return node;
};
const title=s=>s.replaceAll('_',' ').replace(/\b\w/g,c=>c.toUpperCase());
const fields=$('fields'), field=k=>fields.elements.namedItem(k);
const modal=$('dialog');
let draft,board,revision,toastTimer,working=false;
const sum=rows=>rows.reduce((n,r)=>n+r.count,0);
const activeMap=()=>maps.find(m=>m.number===draft.map);
const mapRows=()=>draft.rows.filter(r=>r.map===draft.map);
const species=key=>draft.monsters.find(m=>m.key===key);
const selectOptions=(input,entries)=>input.replaceChildren(...entries.map(([value,label])=>new Option(label,String(value))));
const showError=error=>dialog('Could not complete action',error.message);
function notify(text){
  clearTimeout(toastTimer);
  $('toast').textContent=text;$('toast').hidden=false;
  toastTimer=setTimeout(()=>$('toast').hidden=true,3100);
}
function dialog(heading,text,actions=[]){
  $('dialogTitle').textContent=heading;
  $('dialogBody').replaceChildren(make('div',text));
  $('actions').replaceChildren();
  for(const [label,action,cls] of actions){
    const button=make('button',label,cls);
    button.onclick=()=>{if(action()!==false)modal.close()};
    $('actions').append(button);
  }
  if(!modal.open)modal.showModal();
  return $('dialogBody');
}
function setMode(mode){
  board.mode(mode);
  for(const btn of $('modes').children)btn.setAttribute('aria-pressed',btn.id===mode);
  $('hint').hidden=mode==='select';
  $('hint').textContent=mode==='draw'?'Drag to draw · Esc to cancel':'Drag the map · V to select';
}
function switchMap(number){
  draft.map=number;draft.selected=mapRows()[0]?.id??null;
  $('search').value='';board.hover(null);board.fit();setMode('select');render();
}
function selectRow(id){
  const row=draft.rows.find(r=>r.id===id);
  if(!row)return;
  if(row.map!==draft.map) board.fit();
  draft.map=row.map;draft.selected=id;
  board.hover(null);setMode('select');render();
}
function commit(rows,id,monsters=draft.monsters){
  const row=rows.find(r=>r.id===id);
  const map=row?.map??draft.map;
  if(map!==draft.map)board.fit();
  draft.commit(rows,map,id,monsters);
  board.hover(null);setMode('select');render();
}
function edit(row,create=false){
  const next=create?[...draft.rows,row]:draft.rows.map(r=>r.id===row.id?row:r);
  commit(next,row.id);
  if(create)notify('Zone added. Choose a monster and count.');
}
function newRow(cell){
  return {id:nextSpotId(draft.used),map:draft.map,monster:draft.current?.monster??draft.monsters[0].key,
    start:cell,end:cell,count:1,distance:5,facing:255};
}
function undoOrRedo(action){
  const before=draft.map;
  board.cancel();draft[action]();
  if(draft.map!==before)board.fit();
  $('search').value='';setMode('select');render();
}
function problems(){
  const issues=validateSpawns(draft.rows,draft.monsters,maps);
  if(!draft.rows.length)issues.push({message:'Add at least one zone.'});
  const slots=sum(draft.rows)+data.npcCount;
  if(slots>4799)issues.push({message:'Actor capacity exceeded. '+slots+' / 4799, including NPCs.'});
  return issues;
}
function listRows(reveal=false){
  const query=$('search').value.toLowerCase().trim();
  const rows=mapRows().filter(r=>[title(r.monster),r.id,r.monster].some(v=>v.toLowerCase().includes(query)));
  $('listCount').textContent='Zones · '+rows.length;
  const list=$('zones');
  const oldTop=list.scrollTop;
  list.replaceChildren();
  let active;
  for(const row of rows){
    const button=make('button',undefined,'zone');
    const dot=make('span',undefined,'swatch');
    dot.style.color=shade(row);
    const label=make('span',title(row.monster));
    label.append(make('small',row.start.join(', ')+'  →  '+row.end.join(', ')));
    button.append(dot,label,make('span','×'+row.count,'count'));
    button.title=row.id;
    button.setAttribute('aria-pressed',row.id===draft.selected);
    if(row.id===draft.selected)active=button;
    button.onclick=()=>selectRow(row.id);
    button.onmouseenter=()=>board.hover(row);
    button.onmouseleave=()=>board.hover(null);
    list.append(button);
  }
  if(!rows.length)list.append(make('p',query?'No matching zones.':'Draw the first zone on this map.','pad'));
  list.scrollTop=oldTop;
  if(reveal&&active){
    const a=active.getBoundingClientRect(),b=list.getBoundingClientRect();
    if(a.top<b.top || a.bottom>b.bottom){
      list.scrollTop+=a.top-b.top;
      list.scrollLeft+=a.left-b.left;
    }
  }
}
function describe(row){
  const kind=species(row.monster);
  const area=bounds(row);
  const eligible=countCells(row,activeMap().terrain);
  const total=area.width*area.height;
  $('zoneId').textContent=row.id;
  $('name').textContent=title(row.monster);
  $('speciesInfo').textContent='Level '+kind.level+'  ·  Type '+kind.number;
  $('size').textContent=area.width+' × '+area.height;
  $('coverage').textContent=eligible.toLocaleString('en')+' of '+total.toLocaleString('en')+' cells spawnable';
  $('coverage').classList.toggle('danger',eligible===0);
  document.querySelector('.meter div').style.width=eligible/total*100+'%';
  const options=[[255,'Random · FF'],[254,'Fixed · FE (repack)']];
  for(let i=0;i<8;i++)options.push([i,'Direction '+i]);
  if(!options.some(([v])=>v===row.facing))options.push([row.facing,'Fixed · '+row.facing]);
  selectOptions(field('facing'),options);
  selectOptions(field('monster'),draft.monsters.map(m=>[m.key,title(m.key)]).sort((a,b)=>a[1].localeCompare(b[1])));
  const values={...row,x1:row.start[0],y1:row.start[1],x2:row.end[0],y2:row.end[1]};
  for(const input of fields.elements)if(input.name){
    input.value=values[input.name]??'';
    if(input.name==='life'||input.name==='respawn_seconds')input.placeholder=kind[input.name];
  }
  $('clear').disabled=!row.life&&!row.respawn_seconds;
  const overlaps=mapRows().filter(r=>{
    const b=bounds(r);
    return r.id!==row.id&&b.left<=area.right&&b.right>=area.left&&b.top<=area.bottom&&b.bottom>=area.top;
  });
  $('intersections').replaceChildren(make('b','Overlapping zones · '+overlaps.length));
  for(const r of overlaps){
    const btn=make('button',title(r.monster));
    btn.append(make('small','×'+r.count));btn.onclick=()=>selectRow(r.id);
    $('intersections').append(btn);
  }
}
function render(){
  $('map').value=String(draft.map);
  $('undo').disabled=!draft.canUndo;$('redo').disabled=!draft.canRedo;
  const issues=problems();
  const state=issues.length?issues.length+' issues':draft.dirty?'Edited':'Ready';
  $('status').textContent=(connected?'PostgreSQL · v'+revision:'Local')+' · '+state;
  $('status').className=issues.length?'invalid':draft.dirty?'changed':'';
  const local=mapRows();
  $('totals').replaceChildren(make('strong',local.length),'zones · ',make('strong',sum(local)),'monsters');
  $('details').hidden=!draft.current;$('empty').hidden=!!draft.current;
  if(draft.current)describe(draft.current);
  listRows(true);board.schedule();
}
fields.onsubmit=e=>e.preventDefault();
fields.onchange=e=>{
  const input=e.target,row=draft.current;
  if(!row||!input.name)return;
  if(!input.checkValidity()){
    notify('Not applied. '+input.validationMessage);
    describe(row);return;
  }
  const key=input.name;
  const value=key==='monster'?input.value:Number(input.value);
  const next=structuredClone(row);
  if(['x1','y1','x2','y2'].includes(key))next[key[1]==='1'?'start':'end'][key[0]==='x'?0:1]=value;
  else if(input.value==='')delete next[key];
  else next[key]=value;
  edit(next);
};
$('clear').onclick=()=>{
  const {life,respawn_seconds,...other}=draft.current;
  edit(other);
};
$('copy').onclick=()=>{
  const copy={...draft.current,id:nextSpotId(draft.used)};
  commit([...draft.rows,copy],copy.id);
  notify('Duplicated in place. Drag to move the new zone.');
};
$('remove').onclick=()=>{
  const row=draft.current;
  dialog('Delete zone?',title(row.monster)+' · '+row.count+' monsters\n'+row.id,[
    ['Cancel',()=>{}],['Delete zone',()=>{
      const rows=draft.rows.filter(r=>r.id!==row.id);
      commit(rows,rows.find(r=>r.map===draft.map)?.id??null);
    },'danger']]);
};
$('search').oninput=()=>listRows();
$('map').onchange=e=>switchMap(Number(e.target.value));
$('undo').onclick=()=>undoOrRedo('undo');
$('redo').onclick=()=>undoOrRedo('redo');
for(const mode of ['select','draw','pan'])$(mode).onclick=()=>setMode(mode);
$('add').onclick=()=>{setMode('draw');$('scene').scrollIntoView({block:'nearest'})};
$('fit').onclick=()=>board.fit();$('focus').onclick=()=>board.focus();
$('out').onclick=()=>board.zoom(.8);$('in').onclick=()=>board.zoom(1.25);
for(const id of ['labels','grid'])$(id).onclick=()=>{
  const on=$(id).getAttribute('aria-pressed')!=='true';
  $(id).setAttribute('aria-pressed',on);
  if(id==='grid')board.setGrid(on);else board.setLabels(on);
};
$('help').onclick=()=>dialog('Editing zones',
  'Select a zone in the list or on the terrain. Click again to cycle through overlapping zones.\n\nD draws a zone. V selects it. Drag the selection or its corners. Hold Shift to pan. Use the wheel to zoom, F to focus and 0 to fit.\n\nThe arrow keys move a selection by one cell. Undo and redo use Ctrl+Z and Ctrl+Shift+Z.\n\nA zone needs at least one spawnable cell. Blanks inherit the species values. Changes to a species affect every zone using it.\n\n'+
  (connected?'Publish creates a new revision. Each world loads it on its next start.':'This is the offline editor. Export a JSON backup to open in the PostgreSQL editor.'));
window.addEventListener('keydown',e=>{
  if(!draft||working||modal.open||e.target.matches('input,select,textarea'))return;
  if(e.key==='Escape'){setMode('select');return}
  if(board.dragging())return;
  const key=e.key.toLowerCase();
  if(e.ctrlKey||e.metaKey){
    if(key==='z'||key==='y'){e.preventDefault();undoOrRedo(e.shiftKey||key==='y'?'redo':'undo')}
    return;
  }
  const delta={arrowup:[0,-1],arrowdown:[0,1],arrowleft:[-1,0],arrowright:[1,0]}[key];
  if(delta&&draft.current){e.preventDefault();edit(shiftZone(draft.current,...delta));return}
  const button={v:'select',d:'draw',h:'pan',f:'focus','0':'fit'}[key];
  if(button)$(button).click();
});

const statGroups={
  255:['attribute','move_range','attack_range','view_range','max_item_level'],
  65535:['number','level','attack_type','skill'],
  4294967295:['life','defense','magic_defense','accuracy','evasion','item_rate','money_rate'],
  9007199254740991:['move_milliseconds','attack_milliseconds','respawn_seconds']
};
const ranges=Object.entries(statGroups).flatMap(([limit,names])=>names.map(key=>[key,Number(limit)]));
const minStat=k=>k==='life'||k.endsWith('seconds')?1:0;

function validateSpecies(monsters){
  if(!Array.isArray(monsters)||!monsters.length)throw Error('No species found.');
  const known=new Set([...ranges.map(([name])=>name),'key','damage','resistances']);
  const keys=new Set(),numbers=new Set();
  for(const m of monsters){
    if(!m || typeof m.key!=='string'||!/^[a-z0-9_]+$/.test(m.key)||Object.keys(m).some(k=>!known.has(k)))
      throw Error('Invalid species or unknown property.');
    if(keys.has(m.key)||numbers.has(m.number))throw Error('Duplicate monster name or type number.');
    keys.add(m.key);numbers.add(m.number);
    for(const [k,max] of ranges)if(!isInteger(m[k],minStat(k),max))throw Error(m.key+' · invalid '+k);
    for(const [k,n,max] of [['damage',2,4294967295],['resistances',4,255]]){
      if(!Array.isArray(m[k])||m[k].length!==n||!m[k].every(v=>isInteger(v,0,max)))throw Error(m.key+' · invalid '+k);
    }
    if(m.damage[0]>m.damage[1])throw Error('Minimum damage exceeds maximum.');
  }
}

$('stats').onclick=()=>{
  const kind=species(draft.current.monster);
  const next=structuredClone(kind);
  const form=make('form',undefined,'pair');
  form.onsubmit=e=>e.preventDefault();
  const save=()=>{
    if(!form.reportValidity())return false;
    for(const el of form.elements){
      const [key,i]=el.name.split('.');
      if(i===undefined)next[key]=Number(el.value);
      else next[key][i]=Number(el.value);
    }
    const monsters=draft.monsters.map(m=>m===kind?next:m);
    try{validateSpecies(monsters)}
    catch(err){$('statError').textContent=err.message;return false}
    commit(draft.rows,draft.selected,monsters);
  };
  const body=dialog(title(kind.key),'Species defaults apply to all '+draft.rows.filter(r=>r.monster===kind.key).length+
    ' zones for this monster. Local overrides take priority.',[['Cancel',()=>{}],['Apply defaults',save,'primary']]);
  const add=(name,value,max,min=0)=>{
    const el=make('input');el.type='number';el.min=min;el.max=max;el.value=value;el.name=name;el.required=true;
    const label=make('label',title(name.replace('.0',' 1').replace('.1',' 2').replace('.2',' 3').replace('.3',' 4')));
    if(name==='damage.0')label.textContent='Minimum damage';
    if(name==='damage.1')label.textContent='Maximum damage';
    label.append(el);form.append(label);
  };
  for(const [key,max] of ranges)if(key!=='number')add(key,kind[key],max,minStat(key));
  kind.damage.forEach((v,i)=>add('damage.'+i,v,4294967295));
  kind.resistances.forEach((v,i)=>add('resistances.'+i,v,255));
  const error=make('div','','danger');error.id='statError';
  body.append(form,error);
};

function download(name,content){
  const blob=new Blob([content],{type:'application/octet-stream'});
  const link=make('a');
  link.href=URL.createObjectURL(blob);link.download=name;
  link.click();setTimeout(()=>URL.revokeObjectURL(link.href),30000);
}
function backup(){
  const doc={format:'mu-spots-1',generation:'season-1',base:revision??null,rows:draft.rows,monsters:draft.monsters};
  download('mu-zones-'+(revision?'v'+revision:'local')+'.json',JSON.stringify(doc,null,2));
}
function totals(rows){
  return maps.map(m=>{
    const local=rows.filter(r=>r.map===m.number);
    return title(m.key)+'    '+local.length+' zones · '+sum(local)+' monsters';
  }).join('\n');
}
function changedFields(record,old,keys){
  const show=value=>JSON.stringify(value)??'default';
  return keys.filter(k=>show(record[k])!==show(old[k])).map(k=>k+' '+show(old[k])+' → '+show(record[k]));
}
function difference(rows,monsters,baseRows,baseMonsters){
  const before=new Map(baseRows.map(r=>[r.id,r]));
  const summary=[];
  rows.forEach((row,i)=>{
    const old=before.get(row.id);
    if(!old)summary.push('+ '+row.id+' · '+title(row.monster));
    else{
      const diff=changedFields(row,old,spawnFields());
      if(baseRows[i]?.id!==row.id)diff.push('order');
      if(diff.length)summary.push(row.id+' · '+diff.join(', '));
      before.delete(row.id);
    }
  });
  for(const id of before.keys())summary.push('− '+id);
  for(const [i,m] of monsters.entries()){
    const old=baseMonsters[i];
    const fields=old?changedFields(m,old,Object.keys(m)):['added'];
    if(fields.length)summary.push('Species · '+title(m.key)+' · '+fields.join(', '));
  }
  if(monsters.length<baseMonsters.length)summary.push('Species removed · '+(baseMonsters.length-monsters.length));
  return summary.length?'\n\n'+summary.length+' changes\n'+summary.join('\n'):'';
}
function replaceDraft(rows,monsters){
  const filter=rows.find(r=>r.map===draft.map)??rows[0];
  $('search').value='';
  commit(rows,filter?.id??null,monsters);
  notify('Draft loaded. Undo to restore the previous draft.');
}
function checkDraft(rows,monsters,allowUnfinished){
  validateSpecies(monsters);
  if(!Array.isArray(rows)||rows.length>4799||rows.some(r=>!r||typeof r!=='object'||Array.isArray(r)))
    throw Error('Expected an array of at most 4799 zones.');
  if(!allowUnfinished&&!rows.length)throw Error('At least one zone is required.');
  const errors=validateSpawns(rows,monsters,maps,{draft:allowUnfinished});
  if(errors.length)throw Error('Zone '+(errors[0].index+1)+' · '+errors[0].message);
}
async function readFile(file){
  if(!file)return;
  await busy(async()=>{
    if(file.size>2097152)throw Error('The file exceeds 2 MiB.');
    const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer());
    const json=file.name.toLowerCase().endsWith('.json');
    let rows,monsters=draft.monsters,base;
    let note='Only zones are replaced. TOML comments are discarded.';
    if(json){
      const doc=JSON.parse(text);
      if(doc?.format!=='mu-spots-1'||doc.generation!=='season-1')throw Error('Expected a Season 1 editor backup.');
      if(doc.base!=null)base=safeRevision(doc.base);
      rows=doc.rows;monsters=doc.monsters;
      note='This replaces your draft, including species defaults.';
    }else rows=withIds(parseSpawns(text));
    checkDraft(rows,monsters,json);
    const stale=connected&&base!=null&&base!==revision;
    if(stale)note='Backup v'+base+' will replace the entire draft on v'+revision+
        '. Changes by other editors can be lost if you publish. Review the differences from v'+revision+' below.';
    if(draft.dirty)note+='\nYou have unpublished edits. Undo brings them back.';
    const diff=connected?difference(rows,monsters,draft.original,draft.baseline):difference(rows,monsters,draft.rows,draft.monsters);
    dialog(stale?'Review outdated backup':'Replace the draft?',note+'\n\n'+totals(rows)+diff,
      [['Cancel',()=>{}],[stale?'Replace draft on v'+revision:'Load draft',()=>replaceDraft(rows,monsters),'primary']]);
  });
}
$('import').onclick=()=>$('file').click();
$('file').onchange=e=>{readFile(e.target.files[0]);e.target.value=''};
$('backup').onclick=backup;

async function catalog(body){
  if(!connected||!token)throw Error('Open the complete link printed by the editor launcher.');
  const response=await fetch('/catalog',{method:'POST',redirect:'error',credentials:'omit',
    headers:{'Content-Type':'application/json','X-Editor-Token':token},body:JSON.stringify(body)});
  const result=await response.json();
  if(!response.ok||result.error)throw Error(result.error||'Unable to reach the local editor.');
  return result;
}
function setInert(value){
  for(const node of document.querySelectorAll('#studio header,#studio main'))node.inert=value;
}
async function busy(action){
  if(working)return;
  working=true;
  setInert(true);
  try{await action()}catch(error){showError(error)}
  finally{setInert(false);working=false}
}
function safeRevision(n){
  if(!Number.isSafeInteger(n)||n<1)throw Error('Invalid publication number.');
  return n;
}
function readPublication(doc){
  safeRevision(doc.revision);
  checkDraft(doc.rows,doc.monsters,true);
  return doc;
}
function savePublication(){
  busy(async()=>{
    let result;
    const writing={base:revision,rows:draft.rows,monsters:draft.monsters};
    try{result=await catalog({action:'publish',...writing})}
    catch(error){
      try{
        const latest=readPublication(await catalog({action:'read'}));
        if(latest.revision!==revision+1 || difference(latest.rows,latest.monsters,writing.rows,writing.monsters))
          throw Error('Unconfirmed revision');
        result=latest;
      }catch{
        throw Error('Could not confirm publication. Keep this draft, check History and compare the latest version before retrying.');
      }
    }
    if(result.conflict)throw Error('Another revision was published. Download this draft before reloading the latest version. Nothing was overwritten.');
    if(result.validation)throw Error(result.validation);
    revision=safeRevision(result.revision);
    draft.original=draft.rows;draft.baseline=draft.monsters;
    render();notify('Published v'+revision+'. Worlds load it at the next start.');
  });
}
$('history').onclick=()=>busy(async()=>{
  const {revisions}=await catalog({action:'history'});
  const input=make('select');
  input.setAttribute('aria-label','Published revisions');
  selectOptions(input,revisions.map((n,i)=>[safeRevision(n),'Version '+n+(i?'':' · latest')]));
  const body=dialog('Publication history','Restore an earlier version as a draft. Publish to create a new revision. Existing versions stay available.',
    [['Cancel',()=>{}],['Restore draft',()=>busy(async()=>{
      const doc=readPublication(await catalog({action:'read',revision:Number(input.value)}));
      replaceDraft(doc.rows,doc.monsters);
    }),'primary']]);
  body.append(input);
});
$('review').onclick=()=>{
  const errors=problems();
  if(errors.length){
    const first=draft.rows[errors[0].index];
    const actions=[['Close',()=>{}]];
    if(first)actions.push(['Select zone',()=>selectRow(first.id),'primary']);
    if(!connected)actions.push(['Backup JSON',backup]);
    dialog('Fix before publishing',errors.slice(0,8).map(e=>[draft.rows[e.index]?.id,e.message].filter(Boolean).join(' · ')).join('\n'),actions);
    return;
  }
  const summary=totals(draft.rows)+difference(draft.rows,draft.monsters,draft.original,draft.baseline);
  if(connected){
    if(!draft.dirty){notify('Already on the published version.');return}
    dialog('Publish version '+(revision+1)+'?',summary+'\n\nUpdates all Season 1 worlds on their next start. Previous versions remain in History.',
      [['Cancel',()=>{}],['Publish version',savePublication,'primary']]);
  }else{
    dialog('Export the draft',summary+'\n\nJSON includes species and zones. Open that backup in the connected editor to publish. TOML includes zones only.',
      [['Zones TOML',()=>download('spawns.toml',formatSpawns(draft.rows))],['Backup JSON',backup,'primary']]);
  }
};
function start(doc,base=doc.revision){
  revision=base;
  draft=new Draft(withIds(doc.rows),doc.monsters);
  if(base!==doc.revision){
    draft.original=[];draft.baseline=[];
    notify('Recovered v'+doc.revision+' as a draft on v'+base+'. Review before publishing.');
  }
  const first=draft.current;
  const pick=draft.rows.find(r=>r.id==='spot_012'&&r.map===draft.map);
  if(pick)draft.selected=pick.id;
  if(!first||!activeMap()){draft.map=maps[0].number;draft.selected=mapRows()[0]?.id??null}
  selectOptions($('map'),maps.map(m=>[m.number,title(m.key)]));
  board=mapEditor($('canvas'),{
    map:activeMap,rows:mapRows,selected:()=>draft.current,name:title,
    position:cell=>$('position').textContent=cell?'X '+cell[0]+'  Y '+cell[1]:'X —  Y —',
    scale:value=>$('fit').textContent=value+'%',newRow,edit,select:selectRow
  });
  render();
}
window.addEventListener('beforeunload',e=>{
  if(draft?.dirty){e.preventDefault();e.returnValue=true}
});
async function recover(error,latest){
  const {revisions}=await catalog({action:'history'});
  const base=safeRevision(revisions[0]);
  if(base!==latest||revisions.length<2)throw error;
  const choice=make('select');
  choice.setAttribute('aria-label','Earlier revisions');
  selectOptions(choice,revisions.slice(1).map(n=>[safeRevision(n),'Version '+n]));
  const restore=async()=>{
    const doc=readPublication(await catalog({action:'read',revision:Number(choice.value)}));
    start(doc,base);
    setInert(false);
    modal.close();
  };
  const body=dialog('Cannot edit version '+base,error.message+
    '\nRecover an earlier version as a draft. Version '+base+' stays published until you confirm a new publication.',
    [['Retry',()=>location.reload()],['Recover draft',()=>{
      const button=$('actions').lastChild;
      button.disabled=true;
      restore().catch(err=>{message.textContent=err.message;button.disabled=false});
      return false;
    },'primary']]);
  const message=make('div','','danger');
  body.append(choice,message);
}
async function openEditor(){
  setInert(true);
  if(connected){
    const doc=await catalog({action:'read'});
    try{readPublication(doc)}catch(error){return recover(error,doc.revision)}
    start(doc);
  }else start(data);
  setInert(false);
}
modal.oncancel=e=>{if(!draft)e.preventDefault()};
$('close').onclick=()=>{if(draft)modal.close();else location.reload()};
openEditor().catch(error=>{
  dialog('Cannot load the editor',error.message+'\nCheck the local console and PostgreSQL migrations.',[['Retry',()=>location.reload(),'primary']]);
});
