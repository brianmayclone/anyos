'use strict';
// Orders for new releases. The session that prepares them gets each one typed.
const release = {box:$('#release'), card:$('#release .sheet'), form:$('#release form'), key:'', state:null};
const kindName = kind => kind === 'stable' ? 'Stable' : 'Testing';
const dayTime = time => new Date(time*1000).toLocaleString('en-GB',{weekday:'short',day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});

function drawReleases(state, may) {
  $('#order').hidden = !state || !may;
  if (!state) return;
  release.state = state;
  const next = [...state.orders].sort((a,b) => a.until-b.until)[0];
  $('#order .label').textContent = next ? kindName(next.kind)+' · '+ago(next.until) : 'New release';
  $('#order').ariaLabel = next ? kindName(next.kind)+' release ordered until '+dayTime(next.until) : 'Order a new release';
  $('#order').dataset.on = next ? 'yes' : 'no';
  const key = JSON.stringify(state);
  if (key === release.key || release.card.inert) return;
  release.key = key;
  $('#ordered').replaceChildren(...state.orders.map(order => {
    const what = [kindName(order.kind),order.focus].filter(Boolean).join(' · ');
    const card = make('div','placed',make('div','',make('b','',what),make('span','',(order.until*1000 < Date.now() ? 'Was due ' : 'Ready by ')+dayTime(order.until)),...(order.note ? [make('span','',order.note)] : [])),
      make('div','can',act('plain','Change time',() => moveTime(card,order)),
        act('plain','Withdraw',() => answer(release.card,'release/withdraw',{kind:order.kind},ordered))));
    return card;
  }));
  $('#focus small').textContent = 'The release cycle suggests '+state.focus+'.';
  chooseKind();
}
function moveTime(card, order) {
  if (card.querySelector('.move')) { card.querySelector('.move').remove(); return; }
  const field = make('input');
  // Not in the past, also if the old time is over.
  Object.assign(field,{type:'datetime-local',required:true,min:local(0),ariaLabel:'New time',value:asField(Math.max(order.until*1000,Date.now()+3600000))});
  const form = make('form','move reply',field,make('button','yes','Save'));
  form.onsubmit = event => {
    event.preventDefault();
    answer(release.card,'release/move',{kind:order.kind,until:new Date(field.value).getTime()/1000},ordered);
  };
  card.append(form);
  field.focus();
}
const asField = time => new Date(time-new Date(time).getTimezoneOffset()*60000).toISOString().slice(0,16);
function chooseKind() {
  const kind = release.form.kind.value, taken = release.state?.orders.some(o => o.kind === kind);
  $('#focus').hidden = kind !== 'stable';
  const button = release.form.querySelector('.go');
  button.disabled = Boolean(taken);
  button.textContent = taken ? kindName(kind)+' is already ordered' : 'Order '+kindName(kind)+' release';
}
// The full hour after the given number of hours, as the field wants it.
function local(hours) {
  const time = new Date(Date.now()+hours*3600000);
  if (hours) time.setMinutes(60,0,0);
  return asField(time.getTime());
}
function ordered(card, path) {
  card.inert = false;
  card.querySelector('.why').textContent = path === 'release' ? 'Ordered. The Master agent plans it and tells the others.' : path === 'release/move' ? 'Time changed. The Master agent plans again and tells the others.' : 'Withdrawn. The Master agent tells the others.';
  release.form.note.value = '';
  release.key = '';
  pollChat();
}
$('#order').onclick = () => {
  release.card.querySelector('.reply')?.remove();
  release.card.querySelector('.why').textContent = '';
  release.form.until.min = local(0);
  release.form.until.value = local(release.form.kind.value === 'stable' ? 6 : 3);
  release.form.focus.value = release.state.focus;
  release.box.showModal();
};
release.form.onchange = event => {
  if (event.target.name !== 'kind') return;
  release.form.until.value = local(release.form.kind.value === 'stable' ? 6 : 3);
  chooseKind();
};
release.form.onsubmit = event => {
  event.preventDefault();
  const {kind,until,focus,note} = release.form;
  answer(release.card,'release',{kind:kind.value,until:new Date(until.value).getTime()/1000,focus:focus.value,note:note.value},ordered);
};
$('#releaseshut').onclick = () => release.box.close();
release.box.onclick = event => { if (event.target === release.box) release.box.close(); };
