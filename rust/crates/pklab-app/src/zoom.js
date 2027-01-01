(() => {
  const min = 0.5;
  const max = 2;
  let stored;
  try {
    stored = Number(localStorage.getItem('pklab.zoom'));
  } catch {
    stored = NaN;
  }
  let scale = Number.isFinite(stored) && stored >= min && stored <= max ? stored : 1;
  const send = () => window.ipc.postMessage(`pklab:zoom:${scale}`);
  const set = value => {
    scale = Math.max(min, Math.min(max, Math.round(value * 10) / 10));
    try {
      localStorage.setItem('pklab.zoom', String(scale));
    } catch {}
    send();
  };
  const mac = /^Mac/.test(navigator.platform);
  addEventListener('keydown', event => {
    if (!(mac ? event.metaKey : event.ctrlKey)) return;
    if (event.key === '+' || event.code === 'Equal' || event.code === 'NumpadAdd') {
      event.preventDefault();
      set(scale + 0.1);
    } else if (event.key === '-' || event.code === 'Minus' || event.code === 'NumpadSubtract') {
      event.preventDefault();
      set(scale - 0.1);
    } else if (event.code === 'Digit0' || event.code === 'Numpad0') {
      event.preventDefault();
      set(1);
    }
  });
  addEventListener('wheel', event => {
    if (!event.ctrlKey && !(mac && event.metaKey)) return;
    event.preventDefault();
    set(scale + (event.deltaY < 0 ? 0.1 : -0.1));
  }, {passive: false});
  send();
})();
