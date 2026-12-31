'use strict';
// Three orders to the managers with one tap, and the reports that come back.
const tasks = {box:$('#tasks'), card:$('#tasks .sheet'), out:$('#report'), only:'status', state:null, key:'', timer:0};
const taskNames = {status:'Current status',stability:'Stability',wake:'Wake the agents'};
const partStates = {done:['Done','m5 12.500 4.500 4.500L19 7.500'],work:['In progress','M12 7v5l3 2M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17Z'],
                    stuck:['Stuck','M12 8v5M12 16.500v.1M12 3.500 2.500 20h19L12 3.500Z']};

function partRow(part) {
  const [label,path] = partStates[part.state];
  const icon = make('span','state');
  icon.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+path+'"/></svg>';  // only from the list above
  icon.title = label;
  const row = make('li','',icon,make('div','',make('b','',part.name),...(part.note ? [make('span','',part.note)] : [])));
  icon.append(make('span','sr',label));
  if (part.percent !== null) row.append(make('span','share',part.percent+' %'));
  return row;
}
function drawTasks() {
  if (!tasks.state) return;
  for (const button of tasks.box.querySelectorAll('[data-task]')) {
    const own = tasks.state[button.dataset.task];
    button.disabled = Boolean(own.since);
    button.ariaBusy = Boolean(own.since);
    button.querySelector('small').textContent = own.since ? shortName(own.to || 'The manager')+' is working on it, asked '+ago(own.since) : own.report ? 'Last report '+ago(own.report.at) : button.dataset.what;
  }
  const have = Object.keys(taskNames).filter(kind => tasks.state[kind].report);
  if (!have.includes(tasks.only)) tasks.only = have[0] || 'status';
  const report = tasks.state[tasks.only].report, key = JSON.stringify([tasks.only,have,report?.at]);
  if (key === tasks.key) return;
  tasks.key = key;
  tasks.out.hidden = !report;
  if (!report) return;
  const pick = make('div','kinds',...have.map(kind => {
    const button = act('','',() => { tasks.only = kind; drawTasks(); });
    button.textContent = taskNames[kind];
    button.ariaPressed = kind === tasks.only;
    return button;
  }));
  const head = make('div','sum');
  if (report.percent !== null) {
    const bar = make('div','bar',make('i'));
    bar.firstChild.style.width = report.percent+'%';
    head.append(make('b','',report.percent+' %'),bar);
  }
  tasks.out.replaceChildren(...(have.length > 1 ? [pick] : []),head,
    make('p','when','Report of '+dayTime(report.at)),
    ...(report.parts.length ? [make('ul','',...report.parts.map(partRow))] : []),make('div','text',markdown(report.text)));
}
async function pollTasks() {
  clearTimeout(tasks.timer);
  try {
    const response = await fetch('api/tasks',{cache:'no-store',signal:AbortSignal.timeout(8000)});
    const state = response.ok ? await response.json() : null;
    if (state?.available) {
      asks.may = state.answers;
      const done = tasks.state && Object.keys(taskNames).find(kind => (state.tasks[kind].report?.at || 0) > (tasks.state[kind].report?.at || 0));
      tasks.state = state.tasks;
      if (done) { tasks.only = done; if (tasks.box.open) tasks.card.querySelector('.why').textContent = ''; }
      $('#ask').hidden = false;
      drawTasks();
    }
  } catch {}
  if (tasks.box.open) tasks.timer = setTimeout(pollTasks,5000);
}
for (const button of tasks.box.querySelectorAll('[data-task]')) {
  button.onclick = () => answer(tasks.card,'task',{kind:button.dataset.task},(card,path,result) => {
    card.inert = false;
    card.querySelector('.why').textContent = shortName(result.text)+' has the order. The report appears here, usually within a few minutes.';
    pollTasks();
  });
}
$('#ask').onclick = () => {
  tasks.card.querySelector('.reply')?.remove();
  tasks.card.querySelector('.why').textContent = '';
  tasks.box.showModal();
  tasks.box.scrollTop = 0;
  pollTasks();
};
$('#tasksshut').onclick = () => tasks.box.close();
tasks.box.onclick = event => { if (event.target === tasks.box) tasks.box.close(); };
tasks.box.onclose = () => clearTimeout(tasks.timer);
pollTasks();
