'use strict';
// Open questions of the agents above the chat, with buttons to answer them.
const asks = {box:$('#asks'), key:'', open:null, wish:null, may:null};

async function send(path, body) {
  const response = await fetch('api/'+path,{method:'POST',headers:{'Content-Type':'application/json'},
                               body:JSON.stringify(body),signal:AbortSignal.timeout(path.startsWith('lab/') ? 70000 : path === 'note' || path === 'task' ? 40000 : 15000)});
  const result = response.status === 409 || response.ok ? await response.json() : null;
  if (!result?.ok) throw Error(result?.why || 'That did not work. Please try again.');
  return result;
}
const act = (name, text, run) => {
  const button = make('button',name,text);
  button.type = 'button';
  button.onclick = run;
  return button;
};

// `body` waits for the PIN if this browser is not signed in.
async function answer(card, path, body, done = answered) {
  const say = card.querySelector('.why');
  if (!asks.may?.signed) { asks.wish = {path,body,done}; pin(card); return; }
  card.inert = true;
  say.textContent = path === 'dismiss' ? '' : path === 'lab/access' ? 'Checking with Hetzner' : 'Sending';
  try {
    const result = await send(path,body);
    done(card,path,result);
  } catch (error) {
    if (/PIN/.test(error.message)) { asks.may.signed = false; asks.wish = {path,body,done}; pin(card); }
    card.inert = false;
    say.textContent = error.message;
  }
}
function answered(card, path) {
  card.classList.add('done');
  card.replaceChildren(make('p','sent',path === 'answer' ? 'Answer sent' : 'Removed from this list'));
  setTimeout(() => { card.remove(); asks.key = ''; pollChat(); },1200);
}
function pin(card) {
  const fresh = !asks.may?.chosen, field = make('input'), again = make('input');
  for (const el of [field,again]) {
    Object.assign(el,{type:'password',inputMode:'numeric',maxLength:12,autocomplete:fresh ? 'new-password' : 'current-password',required:true});
  }
  field.ariaLabel = field.placeholder = fresh ? 'New PIN, 4 to 12 digits' : 'PIN';
  again.ariaLabel = again.placeholder = 'Repeat it';
  const form = make('form','reply',field,...(fresh ? [again] : []),make('button','yes',fresh ? 'Set PIN' : 'Continue'));
  const why = card.querySelector('.why');
  why.textContent = fresh ? 'Choose a PIN. Only you should know it: it keeps the agents from answering for you.' : 'Enter your PIN. This device then stays signed in for 30 days.';
  form.onsubmit = async event => {
    event.preventDefault();
    if (fresh && field.value !== again.value) { why.textContent = 'The two PINs differ.'; return; }
    try {
      await send('sign-in',{pin:field.value});
      asks.may = {chosen:true,signed:true};
      const {path,body,done} = asks.wish;
      form.remove();
      if (path) answer(card,path,body,done);
      else { why.textContent = ''; remote.key = ''; pollRemote(); }
    } catch (error) { why.textContent = error.message; field.value = again.value = ''; field.focus(); }
  };
  card.querySelector('.reply')?.remove();
  card.append(form);
  asks.open = card.dataset.id || null;
  field.focus();
}
function write(card, id) {
  if (card.querySelector('.reply.own')) { card.querySelector('.reply').remove(); asks.open = null; return; }
  const field = make('textarea');
  Object.assign(field,{rows:2,maxLength:1000,placeholder:'Your answer',ariaLabel:'Your answer'});
  const form = make('form','reply own',field,make('button','yes','Send'));
  form.onsubmit = event => { event.preventDefault(); if (field.value.trim()) answer(card,'answer',{question:id,answer:'text',text:field.value}); };
  card.querySelector('.reply')?.remove();
  card.append(form);
  asks.open = id;
  field.focus();
}
function drawAsks(questions, may) {
  asks.may = may;
  const badge = $('#asked');
  badge.hidden = !questions.length;
  badge.textContent = questions.length;
  badge.ariaLabel = questions.length+' open questions';
  const key = JSON.stringify([questions.map(q => q.id),!!may]);
  // A card that is being answered stays as it is.
  if (key === asks.key || asks.box.querySelector('.done') || asks.open && questions.some(q => q.id === asks.open)) return;
  asks.key = key;
  asks.open = null;
  asks.box.hidden = !questions.length;
  asks.box.replaceChildren(...questions.map(q => {
    const agent = chat.agents.get(q.agent) || {id:q.agent,name:'?'};
    const card = make('article','ask');
    card.dataset.id = q.id;
    const all = act('context','Show conversation',() => { chat.only = agent.id; restartChat(); drawAgents(); });
    const close = act('gone','',() => answer(card,'dismiss',{question:q.id}));
    close.title = close.ariaLabel = 'Remove without an answer';
    close.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 7 10 10M7 17 17 7"/></svg>';
    card.append(face(agent),make('div','who',make('b','',shortName(agent.name)),make('time','',ago(q.time))),
      ...(may ? [close] : []),make('div','text',markdown(q.text)),
      ...(may ? [make('div','acts',act('yes','Yes',() => answer(card,'answer',{question:q.id,answer:'yes'})),
        act('','No',() => answer(card,'answer',{question:q.id,answer:'no'})),
        act('','Other answer',() => write(card,q.id)),all)] : []),make('p','why'));
    card.querySelector('.why').role = 'status';
    return card;
  }));
}
