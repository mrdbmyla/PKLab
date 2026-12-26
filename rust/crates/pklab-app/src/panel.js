(() => {
  const TEXTS = {
    fr: {
      title: 'Touches et écrans', close: 'Fermer', states: 'État rapide', save: 'Créer (Maj + F1)', load: 'Charger (F1)',
      saved: 'État rapide créé.', failed: "L'action n'a pas abouti. Réessaie.", keys: 'Touches', button: 'Bouton', keyboard: 'Clavier', pad: 'Manette',
      hint: 'Clique sur une case, puis appuie sur la touche ou le bouton voulu. Les directions du stick sont capturables. Échap annule.',
      press: 'Appuie…', none: 'Aucune', noPad: 'Aucune manette détectée.', withPad: 'Manette détectée : ', stick: 'Le stick gauche déplace toujours le personnage.',
      resetKeys: 'Clavier par défaut', resetPad: 'Manette par défaut', screens: 'Écrans DS', layout: 'Disposition',
      layouts: ['Automatique', "L'un sur l'autre", 'Côte à côte'], size: 'Taille', sizes: ['Égales', 'Haut en grand', 'Bas en grand', 'Haut seul', 'Bas seul'],
      turn: 'Rotation', gap: 'Écart', noGap: 'Aucun', swap: 'Inverser les deux écrans', whole: 'Pixels nets (taille entière)', resetScreens: 'Écrans par défaut',
      top: 'Haut', bottom: 'Bas', noTouch: "L'écran tactile n'est pas affiché : tu ne pourras pas toucher le jeu.",
      left: 'Gauche', up: 'Haut', right: 'Droite', down: 'Bas', enter: 'Entrée', back: 'Retour arrière', space: 'Espace', shift: 'Maj', key: 'Touche ', cross: 'Croix ',
      shortcuts: 'Raccourcis', speedUp: 'Accélérer', speedDown: 'Ralentir', saveShortcut: 'Créer un état', loadShortcut: 'Charger un état', clear: 'Aucun',
      shortcutNote: 'F1 et Maj + F1 restent actifs. Un raccourci de manette remplace l’action de jeu associée à ce bouton.',
    },
    en: {
      title: 'Controls and screens', close: 'Close', states: 'Save state', save: 'Create (Shift + F1)', load: 'Load (F1)',
      saved: 'Save state created.', failed: 'That did not work. Try again.', keys: 'Controls', button: 'Button', keyboard: 'Keyboard', pad: 'Controller',
      hint: 'Click a box, then press the key or button you want. Stick directions can be assigned. Esc cancels.',
      press: 'Press…', none: 'None', noPad: 'No controller found.', withPad: 'Controller found: ', stick: 'The left stick always moves the character.',
      resetKeys: 'Default keyboard', resetPad: 'Default controller', screens: 'DS screens', layout: 'Layout',
      layouts: ['Automatic', 'Stacked', 'Side by side'], size: 'Size', sizes: ['Equal', 'Large top', 'Large bottom', 'Top only', 'Bottom only'],
      turn: 'Rotation', gap: 'Gap', noGap: 'None', swap: 'Swap the two screens', whole: 'Sharp pixels (whole sizes)', resetScreens: 'Default screens',
      top: 'Top', bottom: 'Bottom', noTouch: 'The touch screen is hidden: you will not be able to touch the game.',
      left: 'Left', up: 'Up', right: 'Right', down: 'Down', enter: 'Enter', back: 'Backspace', space: 'Space', shift: 'Shift', key: 'Key ', cross: 'D-pad ',
      shortcuts: 'Shortcuts', speedUp: 'Speed up', speedDown: 'Slow down', saveShortcut: 'Create a save state', loadShortcut: 'Load a save state', clear: 'None',
      shortcutNote: 'F1 and Shift + F1 remain active. A controller shortcut takes over that button from the game.',
    },
    es: {
      title: 'Controles y pantallas', close: 'Cerrar', states: 'Estado rápido', save: 'Crear (Mayús + F1)', load: 'Cargar (F1)',
      saved: 'Estado rápido creado.', failed: 'No ha funcionado. Inténtalo de nuevo.', keys: 'Controles', button: 'Botón', keyboard: 'Teclado', pad: 'Mando',
      hint: 'Haz clic en una casilla y pulsa la tecla o el botón que quieras. Se pueden asignar las direcciones del stick. Esc cancela.',
      press: 'Pulsa…', none: 'Ninguna', noPad: 'No se detecta ningún mando.', withPad: 'Mando detectado: ', stick: 'El stick izquierdo siempre mueve al personaje.',
      resetKeys: 'Teclado por defecto', resetPad: 'Mando por defecto', screens: 'Pantallas DS', layout: 'Disposición',
      layouts: ['Automática', 'Una sobre otra', 'Lado a lado'], size: 'Tamaño', sizes: ['Iguales', 'Superior grande', 'Inferior grande', 'Solo superior', 'Solo inferior'],
      turn: 'Rotación', gap: 'Separación', noGap: 'Ninguna', swap: 'Intercambiar las dos pantallas', whole: 'Píxeles nítidos (tamaño entero)', resetScreens: 'Pantallas por defecto',
      top: 'Superior', bottom: 'Inferior', noTouch: 'La pantalla táctil no se muestra: no podrás tocar el juego.',
      left: 'Izquierda', up: 'Arriba', right: 'Derecha', down: 'Abajo', enter: 'Intro', back: 'Retroceso', space: 'Espacio', shift: 'Mayús', key: 'Tecla ', cross: 'Cruceta ',
      shortcuts: 'Atajos', speedUp: 'Acelerar', speedDown: 'Reducir velocidad', saveShortcut: 'Crear un estado', loadShortcut: 'Cargar un estado', clear: 'Ninguno',
      shortcutNote: 'F1 y Mayús + F1 siguen activos. Un atajo de mando sustituye la acción de juego de ese botón.',
    },
  };
  const STYLE = `
    #gamePanel { position: fixed; inset: 0; z-index: 2600; background: rgba(0, 0, 0, .62); display: flex; align-items: center; justify-content: center; padding: 24px; }
    #gamePanel .tm-card { --c: var(--accent); width: min(880px, 100%); }
    #gamePanel .gp-body { padding: 4px 22px 20px; overflow: auto; min-height: 0; color: var(--text); font-size: 14px; }
    #gamePanel h3 { font-family: var(--cond); font-size: 17px; font-weight: 800; font-style: italic; text-transform: uppercase; letter-spacing: .03em; color: var(--text-dim); margin: 16px 0 8px; }
    #gamePanel p { margin: 0 0 10px; color: var(--text-dim); line-height: 1.45; }
    #gamePanel button.gp { background: var(--plate, var(--card-bg)); color: var(--text); border: 2px solid transparent; padding: 7px 14px; min-height: 34px; font: inherit; cursor: pointer; clip-path: var(--cut); }
    #gamePanel button.gp:hover { border-color: var(--accent-dim, var(--accent)); }
    #gamePanel button.gp[aria-pressed="true"] { border-color: var(--accent); }
    #gamePanel :is(button, input):focus-visible { outline: 2px solid var(--text); outline-offset: -4px; }
    #gamePanel .gp-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
    #gamePanel .gp-row[role=group] { padding-left: 104px; }
    #gamePanel .gp-row > span { width: 96px; margin-left: -104px; color: var(--text-dim); }
    #gamePanel .gp-keys { display: grid; grid-template-columns: 1fr 1fr; gap: 6px 28px; }
    #gamePanel .gp-key { display: grid; grid-template-columns: 72px 1fr 1fr; gap: 6px; align-items: center; }
    #gamePanel .gp-key b { font-weight: 700; }
    #gamePanel .gp-key button.gp { width: 100%; padding: 6px 8px; }
    #gamePanel .gp-head { color: var(--text-dim); font-size: 13px; }
    #gamePanel button.gp.armed { border-color: var(--accent); color: var(--accent); }
    #gamePanel button.gp.down { background: var(--accent); color: #fff; }
    #gamePanel .gp-screens { display: grid; grid-template-columns: 1fr 240px; gap: 22px; align-items: start; }
    #gamePanel .gp-view { position: relative; width: 240px; height: 160px; background: #000; }
    #gamePanel .gp-view div { position: absolute; display: flex; align-items: center; justify-content: center; font-size: 12px; background: #dfe4ec; color: #1a1f29; overflow: hidden; box-shadow: inset 0 0 0 1px #000; }
    #gamePanel .gp-view div.low { background: #ffb3ab; }
    #gamePanel label.gp-check { display: flex; gap: 8px; align-items: center; margin: 8px 0; cursor: pointer; }
    #gamePanel input { accent-color: var(--accent); width: 16px; height: 16px; }
    #gamePanel .gp-status { min-height: 20px; color: var(--text); margin-top: 10px; }
    @media (max-width: 860px) { #gamePanel .gp-keys, #gamePanel .gp-screens { grid-template-columns: 1fr; } }`;
  const NAMES = ['A', 'B', 'X', 'Y', 'L', 'R', 'Start', 'Select', 'Up', 'Down', 'Left', 'Right'];
  const PADS = {
    South: 'A / ✕', East: 'B / ○', West: 'X / □', North: 'Y / △', LeftTrigger: 'LB / L1', RightTrigger: 'RB / R1', LeftTrigger2: 'LT / L2', RightTrigger2: 'RT / R2',
    Select: 'Select', Start: 'Start', Mode: 'Guide', LeftThumb: 'L3', RightThumb: 'R3',
  };
  const ARROWS = {Up: '↑', Down: '↓', Left: '←', Right: '→'};
  const CODES = {8: 'back', 13: 'enter', 16: 'shift', 32: 'space', 37: 'left', 38: 'up', 39: 'right', 40: 'down'};
  const PLAIN = {9: 'Tab', 17: 'Ctrl', 18: 'Alt', 33: 'Page ↑', 34: 'Page ↓', 35: 'Fin', 36: 'Début', 45: 'Inser', 46: 'Suppr'};
  const SIZES = [0, 1, 2, 4, 5];
  let t = TEXTS.fr, root = null, data = null, armed = null, before = null, timer = 0, heldBefore = null, quiet = false;

  const make = (tag, props = {}, ...kids) => {
    const el = Object.assign(document.createElement(tag), props);
    el.append(...kids.filter(kid => kid !== null));
    return el;
  };
  const ask = (path, body) => fetch(path, body ? {method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify(body)} : {cache: 'no-store'}).then(reply => reply.json());
  const labels = () => { try { return JSON.parse(localStorage.getItem('pklab.keyNames')) || {}; } catch { return {}; } };
  const keyName = code => {
    if (code === null || code === undefined) return t.none;
    if (CODES[code]) return t[CODES[code]];
    if (PLAIN[code]) return PLAIN[code];
    if (code >= 112 && code <= 135) return 'F' + (code - 111);
    if ((code >= 48 && code <= 57) || (code >= 65 && code <= 90)) return String.fromCharCode(code);
    return labels()[code] || t.key + code;
  };
  const padName = input => input.startsWith('DPad') ? t.cross + ARROWS[input.slice(4)] : PADS[input] || input;
  const say = text => { const place = root && root.querySelector('.gp-status'); if (place) place.textContent = text; };
  const button = (label, act, props = {}) => {
    const el = make('button', {type: 'button', className: 'gp', textContent: label, ...props});
    el.addEventListener('click', act);
    return el;
  };
  const change = async body => {
    let error = null;
    try {
      const reply = await ask('/api/game-settings', body);
      data = reply;
      if (!reply.ok) error = reply.error || t.failed;
    } catch { error = t.failed; }
    draw();
    say(error || '');
  };
  const quick = async action => {
    try {
      const reply = await ask('/api/quick-state', {action});
      if (!reply.ok) return say(reply.error || t.failed);
      if (action === 'load') return shut();
      say(t.saved);
    } catch { say(t.failed); }
  };
  const disarm = () => { armed = null; quiet = false; };

  const keysPart = () => {
    const keys = data.settings[data.model], pads = data.settings.pad;
    const rows = NAMES.filter(name => name in keys).map(name => {
      const label = ARROWS[name] ? t[name.toLowerCase()] : name;
      const box = (part, text) => {
        const on = armed && armed.part === part && armed.name === name;
        const el = button(on ? t.press : text, () => {
          const again = armed && armed.part === part && armed.name === name;
          disarm();
          if (!again) { armed = {part, name, device: part === 'pad' ? 'pad' : 'key'}; quiet = true; }
          draw(`${part}-${name}`);
        }, {ariaLabel: `${label}, ${part === 'pad' ? t.pad : t.keyboard} : ${text}`});
        el.dataset.spot = `${part}-${name}`;
        if (part === 'pad') el.dataset.input = pads[name];
        el.classList.toggle('armed', !!on);
        return el;
      };
      return make('div', {className: 'gp-key'}, make('b', {textContent: label}), box(data.model, keyName(keys[name])), box('pad', padName(pads[name])));
    });
    const head = () => make('div', {className: 'gp-key gp-head', ariaHidden: 'true'}, make('span', {textContent: t.button}), make('span', {textContent: t.keyboard}), make('span', {textContent: t.pad}));
    return [
      make('h3', {textContent: t.keys}), make('p', {textContent: t.hint}),
      make('div', {className: 'gp-keys'}, head(), head(), ...rows),
      make('p', {className: 'gp-pads', style: 'margin-top:10px'}),
      make('div', {className: 'gp-row'}, button(t.resetKeys, () => change({action: 'reset', part: data.model})), button(t.resetPad, () => change({action: 'reset', part: 'pad'}))),
    ];
  };
  const screensPart = () => {
    const part = data.on3ds ? 'screens3ds' : 'screens';
    const now = data.settings[part];
    const set = (name, value) => change({action: 'set', part, screens: {[name]: value}});
    const pick = (label, name, choices) => make('div', {className: 'gp-row', role: 'group', ariaLabel: label}, make('span', {textContent: label}),
      ...choices.map(([value, text]) => {
        const el = button(text, () => set(name, value), {ariaPressed: String(now[name] === value)});
        el.dataset.spot = `${name}-${value}`;
        return el;
      }));
    const check = (label, name) => {
      const input = make('input', {type: 'checkbox', checked: now[name]});
      input.dataset.spot = name;
      input.addEventListener('change', () => set(name, input.checked));
      return make('label', {className: 'gp-check'}, input, label);
    };
    const view = make('div', {className: 'gp-view', ariaHidden: 'true'}, ...data.preview.map(({top, x, y, width, height}) =>
      make('div', {className: top ? '' : 'low', textContent: width > 40 && height > 16 ? (top ? t.top : t.bottom) : '', style: `left:${x}px;top:${y}px;width:${width}px;height:${height}px`})));
    return [
      make('h3', {textContent: data.on3ds ? t.screens.replace('DS', '3DS') : t.screens}),
      make('div', {className: 'gp-screens'}, make('div', {},
        pick(t.layout, 'ScreenLayout', t.layouts.map((text, value) => [value, text])),
        pick(t.size, 'ScreenSizing', t.sizes.map((text, at) => [SIZES[at], text])),
        data.on3ds ? '' : pick(t.turn, 'ScreenRotation', [0, 1, 2, 3].map(value => [value, `${value * 90}°`])),
        pick(t.gap, 'ScreenGap', [0, 8, 32, 64, 90].map(value => [value, value ? String(value) : t.noGap])),
        check(t.swap, 'ScreenSwap'), check(t.whole, 'IntegerScaling'),
        now.ScreenSizing === 4 ? make('p', {textContent: t.noTouch}) : null,
        button(t.resetScreens, () => change({action: 'reset', part}))), view),
    ];
  };
  const shortcutsPart = () => {
    const names = {speedUp: t.speedUp, speedDown: t.speedDown, save: t.saveShortcut, load: t.loadShortcut};
    const shortcuts = data.settings.shortcuts || {};
    const rows = Object.entries(names).map(([name, label]) => {
      const current = shortcuts[name] || {};
      const box = device => {
        const text = device === 'key'
          ? keyName(current.key)
          : current.pad ? padName(current.pad) : t.none;
        const on = armed?.part === 'shortcuts' && armed.name === name && armed.device === device;
        const el = button(on ? t.press : text, () => {
          disarm();
          if (!on) { armed = {part: 'shortcuts', name, device}; quiet = device === 'pad'; }
          draw(`shortcut-${name}-${device}`);
        }, {ariaLabel: `${label}, ${device === 'key' ? t.keyboard : t.pad} : ${text}`});
        el.dataset.spot = `shortcut-${name}-${device}`;
        el.classList.toggle('armed', !!on);
        return el;
      };
      return make('div', {className: 'gp-key'}, make('b', {textContent: label}), box('key'), box('pad'),
        button(t.clear, () => change({action: 'set', part: 'shortcuts', shortcut: name, device: 'key', code: null}), {ariaLabel: `${t.clear}: ${label}, ${t.keyboard}`}),
        button(t.clear, () => change({action: 'set', part: 'shortcuts', shortcut: name, device: 'pad', input: null}), {ariaLabel: `${t.clear}: ${label}, ${t.pad}`}));
    });
    return [make('h3', {textContent: t.shortcuts}), make('p', {textContent: t.shortcutNote}),
      make('div', {className: 'gp-key gp-head', ariaHidden: 'true'}, make('span', {textContent: t.button}), make('span', {textContent: t.keyboard}), make('span', {textContent: t.pad})),
      make('div', {className: 'gp-keys'}, ...rows)];
  };
  const draw = spot => {
    if (!root) return;
    const body = root.querySelector('.gp-body');
    const [top, active] = [body.scrollTop, spot || document.activeElement?.dataset?.spot];
    body.replaceChildren(
      make('h3', {textContent: t.states}),
      make('div', {className: 'gp-row'}, button(t.save, () => quick('save')), button(t.load, () => quick('load'))),
      ...shortcutsPart(), ...(data.model === 'ds' ? screensPart() : []), ...keysPart(),
      make('div', {className: 'gp-status', role: 'status'}));
    body.scrollTop = top;
    if (active) body.querySelector(`[data-spot="${active}"]`)?.focus();
  };
  const listen = async () => {
    if (!root) return;
    try {
      const {held, pads} = await ask('/api/game-pads');
      if (!root) return;
      const place = root.querySelector('.gp-pads');
      if (place) place.textContent = (pads.length ? t.withPad + pads.join(', ') + '. ' : t.noPad + ' ') + t.stick;
      root.querySelectorAll('[data-input]').forEach(el => el.classList.toggle('down', !armed && held.includes(el.dataset.input)));
       const fresh = heldBefore && held.find(name => !heldBefore.has(name));
      heldBefore = new Set(held);
       if (fresh && armed?.device === 'pad') {
         const {name, part} = armed;
         disarm();
         if (part === 'shortcuts') await change({action: 'set', part, shortcut: name, device: 'pad', input: fresh});
         else await change({action: 'set', part: 'pad', button: name, input: fresh});
      }
    } catch {}
    timer = setTimeout(listen, 80);
  };
  const shut = () => {
    if (!root) return;
    clearTimeout(timer);
    disarm();
    root.remove();
    root = null;
    before?.focus?.();
  };
  const open = async () => {
    if (root) return;
    t = TEXTS[document.documentElement.lang] || TEXTS.en;
    try { data = await ask('/api/game-settings'); } catch { return; }
    if (!data.model || root) return;
    before = document.activeElement;
    const close = make('button', {type: 'button', className: 'tm-close', textContent: '×', ariaLabel: t.close});
    close.addEventListener('click', shut);
    root = make('div', {id: 'gamePanel', role: 'dialog', ariaModal: 'true', ariaLabel: t.title, translate: false},
      make('style', {textContent: STYLE}),
      make('div', {className: 'tm-card'}, make('div', {className: 'tm-head'}, make('b', {className: 'tm-title', textContent: t.title}), close), make('div', {className: 'gp-body'})));
    root.addEventListener('pointerdown', event => { if (event.target === root) shut(); });
    document.body.append(root);
    draw();
    close.focus();
     heldBefore = null;
    listen();
  };
  addEventListener('keydown', event => {
    if (!root) return;
    event.stopImmediatePropagation();
    if (armed?.device === 'key' && event.key !== 'Escape') {
      event.preventDefault();
      if (event.repeat) return;
      const code = event.keyCode, {part, name} = armed;
      if (event.key.length === 1) {
        try { localStorage.setItem('pklab.keyNames', JSON.stringify({...labels(), [code]: event.key.toUpperCase()})); } catch {}
      }
      disarm();
      if (part === 'shortcuts') change({action: 'set', part, shortcut: name, device: 'key', code});
      else change({action: 'set', part, button: name, code});
    } else if (event.key === 'Escape') {
      event.preventDefault();
      if (!armed) return shut();
      const spot = `${armed.part}-${armed.name}`;
      disarm();
      draw(spot);
    } else if (event.key === 'Tab') {
      const all = [...root.querySelectorAll('button, input')];
      const [first, last] = [all[0], all.at(-1)];
      const edge = event.shiftKey ? first : last;
      if (document.activeElement === edge || !root.contains(document.activeElement)) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
      }
    }
  }, true);
  addEventListener('click', event => {
    if (!(event.target instanceof Element) || !event.target.closest('#embeddedMenuBar .dsm-menu-label')) return;
    event.stopImmediatePropagation();
    open();
  }, true);
  const pads = navigator.getGamepads?.bind(navigator);
  if (pads) navigator.getGamepads = () => quiet ? [] : pads();
})();
