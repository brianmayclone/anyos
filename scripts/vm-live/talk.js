'use strict';
// A note from the owner to the managers of the agents, typed or spoken.
// The browser turns speech into text, so the words can be corrected before they are sent.
const talk = {box:$('#talk-box'), card:$('#talk-box .sheet'), form:$('#talk-box form'), field:$('#talk-box textarea'),
              mic:$('#mic'), why:$('#talk-box .why'), to:null, ear:null, before:''};
const Ear = window.SpeechRecognition || window.webkitSpeechRecognition;
const draft = {read:() => { try { return localStorage.getItem('note') || ''; } catch { return ''; } },
               keep:text => { try { text ? localStorage.setItem('note',text) : localStorage.removeItem('note'); } catch {} }};

async function managers() {
  try {
    const response = await fetch('api/managers',{cache:'no-store',signal:AbortSignal.timeout(8000)});
    const state = response.ok ? await response.json() : null;
    if (!state?.available) return;
    asks.may = state.answers;
    talk.to = state.name;
    $('#say').hidden = false;
    $('#talk-to').textContent = 'To '+shortName(state.name)+(state.away ? ', because Master is away at the moment' : '');
  } catch {}
}
function grown() {
  talk.form.querySelector('.go').disabled = !talk.field.value.trim();
  draft.keep(talk.field.value);
}
function listening(on) {
  talk.mic.ariaPressed = on;
  talk.mic.querySelector('span').textContent = on ? 'Stop' : 'Speak';
}
function quiet() {
  const ear = talk.ear;
  talk.ear = null;
  if (ear) { ear.onresult = ear.onend = ear.onerror = null; ear.stop(); }
  listening(false);
}
function listen() {
  if (talk.ear) { talk.ear.stop(); return; }  // the last words still arrive
  const ear = talk.ear = new Ear();
  // The page is in English, its owner speaks the language of the device.
  Object.assign(ear,{lang:navigator.language || 'de-DE',continuous:true,interimResults:true});
  const start = talk.field.value.trimEnd();
  ear.onresult = event => {
    const heard = [...event.results].map(result => result[0].transcript.trim()).filter(Boolean).join(' ');
    talk.field.value = [start,heard].filter(Boolean).join(' ').slice(0,talk.field.maxLength);
    talk.field.scrollTop = talk.field.scrollHeight;
    grown();
  };
  ear.onerror = event => {
    const reason = {'not-allowed':'The browser may not use the microphone. Allow it in the settings of this page, or use the microphone key of your keyboard.',
      'service-not-allowed':'This browser does not offer dictation here. Use the microphone key of your keyboard.',
      'audio-capture':'No microphone was found.','no-speech':'Nothing was heard. Tap Speak to try again.',
      network:'The dictation of this browser cannot be reached. Use the microphone key of your keyboard.'}[event.error];
    if (reason) talk.why.textContent = reason;
  };
  ear.onend = () => { talk.ear = null; listening(false); };
  talk.why.textContent = '';
  listening(true);
  try { ear.start(); } catch { quiet(); }
}
function told(card, path, result) {
  card.inert = false;
  talk.field.value = '';
  grown();
  talk.why.textContent = 'Sent to '+shortName(result.text)+'. The answer appears under Agents.';
}

$('#say').onclick = () => {
  talk.card.querySelector('.reply')?.remove();
  talk.why.textContent = '';
  talk.field.value = draft.read();
  grown();
  managers();
  talk.box.showModal();
  if (matchMedia('(hover:hover)').matches) talk.field.focus();  // on a phone the keyboard would hide Speak
};
talk.field.oninput = grown;
talk.field.onkeydown = event => {
  if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); talk.form.requestSubmit(); }
};
talk.form.onsubmit = event => {
  event.preventDefault();
  quiet();
  if (talk.field.value.trim()) answer(talk.card,'note',{text:talk.field.value},told);
};
talk.mic.hidden = !Ear;
talk.mic.onclick = listen;
$('#talkshut').onclick = () => talk.box.close();
talk.box.onclick = event => { if (event.target === talk.box) talk.box.close(); };
talk.box.onclose = quiet;
managers();
