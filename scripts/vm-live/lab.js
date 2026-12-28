'use strict';
// Fourth tab: rented test computers, their cost, and what was tried on them.
const lab = {key:'', timer:0, open:new Set()};
const euro = n => n.toLocaleString('de-DE',{style:'currency',currency:'EUR'});
const labIcons = {
  PASS:'<circle cx="12" cy="12" r="9"/><path d="m8 12.500 3 3L16.500 9"/>',
  FAIL:'<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6M15 9l-6 6"/>',
  going:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  warning:'<path d="M12 4 2.800 19.500h18.400Z"/><path d="M12 10v4.500M12 17v.010"/>',
  shut:'<path d="m7 7 10 10M17 7 7 17"/>',
  none:'<circle cx="12" cy="12" r="9"/><path d="M8 12h8"/>',
  computer:'<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.500h.010M7 16.500h.010M11 7.500h6M11 16.500h6"/>'};
function labIcon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox','0 0 24 24');
  svg.setAttribute('aria-hidden','true');
  svg.innerHTML = labIcons[name];
  return svg;
}
const labWords = {PASS:'Passed',FAIL:'Failed',timeout:'No result in time','guest stopped':'anyOS stopped',
  'restart needed':'The computer has to restart first','QEMU did not start':'Did not start'};
const when = text => dayTime(Date.parse(text)/1000);
function money(data) {
  const card = make('section','panel money'), bar = make('div','bar'), fill = make('i');
  const month = new Date(data.month+'-15').toLocaleDateString('en-GB',{month:'long',year:'numeric'});
  fill.style.width = (data.limit ? Math.min(100,100*data.spent/data.limit) : 0)+'%';
  bar.append(fill);
  bar.role = 'img';
  bar.ariaLabel = euro(data.spent)+' of '+euro(data.limit);
  card.append(make('div','top',make('h2','',month),make('span','quiet','with VAT')),
    make('p','sum',make('b','',euro(data.spent)),' of '+euro(data.limit)),bar,
    make('p','quiet',!data.limit ? 'The limit is 0 €, so nothing can be used that costs money.' :
      data.most > data.spent + .005 ? 'At most '+euro(data.most)+', even if nobody ends anything early.' : 'No further costs are planned.'));
  return card;
}
function computerCard(c) {
  const card = make('article',c.over ? 'panel visit old' : 'panel visit'), top = make('div','top',labIcon('computer'),make('h2','',c.name));
  if (!c.over) {
    const end = act('plain','End now',() => {
      if (end.dataset.sure) answer(card,'lab/end',{name:c.name},labChanged);
      else { end.dataset.sure = 'yes'; end.textContent = 'Really end'; setTimeout(() => { delete end.dataset.sure; end.textContent = 'End now'; },4000); }
    });
    top.append(end);
  }
  const facts = make('div','facts'), fact = (name,value) => facts.append(make('div','',make('span','',name),value));
  // Without an end at the provider only a timer on the computer here ends it.
  const alone = c.provider_ends !== false;
  fact(c.over ? 'Ended' : alone ? 'Ends by itself' : 'Will be ended',when(c.until));
  fact('Cost so far',euro(c.spent));
  if (!c.over) { fact('At most',euro(c.most)); fact('Per hour',euro(c.hour)); }
  const why = make('p','why');
  why.role = 'status';
  card.append(top,facts);
  const note = c.over ? '' : c.blocked ? 'This computer is over your limit. The lab does not use it, please end it.' :
    c.waiting ? 'Ordered. The provider is still preparing it.' :
    alone ? '' : 'The provider has no date for the end. The computer at home has to be on to end it, or you end it here.';
  if (note) card.append(make('p','note',note));
  card.append(why);
  return card;
}
function runCard(run) {
  const card = make('details','panel run'), good = run.tests.filter(t => t.result === 'PASS').length, all = run.tests.length;
  const going = run.state === 'going', done = run.tests.filter(t => t.result).length;
  const icon = going ? 'going' : good === all && all && !run.trouble ? 'PASS' : done ? 'FAIL' : 'none';
  const text = going ? 'Running, '+done+' of '+all+' done' : run.state === 'broken off' ? 'Broken off' : good+' of '+all+' passed';
  card.open = going || lab.open.has(run.id);
  card.ontoggle = () => card.open ? lab.open.add(run.id) : lab.open.delete(run.id);
  card.append(make('summary','',labIcon(icon),make('span','name',make('b','',run.title),
    make('span','quiet',[text,run.on || 'Virtual machine here',when(run.begin)].join(' · ')))));
  const list = make('ul','tests');
  let next = going;
  for (const [i,t] of run.tests.entries()) {
    const now = next && !t.result;
    if (now) next = false;
    const line = make('li','',labIcon(t.result ? t.result === 'PASS' ? 'PASS' : 'FAIL' : now ? 'going' : 'none'),make('span','name',make('b','',t.name),
      make('span','quiet',(t.result ? labWords[t.result] || t.result : now ? 'Running' : going ? 'Waiting' : 'Not tried')+(t.seconds ? ' · '+t.seconds+' s' : '')+
        (t.end === 'ended hard' ? ' · had to be ended hard' : ''))));
    if (t.picture) {
      const src = 'lab/picture/'+run.id+'/'+i, show = act('shot','',() => photo.plain(src,run.title,t.name)), img = make('img');
      Object.assign(img,{src,alt:'Picture of '+t.name,loading:'lazy'});
      show.append(img);
      line.append(show);
    }
    list.append(line);
  }
  card.append(list);
  if (run.trouble) card.append(make('p','quiet trouble',run.trouble));
  if (run.commit) card.append(make('p','quiet','anyOS '+run.commit.slice(0,10)));
  return card;
}
function labChanged() { lab.key = ''; pollLab(); }
function drawLab(data) {
  const guide = [], rented = data.computers.filter(c => !c.over), old = data.computers.filter(c => c.over);
  if (data.warnings?.length) {
    const box = make('section','panel warnings',labIcon('warning'),make('ul','',...data.warnings.map(text => make('li','',text))));
    box.role = 'alert';
    guide.push(box);
  }
  if (data.question) guide.push(make('section','panel ask-lab',make('p','','The lab waits for an answer from you.'),
    act('plain yes','Show the question',() => { history.replaceState(null,'','#agents'); openView('chat'); })));
  if (data.guide) {
    const box = make('details','panel guide'), body = make('div','text',markdown(data.guide));
    box.open = !data.computers.length || lab.open.has('guide');
    box.ontoggle = () => box.open ? lab.open.add('guide') : lab.open.delete('guide');
    const shut = act('shut','',async event => {
      event.preventDefault();
      shut.disabled = true;
      try { await send('lab/close',{guide:data.guide}); box.remove(); }
      catch (error) { shut.disabled = false; body.prepend(make('p','',error.message)); box.open = true; }
      labChanged();
    });
    shut.ariaLabel = shut.title = 'Close until there is something new';
    shut.append(labIcon('shut'));
    box.append(make('summary','',make('b','','What you have to do'),shut),body);
    guide.push(box);
  }
  const part = (name,cards,none) => cards.length || none ? [make('h2','part',name),...(cards.length ? cards : [make('p','quiet none',none)])] : [];
  $('#labbox').replaceChildren(...guide,money(data),
    ...part('Rented computers',rented.map(computerCard),'None at the moment.'),
    ...part('Tests',data.runs.slice(0,30).map(runCard),'Nothing tried yet.'),...part('Ended',old.map(computerCard)));
}
$('#labaccess form').onsubmit = event => {
  event.preventDefault();
  const card = $('#labaccess'), {user,password,month} = event.target;
  answer(card,'lab/access',{user:user.value,password:password.value,month:month.value},(_,__,result) => {
    event.target.reset();
    asks.wish = null;
    card.inert = false;
    card.querySelector('.why').textContent = result.text || 'Saved';
    labChanged();
  });
};
async function pollLab() {
  if (document.hidden || view !== 'lab') return;
  clearTimeout(lab.timer);
  let ok = false, delay = 4000;
  const say = $('#labnote');
  try {
    const response = await fetch('api/lab',{cache:'no-store',signal:AbortSignal.timeout(9000)});
    if (!response.ok) throw Error();
    const data = await response.json();
    ok = true;
    asks.may = data.answers;
    say.hidden = data.running;
    $('#labbox').hidden = !data.running;
    const access = $('#labaccess');
    if (data.running && access.hidden) {
      access.hidden = false; access.open = !data.access;
      if (data.access) $('#labbox').after(access);  // set up already, so out of the way
    }
    else if (!data.running && !access.contains(document.activeElement)) access.hidden = true;
    if (!data.available) {
      say.textContent = 'The lab is only shown over Tailscale, because this address has no sign-in. ';
      if (data.link) { const a = make('a','','Open it there'); a.href = data.link.replace(/#.*/,'#lab'); say.append(a); }
      delay = 30000;
    } else if (!data.running) say.textContent = 'The tool of the lab does not answer at the moment. This page tries again by itself.';
    const {answers:_,...rest} = data, key = JSON.stringify(rest);
    if (data.running && key !== lab.key && !$('#labbox').querySelector('.reply,[data-sure],[inert]')) { lab.key = key; drawLab(data); }
  } catch { say.hidden = $('#labbox').childElementCount > 0; say.textContent = 'Host unavailable. Reconnecting automatically.'; }
  finally {
    if (view === 'lab') {
      $('#status').textContent = ok ? 'Connected' : 'Reconnecting';
      $('#status').dataset.ok = ok ? 'yes' : 'no';
      clearTimeout(lab.timer);
      lab.timer = setTimeout(pollLab,delay);
    }
  }
}
