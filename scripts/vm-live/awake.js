'use strict';
// Keeps the screen of a phone or tablet on, if its owner wants that.
// Browsers offer it only over HTTPS, and let go of it when the page is hidden.
(() => {
  const button = $('#awake');
  if (!navigator.wakeLock || !matchMedia('(pointer:coarse)').matches) return;
  let wanted = false, lock = null, asking = false;
  try { wanted = localStorage.getItem('awake') === 'yes'; } catch { /* no storage, then only until reload */ }
  const draw = () => {
    button.ariaPressed = String(wanted);
    button.title = button.ariaLabel = wanted ? 'The screen stays on' : 'Keep the screen on';
  };
  async function hold() {
    if (!wanted || lock || asking || document.hidden) return;
    asking = true;
    try {
      const got = await navigator.wakeLock.request('screen');
      if (!wanted) { got.release(); return; }
      lock = got;
      got.onrelease = () => { if (lock === got) lock = null; };
    } catch { /* Some phones refuse at first or with a low battery. The next touch tries again. */ }
    finally { asking = false; }
  }
  button.onclick = () => {
    wanted = !wanted;
    try { localStorage.setItem('awake',wanted ? 'yes' : 'no'); } catch { /* see above */ }
    if (!wanted) { lock?.release(); lock = null; }
    draw();
    hold();
  };
  document.addEventListener('visibilitychange',hold);
  document.addEventListener('pointerup',hold);
  button.hidden = false;
  draw();
  hold();
})();
