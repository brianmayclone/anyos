'use strict';
// Second tab: what all sessions say, in one chat. Uses $ of the page.
const chat = {log:$('#log'), lines:$('#lines'), agents:new Map(), only:'', run:null, last:0, first:null,
              shown:[], stick:true, busy:false, timer:0, day:'', edge:null};

function make(tag, name, ...children) {
  const el = document.createElement(tag);
  if (name) el.className = name;
  el.append(...children);
  return el;
}
const shortName = name => name.replace(/^anyOS\s+/i,'') || name;
function face(agent) {
  const name = shortName(agent.name);
  const words = name.split(/[\s-]+/);
  const el = make('span','face',agentIcon(name) || (words.length > 1 ? words[0][0]+words[1][0] : name.slice(0,2)).toUpperCase());
  el.ariaHidden = 'true';
  if (agent.team) el.append(teamMark(agent.team));
  // Neighbours in the list get colors far apart.
  el.style.setProperty('--hue',[...chat.agents.values()].map(a => a.name+a.id).sort().indexOf(agent.name+agent.id)*137 % 360);
  return el;
}

// Markdown as elements, never as HTML: the texts are data.
function inline(text) {
  const out = document.createDocumentFragment();
  const rule = /(`+)(.+?)\1|\*\*(.+?)\*\*|\[([^\]]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>"')\]]*[^\s<>"')\].,;:!?])/g;
  let at = 0;
  for (const m of text.matchAll(rule)) {
    out.append(text.slice(at,m.index));
    at = m.index + m[0].length;
    if (m[2]) out.append(make('code','',m[2]));
    else if (m[3]) out.append(make('strong','',inline(m[3])));
    else {
      const url = m[5] || m[6], name = m[4] ? inline(m[4]) : url;
      if (/^https?:\/\//.test(url)) {
        const a = make('a','',name);
        a.href = url; a.target = '_blank'; a.rel = 'noopener noreferrer';
        out.append(a);
      } else out.append(name);
    }
  }
  out.append(text.slice(at));
  return out;
}
function markdown(text) {
  const out = document.createDocumentFragment(), lines = text.split('\n');
  const item = /^(\s*)([-*]|\d+[.)])\s+(.*)/;
  const special = line => /^\s*```|^#{1,6}\s|^\s*>|^\s*\||^\s*(---+|\*\*\*+)\s*$/.test(line) || item.test(line);
  const cells = line => line.trim().replace(/^\||\|$/g,'').split(/(?<!\\)\|/).map(c => c.trim());
  for (let i = 0; i < lines.length;) {
    const line = lines[i];
    let m;
    if (!line.trim()) i++;
    else if (/^\s*```/.test(line)) {
      const code = [];
      for (i++; i < lines.length && !/^\s*```/.test(lines[i]); i++) code.push(lines[i]);
      i++;
      out.append(make('pre','',make('code','',code.join('\n'))));
    } else if ((m = line.match(/^#{1,6}\s+(.*)/))) { out.append(make('h3','',inline(m[1]))); i++; }
    else if (/^\s*(---+|\*\*\*+)\s*$/.test(line)) { out.append(make('hr')); i++; }
    else if (/^\s*>/.test(line)) {
      const quote = [];
      for (; i < lines.length && /^\s*>/.test(lines[i]); i++) quote.push(lines[i].replace(/^\s*>\s?/,''));
      out.append(make('blockquote','',markdown(quote.join('\n'))));
    } else if (/^\s*\|/.test(line)) {
      const table = make('table');
      for (let head = true; i < lines.length && /^\s*\|/.test(lines[i]); i++) {
        if (/^[\s|:-]+$/.test(lines[i])) continue;
        table.append(make('tr','',...cells(lines[i]).map(c => make(head ? 'th' : 'td','',inline(c)))));
        head = false;
      }
      out.append(make('div','table',table));
    } else if ((m = line.match(item))) {
      const stack = [];
      for (; i < lines.length; i++) {
        m = lines[i].match(item);
        if (!m) {
          if (lines[i].trim() && /^\s+/.test(lines[i])) stack.at(-1).el.lastChild.append(' ',inline(lines[i].trim()));
          else if (lines[i].trim() || !item.test(lines[i+1] || '')) break;
          continue;
        }
        const deep = m[1].length;
        while (stack.length > 1 && deep < stack.at(-1).deep) stack.pop();
        if (!stack.length || deep > stack.at(-1).deep + 1) {
          const list = make(/\d/.test(m[2]) ? 'ol' : 'ul');
          if (/\d/.test(m[2])) list.start = parseInt(m[2]);
          (stack.length ? stack.at(-1).el.lastChild : out).append(list);
          stack.push({deep,el:list});
        }
        stack.at(-1).el.append(make('li','',inline(m[3])));
      }
    } else {
      const p = make('p','',inline(line));
      for (i++; i < lines.length && lines[i].trim() && !special(lines[i]); i++) p.append(make('br'),inline(lines[i]));
      out.append(p);
    }
  }
  return out;
}

const clock = time => new Date(time*1000).toLocaleTimeString('en-GB',{hour:'2-digit',minute:'2-digit'});
const ago = time => Date.now()/1000-time < 43200 ? clock(time) : new Date(time*1000).toLocaleDateString('en-GB',{day:'numeric',month:'short'});
const dayOf = time => new Date(time*1000).toLocaleDateString('en-GB',{weekday:'long',day:'numeric',month:'long'});

// All messages of a page as elements. `edge` remembers what the next one can join.
function build(messages, edge) {
  const out = document.createDocumentFragment();
  for (const message of messages) {
    const agent = chat.agents.get(message.agent) || {id:message.agent,name:'?',team:message.team};
    const day = dayOf(message.time);
    if (day !== edge.day) { out.append(make('div','day',day)); edge.day = day; edge.talk = null; }
    if (!edge.talk || edge.agent !== message.agent || message.time - edge.time > 900) {
      edge.talk = make('article','talk',face(agent),make('div','who',make('b','',shortName(agent.name)),make('span','team',teamName(agent.team)),make('time','',clock(message.time))));
      edge.agent = message.agent;
      out.append(edge.talk);
    }
    edge.time = message.time;
    if (message.picture) {
      let shots = edge.talk.lastElementChild;
      if (!shots.classList.contains('shots')) edge.talk.append(shots = make('div','shots'));
      const img = make('img');
      img.loading = 'lazy'; img.decoding = 'async';
      img.src = 'chat/picture/'+message.picture+'/small';
      img.alt = message.title || 'Picture';
      const button = make('button','',img);
      button.type = 'button';
      button.style.setProperty('--shape',message.width+'/'+message.height);
      button.onclick = () => photo.show(message);
      shots.append(button);
    } else edge.talk.append(make('div','say',markdown(message.text)));
  }
  return out;
}
function shorten() {
  for (const say of chat.lines.querySelectorAll('.say:not([data-seen])')) {
    say.dataset.seen = '';
    if (say.scrollHeight <= 480) continue;
    say.classList.add('long');
    const more = make('button','more','Show more');
    more.onclick = () => { say.classList.remove('long'); more.remove(); };
    say.append(more);
  }
}
function toEnd() { chat.log.scrollTop = chat.log.scrollHeight; }

function drawAgents() {
  const row = $('#agents');
  const key = JSON.stringify([chat.only,...[...chat.agents.values()].map(a => [a.id,a.team,a.name,a.working,a.last])]);
  if (row.dataset.key === key) return;
  row.dataset.key = key;
  const focus = document.activeElement?.dataset?.agent;
  const chip = (id, ...content) => {
    const button = make('button','',...content);
    button.type = 'button';
    button.dataset.agent = id;
    button.ariaPressed = String(chat.only === id);
    button.onclick = () => { chat.only = chat.only === id ? '' : id; restartChat(); drawAgents(); };
    return button;
  };
  // Helpers that a thread started for a moment have no name of their own.
  const listed = [...chat.agents.values()].filter(a => a.name !== 'Codex' || a.id === chat.only);
  const left = row.scrollLeft;
  row.replaceChildren(chip('all',make('span','label',make('span','title','All agents'))),...listed.map(agent => {
    const symbol = face(agent);
    if (agent.working) symbol.classList.add('on');
    const el = chip(agent.id,symbol,make('span','label',make('span','title',shortName(agent.name)),make('span','said',agent.said)),make('time','',ago(agent.last)));
    el.title = agent.name+' · '+teamName(agent.team)+(agent.working ? ' · working' : ' · idle since '+clock(agent.last));
    return el;
  }));
  row.firstChild.ariaPressed = String(!chat.only);
  row.firstChild.onclick = () => { if (chat.only) { chat.only = ''; restartChat(); drawAgents(); } };
  row.scrollLeft = left;
  if (focus) row.querySelector(`[data-agent="${focus}"]`)?.focus();
}

// One ring stands for all accounts: its number is their average, and each account
// adds an arc of its own colour. The popover tells them apart.
const usageTeams = Object.keys(teamMarks).map(team => [team,teamName(team)]);
const usedPercent = new Intl.NumberFormat('de-DE',{maximumFractionDigits:2});
function resetTime(limit) {
  if (!limit.resets) return 'Reset unbekannt';
  return 'Reset '+new Date(limit.resets*1000).toLocaleString('de-DE',{
    day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
}

function quota(team, name, limit) {
  const bar = make('i');
  bar.style.width = limit.used+'%';
  bar.dataset.team = team;
  const scope = limit.scope || (limit.kind === 'week' ? '' : 'Sitzung');
  return make('section','quota',make('h3','',teamMark(team),name+(scope ? ' · '+scope : '')),
    make('strong','',usedPercent.format(limit.used)+' %'),make('div','bar',bar),
    make('small','',resetTime(limit)));
}

function strategy(plan, gap) {
  const current = gap == null ? -1 : gap > 20 ? 0 : gap >= 10 ? 1 : gap < -10 ? 3 : 2;
  const steps = make('ol','stages');
  plan.steps.forEach((step,i) => {
    const title = make('b','',step.when);
    const row = make('li','',title,make('p','',step.do));
    if (i === current) {
      row.setAttribute('aria-current','step');
      title.append(make('span','','Aktuell'));
    }
    steps.append(row);
  });
  const groups = make('div','assignments');
  for (const [team,name] of [...usageTeams,['paused','Pausiert']]) {
    const areas = plan.areas.filter(a => a.team === team);
    if (!areas.length) continue;
    const heading = team === 'paused' ? make('h3','',name) : make('h3','',teamMark(team),name);
    groups.append(make('section','',heading,...areas.map(a =>
      make('p','',a.area,make('small','',a.note)))));
  }
  const content = [make('h3','','Was wir gerade tun'),make('p','now',plan.now),
    make('h3','','So verteilen wir die Arbeit'),make('p','goal',plan.goal),steps];
  if (groups.childElementCount) content.push(make('h3','','Aufgaben nach Team'),groups);
  return content;
}

let lastUsage;
function drawUsage(usage) {
  const button = $('#usage'), box = $('#limits');
  const key = JSON.stringify(usage);
  if (key === lastUsage) return;
  lastUsage = key;
  const weeks = {}, cards = [], extra = [], labels = [], times = [], shares = [];
  for (const [team,name] of usageTeams) {
    const data = team === 'claude' ? usage : usage?.[team];
    const limits = data?.limits || [];
    if (!limits.length) continue;
    const week = limits.find(l => l.kind === 'week' && !l.scope);
    if (week) weeks[team] = week.used;
    const shown = week || limits[0];
    shares.push([team,shown.used]);
    labels.push(name+' '+usedPercent.format(shown.used)+' %');
    times.push(name+' '+clock(data.at));
    cards.push(quota(team,name,shown));
    for (const l of limits) {
      if (l === shown) continue;
      const title = l.kind === 'week' ? 'Woche' : 'Sitzung';
      extra.push(make('p','',name+' · '+title+(l.scope ? ' · '+l.scope : ''),
        make('b','',usedPercent.format(l.used)+' %'),make('small','',resetTime(l))));
    }
  }
  button.hidden = !cards.length;
  if (button.hidden) { if (box.matches(':popover-open')) box.hidePopover(); return; }
  const total = shares.reduce((sum,[,used]) => sum+used,0)/shares.length;
  let from = 0;
  for (const arc of button.querySelectorAll('.used')) {
    const share = (shares.find(([team]) => team === arc.dataset.team)?.[1] || 0)/shares.length;
    arc.style.display = share ? '' : 'none';
    arc.style.strokeDasharray = share+' 100';
    arc.style.strokeDashoffset = -from;
    from += share;
  }
  button.querySelector('b').textContent = Math.round(total);
  button.title = button.ariaLabel = 'Verbrauch und Strategie öffnen. Zusammen '+usedPercent.format(total)+' %: '+labels.join(', ');
  box.lang = 'de';
  box.setAttribute('role','dialog');
  box.setAttribute('aria-labelledby','balance-title');
  const title = make('h2','','Wochenverbrauch und Strategie');
  title.id = 'balance-title';
  const close = make('button','','×');
  close.type = 'button';
  close.ariaLabel = 'Schließen';
  close.onclick = () => box.hidePopover();
  // Exactly ten points ahead for Codex is still balanced. Reverse above ten.
  const gap = weeks.claude == null || weeks.codex == null ? null :
    Math.round((weeks.claude-weeks.codex)*100)/100;
  const lead = gap === null ? 'Wochenvergleich nicht verfügbar' : gap === 0 ? 'Claude und Codex liegen gleichauf' :
    (gap > 0 ? 'Claude' : 'Codex')+' liegt '+usedPercent.format(Math.abs(gap))+
    (Math.abs(gap) === 1 ? ' Punkt' : ' Punkte')+' vor '+(gap > 0 ? 'Codex' : 'Claude');
  const details = make('details','',make('summary','','Weitere Limits'),...extra);
  details.open = !!box.querySelector('details[open]');
  box.replaceChildren(make('div','balance-head',title,close),
    make('p','together','Zusammen ',make('b','',usedPercent.format(total)+' %'),' von '+(cards.length === 1 ? 'einem Konto' : cards.length+' Konten')),
    make('div','quotas',...cards),make('p','lead',lead),
    ...(usage.balance ? strategy(usage.balance,gap) : []),
    ...(extra.length ? [details] : []),make('small','asof','Stand · '+times.join(' · ')));
}

async function ask(query) {
  const only = chat.only;
  const response = await fetch('api/chat?'+new URLSearchParams({...query,...(only && {agent:only})}),
                               {cache:'no-store',signal:AbortSignal.timeout(8000)});
  if (!response.ok) throw Error();
  const data = await response.json();
  return only === chat.only ? data : null;  // another choice meanwhile
}
function restartChat() {
  Object.assign(chat,{run:null,last:0,first:null,shown:[],stick:true,edge:{}});
  chat.lines.replaceChildren();
  $('#older').hidden = $('#newest').hidden = true;
  clearTimeout(chat.timer);
  pollChat();
}
function note(...content) {
  const el = $('#chatnote');
  el.hidden = !content.length;
  if (content.length) el.replaceChildren(...content);
}
async function pollChat() {
  if (document.hidden || view !== 'chat') return;
  clearTimeout(chat.timer);
  let ok = false, delay = 2000;
  try {
    const data = await ask(chat.run ? {after:chat.last} : {});
    if (!data || view !== 'chat') return;
    ok = true;
    if (!data.available) {
      note('The chat is only shown over Tailscale, because this address has no sign-in. ');
      if (data.link) {
        const a = make('a','','Open it there');
        a.href = data.link;
        $('#chatnote').append(a);
      }
      delay = 30000;
      return;
    }
    if (chat.run && chat.run !== data.run) { restartChat(); return; }
    drawUsage(data.usage);
    chat.agents = new Map(data.agents.map(a => [a.id,a]));
    drawAgents();
    drawAsks(data.questions || [],data.answers);
    drawReleases(data.releases,data.answers);
    if (!chat.run && data.ready) {
      chat.run = data.run;
      chat.first = data.messages[0]?.n ?? null;
      $('#older').hidden = !data.more;
    }
    chat.last = data.latest;
    if (data.messages.length) {
      chat.shown.push(...data.messages);
      chat.lines.append(build(data.messages,chat.edge));
      shorten();
      if (chat.stick) toEnd(); else $('#newest').hidden = false;
    }
    note(...(chat.shown.length ? [] : [data.ready ? 'Nothing said yet.' : 'Reading what the agents said.']));
  } catch { if (!chat.shown.length) note('Host unavailable. Reconnecting automatically.'); }
  finally {
    if (view === 'chat') {
      $('#status').textContent = ok ? 'Connected' : 'Reconnecting';
      $('#status').dataset.ok = ok ? 'yes' : 'no';
      clearTimeout(chat.timer);
      chat.timer = setTimeout(pollChat,delay);
    }
  }
}
async function older() {
  if (chat.busy || $('#older').hidden || !chat.first) return;
  chat.busy = true;
  try {
    const data = await ask({before:chat.first});
    if (!data || data.run !== chat.run) return;
    const from = chat.log.scrollHeight - chat.log.scrollTop;
    chat.first = data.messages[0]?.n ?? chat.first;
    chat.shown.unshift(...data.messages);
    const edge = {}, part = build(data.messages,edge);
    const next = chat.lines.firstElementChild;
    if (next?.classList.contains('day') && next.textContent === edge.day) next.remove();
    chat.lines.prepend(part);
    shorten();
    $('#older').hidden = !data.more;
    chat.log.scrollTop = chat.log.scrollHeight - from;
  } catch { /* The button stays, so it can be tried again. */ }
  finally { chat.busy = false; }
}
chat.log.onscroll = () => {
  chat.stick = chat.log.scrollHeight - chat.log.scrollTop - chat.log.clientHeight < 80;
  if (chat.stick) $('#newest').hidden = true;
  if (chat.log.scrollTop < 300) older();
};
new ResizeObserver(() => { if (chat.stick) toEnd(); }).observe(chat.log);
$('#older').onclick = older;
$('#newest').onclick = () => { chat.stick = true; $('#newest').hidden = true; toEnd(); };

const photo = {
  box:$('#photo'), img:$('#photo img'), now:null,
  show(message) {
    this.now = message;
    this.img.className = '';
    this.img.src = 'chat/picture/'+message.picture;
    this.img.alt = message.title || 'Picture';
    const agent = chat.agents.get(message.agent);
    $('#photo h2').textContent = message.title || 'Picture';
    $('#photo .meta').textContent = [agent && shortName(agent.name),clock(message.time)].filter(Boolean).join(' · ');
    if (!this.box.open) this.box.showModal();
    const all = this.all(), at = all.indexOf(message);
    $('#before').disabled = at <= 0;
    $('#after').disabled = at < 0 || at >= all.length-1;
  },
  // A picture that belongs to no message
  plain(src, title, text) {
    this.now = null;
    this.img.className = '';
    this.img.src = src;
    this.img.alt = title;
    $('#photo h2').textContent = title;
    $('#photo .meta').textContent = text;
    $('#before').disabled = $('#after').disabled = true;
    this.box.showModal();
  },
  all() { return chat.shown.filter(m => m.picture); },
  step(n) { if (!this.now) return; const all = this.all(), next = all[all.indexOf(this.now)+n]; if (next) this.show(next); }
};
photo.img.onclick = () => photo.img.classList.toggle('full');
$('#before').onclick = () => photo.step(-1);
$('#after').onclick = () => photo.step(1);
$('#shut').onclick = () => photo.box.close();
photo.box.onclose = () => photo.img.removeAttribute('src');
photo.box.onclick = e => { if (e.target === photo.box || e.target.id === 'canvas') photo.box.close(); };
photo.box.onkeydown = e => {
  if (e.key === 'ArrowLeft') photo.step(-1);
  if (e.key === 'ArrowRight') photo.step(1);
};

document.addEventListener('visibilitychange',() => { if (!document.hidden) { pollChat(); pollRemote(); pollLab(); } });
const views = {machines:['','Virtual machines'], chat:['#agents','Agents'], remote:['#remote','Remote assistance'], lab:['#lab','Hardware Lab']};
const viewHere = () => Object.keys(views).find(name => views[name][0] === location.hash) || 'machines';
function openView(name) {
  view = name;
  document.body.dataset.view = name;
  for (const tab of document.querySelectorAll('.tabs button')) tab.ariaSelected = String(tab.dataset.view === name);
  document.title = views[name][1]+' · anyOS';
  clearTimeout(chat.timer);
  if (name === 'chat') { if (chat.edge) { pollChat(); if (chat.stick) toEnd(); } else restartChat(); }
  else if (name === 'remote') pollRemote();
  else if (name === 'lab') pollLab();
  else poll();
}
for (const tab of document.querySelectorAll('.tabs button')) tab.onclick = () => {
  history.replaceState(null,'',views[tab.dataset.view][0] || location.pathname);
  openView(tab.dataset.view);
};
window.onhashchange = () => openView(viewHere());
openView(viewHere());
