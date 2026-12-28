'use strict';
// Third tab: visits of Remote Driver Assistance. Some of the texts come from the
// computers of others, so everything is set as text and never as HTML.
const remote = {key:'', timer:0, signed:null};
const visitEvents = {waiting:'Ticket is ready', paired:'The number is right, the computer is known', wrong:'A wrong number was entered',
  connected:'Computer connected', tries:'A driver is tried', restarts:'Computer restarts', broken:'Connection rejected', over:'Ended'};
const visitEnds = {'ended here':'Ended by you','ended there':'Ended by the tester',time:'The time is over',size:'The amount of data is used up',guesses:'Too many wrong numbers'};
const visitIcons = {
  wait:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>', on:'<circle cx="12" cy="12" r="9"/><path d="m8 12.500 3 3L16.500 9"/>',
  away:'<path d="M4 4l16 16M8.500 15.500a5 5 0 0 1 5-1.400M5 12a10 10 0 0 1 4-2.400M14 9a10 10 0 0 1 5 3M12 19v.010"/>',
  over:'<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6M15 9l-6 6"/>'};
function visitIcon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox','0 0 24 24');
  svg.innerHTML = visitIcons[name];
  return svg;
}
// Whether the session may try drivers there. Older versions of anyOS cannot.
function visitDrivers(visit,card) {
  const box = make('div','drivers'), set = allowed => answer(card,'remote/drivers',{id:visit.id,allowed},changed);
  if (visit.drivers) {
    box.append(make('p','','Drivers may be tried on this computer.'),
      make('p','quiet','If you take this back, no new ones start. Those that are loaded stay until the computer restarts or the visit ends.'),
      act('plain','Take back',() => set(false)));
    return box;
  }
  const ask = act('plain','Allow drivers',() => {
    const devices = (visit.work?.items || []).filter(d => d.state === 'open');
    const list = make('ul','',...devices.slice(0,20).map(d => make('li','',d.about || d.device)));
    if (devices.length > 20) list.append(make('li','',(devices.length-20)+' more'));
    // Keeps the card as it is while this is open.
    box.dataset.sure = 'yes';
    box.replaceChildren(make('p','','Claude writes drivers and tries them on this computer until you take it back or the visit ends. '+
      'The computer can crash and restart, and files on it can be damaged.'),
      make('p','quiet',devices.length ? 'For these devices:' : 'The devices are not known yet. It holds for all that still need a driver.'),list,
      make('div','row',act('plain','Cancel',() => { delete box.dataset.sure; box.replaceChildren(ask); }),act('plain yes','Allow',() => { delete box.dataset.sure; set(true); })));
  });
  box.append(ask);
  return box;
}
function visitCard(visit) {
  const [icon,state] = visit.over ? ['over',visitEnds[visit.over] || 'Ended'] : visit.connected ? ['on','Connected'] :
    visit.paired ? ['away','Not connected at the moment'] : ['wait','Waiting for the number'];
  const card = make('article',visit.over ? 'panel visit old' : 'panel visit');
  const top = make('div','top',visitIcon(icon),make('h2','',state));
  const why = make('p','why');
  why.role = 'status';
  if (visit.ticket && visit.paired) top.append(act('plain','Conversation',() => conversation(visit.ticket)));
  if (!visit.over) {
    const end = act('plain','End',() => {
      if (end.dataset.sure) answer(card,'remote/end',{id:visit.id},changed);
      else { end.dataset.sure = 'yes'; end.textContent = 'Really end'; setTimeout(() => { delete end.dataset.sure; end.textContent = 'End'; },4000); }
    });
    top.append(end);
  }
  card.append(top,visit.ticket ? make('p','number',visit.ticket) : act('plain show','Enter PIN to see the number',() => {
    asks.wish = {path:'',body:null,done:null}; pin(card); }),make('p','quiet',visit.note || 'No note'));
  const facts = make('div','facts'), fact = (name,value) => facts.append(make('div','',make('span','',name),value));
  fact(visit.over ? 'Created' : 'Valid until',dayTime((visit.over ? visit.made : visit.until)/1000));
  if (visit.version) fact('anyOS',visit.version);
  if (visit.devices) fact('Devices without a driver',visit.devices.free+' of '+visit.devices.all);
  if (visit.wrong) fact('Wrong numbers',visit.wrong+' of 5');
  if (visit.used > 1e5) fact('Transferred',(visit.used/1048576).toFixed(1)+' MB');
  if (visit.crashed) fact('Crashed with',visit.crashed);
  card.append(facts);
  if (!visit.over && visit.tries) card.append(visitDrivers(visit,card));
  if (visit.trouble) card.append(make('p','quiet',visit.trouble));
  if (visit.events?.length) card.append(make('ol','',...visit.events.slice(-6).reverse().map(([at,what]) =>
    make('li','',make('time','',clock(at/1000)),visitEvents[what] || what))));
  card.append(why);
  return card;
}
// The session of a visit is one of the agents, under the number of its ticket.
async function conversation(ticket) {
  history.replaceState(null,'','#agents');
  openView('chat');
  for (let i = 0; i < 20 && view === 'chat'; i++) {
    const agent = [...chat.agents.values()].find(a => a.name.endsWith(ticket));
    if (agent) { chat.only = agent.id; restartChat(); drawAgents(); return; }
    await new Promise(done => setTimeout(done,250));
  }
}
function changed(card) {
  card.inert = false;
  card.querySelector('.why').textContent = '';
  if (card.id === 'newticket') card.querySelector('form').reset();
  remote.key = '';
  pollRemote();
}
async function pollRemote() {
  if (document.hidden || view !== 'remote') return;
  clearTimeout(remote.timer);
  let ok = false, delay = 1500;
  const say = $('#desknote');
  try {
    const response = await fetch('api/remote',{cache:'no-store',signal:AbortSignal.timeout(8000)});
    if (!response.ok) throw Error();
    const data = await response.json();
    ok = true;
    asks.may = data.answers;
    $('#desk').hidden = !data.running;
    $('#desklocal').hidden = !data.local;
    say.hidden = data.running;
    if (!data.available) {
      say.textContent = 'Visits are only shown over Tailscale, because this address has no sign-in. ';
      if (data.link) { const a = make('a','','Open it there'); a.href = data.link.replace(/#.*/,'#remote'); say.append(a); }
      delay = 30000;
    } else if (!data.running) say.textContent = 'The desk does not run on the computer at the moment. Tickets and visits appear here as soon as it does.';
    const open = data.visits?.filter(v => !v.over).length || 0;
    $('#visitcount').textContent = data.running && data.visits.length ? open+' open · '+data.visits.length+' total' : '';
    const key = JSON.stringify(data.visits);
    // What is being answered or confirmed stays as it is.
    if (key !== remote.key && !$('#visits').querySelector('.reply,[data-sure],[inert]')) {
      remote.key = key;
      $('#visits').replaceChildren(...(data.visits || []).map(visitCard));
      if (data.running && !data.visits.length) $('#visits').append(make('p','gap','No tickets yet.'));
    }
  } catch { say.hidden = $('#visits').childElementCount > 0; say.textContent = 'Host unavailable. Reconnecting automatically.'; }
  finally {
    if (view === 'remote') {
      $('#status').textContent = ok ? 'Connected' : 'Reconnecting';
      $('#status').dataset.ok = ok ? 'yes' : 'no';
      clearTimeout(remote.timer);
      remote.timer = setTimeout(pollRemote,delay);
    }
  }
}
$('#newticket form').onsubmit = event => {
  event.preventDefault();
  const {note,hours} = event.target;
  answer($('#newticket'),'remote/ticket',{note:note.value,hours:+hours.value},changed);
};
