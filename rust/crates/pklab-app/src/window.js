(() => {
  window.typeTagList ??= types => types.map(type => typeTag(type)).join('');
  window.alert = text => window.ipc.postMessage(String(text));
  const quiet = document.createElement('style');
  quiet.textContent = 'body {-webkit-user-select: none; user-select: none; cursor: default;}';
  const place = () => (document.head || document.documentElement).append(quiet);
  document.head ? place() : addEventListener('DOMContentLoaded', place, {once: true});
  addEventListener('dragstart', event => {
    if (event.target instanceof Element && event.target.closest('a, img')) event.preventDefault();
  });
})();