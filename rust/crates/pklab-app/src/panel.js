(() => {
  const TEXTS = {
    fr: {
      title: 'Touches et écrans', close: 'Fermer', states: 'État rapide', save: 'Créer (Maj + F1)', load: 'Charger (F1)',
      saved: 'État rapide créé.', failed: "L'action n'a pas abouti. Réessaie.", keys: 'Touches', button: 'Bouton', keyboard: 'Clavier', pad: 'Manette',
      hint: 'Sélectionne une commande pour la modifier.', press: 'Appuie…', none: 'Aucune', noPad: 'Manette non connectée', withPad: 'Connectée : ', stick: 'Stick gauche',
      movement: 'Déplacement', move: 'Se déplacer avec', both: 'Les deux', dpad: 'Croix directionnelle', buttons: 'Boutons', shoulders: 'Gâchettes', display: 'Écrans',
      menu: 'Menu', cancel: 'Annuler (Échap)', add: 'Ajouter', reset: 'Réinitialiser les raccourcis', ready: 'Clavier actif', taken: 'Déjà utilisé : ', changed: 'Modification enregistrée.', swapped: 'Commandes échangées : ',
      capturePad: 'Appuie sur un bouton ou incline le stick gauche.', captureKey: 'Appuie sur une touche.', remove: 'Retirer', unbind: 'Libérer cette entrée', reserved: 'Touche réservée.',
      override: 'Remplace : ', confirm: 'Confirmer', replaced: 'Ces commandes seront réaffectées : ', special: ['Fin','Début','Inser','Suppr'],
      resetKeys: 'Clavier par défaut', resetPad: 'Manette par défaut', screens: 'Écrans DS', layout: 'Disposition',
      layouts: ['Automatique', "L'un sur l'autre", 'Côte à côte'], size: 'Taille', sizes: ['Égales', 'Haut en grand', 'Bas en grand', 'Haut seul', 'Bas seul'],
      turn: 'Rotation', gap: 'Écart', noGap: 'Aucun', swap: 'Inverser les deux écrans', whole: 'Pixels nets (taille entière)', resetScreens: 'Écrans par défaut',
      top: 'Haut', bottom: 'Bas', noTouch: "L'écran tactile n'est pas affiché : tu ne pourras pas toucher le jeu.",
      left: 'Gauche', up: 'Haut', right: 'Droite', down: 'Bas', enter: 'Entrée', back: 'Retour arrière', space: 'Espace', shift: 'Maj', key: 'Touche ', cross: 'Croix ',
      faces: {South: 'Croix', East: 'Rond', West: 'Carré', North: 'Triangle'},
      shortcuts: 'Raccourcis', speedUp: 'Accélérer', speedDown: 'Ralentir', saveShortcut: 'Créer un état', loadShortcut: 'Charger un état', clear: 'Aucun',
      shortcutNote: 'F1 et Maj + F1 restent actifs. Les raccourcis sont prioritaires sur le jeu.',
    },
    en: {
      title: 'Controls and screens', close: 'Close', states: 'Save state', save: 'Create (Shift + F1)', load: 'Load (F1)',
      saved: 'Save state created.', failed: 'That did not work. Try again.', keys: 'Controls', button: 'Button', keyboard: 'Keyboard', pad: 'Controller',
      hint: 'Select a control to change it.', press: 'Press…', none: 'None', noPad: 'Controller disconnected', withPad: 'Connected: ', stick: 'Left stick',
      movement: 'Movement', move: 'Move with', both: 'Both', dpad: 'D-pad', buttons: 'Buttons', shoulders: 'Shoulders', display: 'Screens',
      menu: 'Menu', cancel: 'Cancel (Esc)', add: 'Add', reset: 'Reset shortcuts', ready: 'Keyboard active', taken: 'Already used: ', changed: 'Change saved.', swapped: 'Controls swapped: ',
      capturePad: 'Press a button or tilt the left stick.', captureKey: 'Press a key.', remove: 'Remove', unbind: 'Clear this input', reserved: 'Reserved key.',
      override: 'Overrides: ', confirm: 'Confirm', replaced: 'These controls will be reassigned: ', special: ['End','Home','Insert','Delete'],
      resetKeys: 'Default keyboard', resetPad: 'Default controller', screens: 'DS screens', layout: 'Layout',
      layouts: ['Automatic', 'Stacked', 'Side by side'], size: 'Size', sizes: ['Equal', 'Large top', 'Large bottom', 'Top only', 'Bottom only'],
      turn: 'Rotation', gap: 'Gap', noGap: 'None', swap: 'Swap the two screens', whole: 'Sharp pixels (whole sizes)', resetScreens: 'Default screens',
      top: 'Top', bottom: 'Bottom', noTouch: 'The touch screen is hidden: you will not be able to touch the game.',
      left: 'Left', up: 'Up', right: 'Right', down: 'Down', enter: 'Enter', back: 'Backspace', space: 'Space', shift: 'Shift', key: 'Key ', cross: 'D-pad ',
      faces: {South: 'Cross', East: 'Circle', West: 'Square', North: 'Triangle'},
      shortcuts: 'Shortcuts', speedUp: 'Speed up', speedDown: 'Slow down', saveShortcut: 'Create a save state', loadShortcut: 'Load a save state', clear: 'None',
      shortcutNote: 'F1 and Shift + F1 remain active. Shortcuts take priority over game controls.',
    },
    es: {
      title: 'Controles y pantallas', close: 'Cerrar', states: 'Estado rápido', save: 'Crear (Mayús + F1)', load: 'Cargar (F1)',
      saved: 'Estado rápido creado.', failed: 'No ha funcionado. Inténtalo de nuevo.', keys: 'Controles', button: 'Botón', keyboard: 'Teclado', pad: 'Mando',
      hint: 'Selecciona un control para cambiarlo.', press: 'Pulsa…', none: 'Ninguna', noPad: 'Mando desconectado', withPad: 'Conectado: ', stick: 'Stick izquierdo',
      movement: 'Movimiento', move: 'Moverse con', both: 'Ambos', dpad: 'Cruceta', buttons: 'Botones', shoulders: 'Gatillos', display: 'Pantallas',
      menu: 'Menú', cancel: 'Cancelar (Esc)', add: 'Añadir', reset: 'Restablecer atajos', ready: 'Teclado activo', taken: 'Ya en uso: ', changed: 'Cambio guardado.', swapped: 'Controles intercambiados: ',
      capturePad: 'Pulsa un botón o inclina el stick izquierdo.', captureKey: 'Pulsa una tecla.', remove: 'Quitar', unbind: 'Borrar esta entrada', reserved: 'Tecla reservada.',
      override: 'Sustituye a: ', confirm: 'Confirmar', replaced: 'Se reasignarán estos controles: ', special: ['Fin','Inicio','Insertar','Supr'],
      resetKeys: 'Teclado por defecto', resetPad: 'Mando por defecto', screens: 'Pantallas DS', layout: 'Disposición',
      layouts: ['Automática', 'Una sobre otra', 'Lado a lado'], size: 'Tamaño', sizes: ['Iguales', 'Superior grande', 'Inferior grande', 'Solo superior', 'Solo inferior'],
      turn: 'Rotación', gap: 'Separación', noGap: 'Ninguna', swap: 'Intercambiar las dos pantallas', whole: 'Píxeles nítidos (tamaño entero)', resetScreens: 'Pantallas por defecto',
      top: 'Superior', bottom: 'Inferior', noTouch: 'La pantalla táctil no se muestra: no podrás tocar el juego.',
      left: 'Izquierda', up: 'Arriba', right: 'Derecha', down: 'Abajo', enter: 'Intro', back: 'Retroceso', space: 'Espacio', shift: 'Mayús', key: 'Tecla ', cross: 'Cruceta ',
      faces: {South: 'Cruz', East: 'Círculo', West: 'Cuadrado', North: 'Triángulo'},
      shortcuts: 'Atajos', speedUp: 'Acelerar', speedDown: 'Reducir velocidad', saveShortcut: 'Crear un estado', loadShortcut: 'Cargar un estado', clear: 'Ninguno',
      shortcutNote: 'F1 y Mayús + F1 siguen activos. Los atajos tienen prioridad sobre el juego.',
    },
  };
  const STYLE = `
    #gamePanel { position: fixed; inset: 0; z-index: 2600; background: rgba(0, 0, 0, .62); display: flex; align-items: center; justify-content: center; padding: 24px; }
    #gamePanel .tm-card { --c: var(--accent); width: min(920px, 100%); min-width:0; font-size:14px; color:var(--text); }
    #gamePanel .gp-body { padding: 4px 22px 20px; overflow: auto; min-height: 0; color: var(--text); font-size: 14px; }
    #gamePanel h3 { font-family: var(--cond); font-size: 17px; font-weight: 800; font-style: italic; text-transform: uppercase; letter-spacing: .03em; color: var(--text-dim); margin: 16px 0 8px; }
    #gamePanel p { margin: 0 0 10px; color: var(--text-dim); line-height: 1.45; }
    #gamePanel button.gp { background: var(--plate, var(--card-bg)); color: var(--text); border: 2px solid transparent; padding: 7px 14px; min-height: 34px; font: inherit; cursor: pointer; clip-path: var(--cut); }
    #gamePanel button.gp:hover { border-color: var(--accent-dim, var(--accent)); }
    #gamePanel button.gp[aria-pressed="true"] { border-color: var(--accent); }
    #gamePanel :is(button, input):focus-visible { outline: 2px solid var(--text); outline-offset: -4px; }
    #gamePanel .gp-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 8px; }
    #gamePanel .gp-row > span { min-width: 88px; color: var(--text-dim); }
    #gamePanel .gp-tabs {display:grid;grid-auto-flow:column;grid-auto-columns:1fr;gap:4px;padding:12px 22px 4px}
    #gamePanel .gp-tabs button {font-weight:700; padding:8px 4px}
    #gamePanel .gp-tabs [aria-selected=true], #gamePanel button.gp.down {background:var(--accent);color:var(--accent-tx)}
    #gamePanel .gp-columns {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:0 32px}
    #gamePanel .gp-key, #gamePanel .gp-short { display:grid;grid-template-columns: minmax(70px,1fr) minmax(0,3fr); gap:6px; align-items:center; padding:3px 0 }
    #gamePanel .gp-short {grid-template-columns:1fr 1fr 1fr}
    #gamePanel .gp-slot {display:flex;gap:4px; min-width:0}
    #gamePanel .gp-slot button.gp {min-width:0;flex:1;padding:5px 4px;overflow-wrap:anywhere;border-color:var(--card-border)}
    #gamePanel .gp-slot button.gp:hover {border-color:var(--accent)}
    #gamePanel .gp-slot button.small {flex:0 0 34px;font-size:16px}
    #gamePanel .gp-pad-icon, #gamePanel .gp-pad-cap {display:inline-block;vertical-align:middle;margin-inline:2px}
    #gamePanel .gp-pad-icon {width:22px;height:22px}
    #gamePanel .gp-pad-cap {padding:1px 5px;border:1px solid currentColor;border-radius:4px;font-size:.85em;font-weight:700}
    #gamePanel .gp-device, #gamePanel .gp-foot {display:flex;gap:8px;align-items:center;justify-content:space-between;flex-wrap:wrap}
    #gamePanel .gp-device {padding:8px 0;color:var(--text-dim);overflow-wrap:anywhere}
    #gamePanel .gp-foot {border-top:1px solid var(--card-border);padding:10px 22px;background:var(--panel-deep)}
    #gamePanel .gp-foot .gp-status {flex:1;min-width:120px}
    #gamePanel .gp-move {margin:4px 0 0;padding:8px;background:var(--panel-deep);border-radius:8px}
    #gamePanel .gp-move button[aria-pressed=true] {font-weight:700;background:var(--accent-dim)}
    #gamePanel .gp-slot button.conflict {border-style:dashed;border-color:var(--accent)}
    #gamePanel .gp-head { color: var(--text-dim); font-size: 13px; }
    #gamePanel .gp-slot button.gp.armed { border-color: var(--accent); background:var(--accent-dim); }
    #gamePanel .gp-screens { display: grid; grid-template-columns: 1fr 240px; gap: 22px; align-items: start; }
    #gamePanel .gp-view { position: relative; width: 240px; height: 160px; background: #000; }
    #gamePanel .gp-view div { position: absolute; display: flex; align-items: center; justify-content: center; font-size: 12px; background: #dfe4ec; color: #1a1f29; overflow: hidden; box-shadow: inset 0 0 0 1px #000; }
    #gamePanel .gp-view div.low { background: #ffb3ab; }
    #gamePanel label.gp-check { display: flex; gap: 8px; align-items: center; margin: 8px 0; cursor: pointer; }
    #gamePanel input { accent-color: var(--accent); width: 16px; height: 16px; }
    #gamePanel .gp-status { color: var(--text); }
    @media (min-width:861px) and (max-height:820px) {
      #gamePanel h3 {margin:8px 0 4px;font-size:16px}
      #gamePanel .gp-key {padding:2px 0}
      #gamePanel .gp-slot button.gp {min-height:30px;padding:3px 4px}
      #gamePanel .gp-foot {padding-block:4px}
      #gamePanel .gp-device {padding:2px 0}
      #gamePanel .gp-move {padding:4px 8px}
      #gamePanel .gp-body {padding-bottom:10px}
    }
    @media (max-width: 860px) {
      #gamePanel .gp-columns, #gamePanel .gp-screens {grid-template-columns:minmax(0,1fr)}
      #gamePanel {padding:8px}
      #gamePanel .gp-body, #gamePanel .gp-tabs, #gamePanel .gp-foot {padding-inline:12px}
    }
    @media (max-width: 500px) {
      #gamePanel .gp-tabs {grid-auto-flow:row;grid-template-columns:1fr 1fr}
      #gamePanel .gp-short {grid-template-columns:1fr 1fr}
      #gamePanel .gp-short > :first-child {grid-column:span 2}
      #gamePanel .gp-head > :first-child {display:none}
      #gamePanel .gp-move > span {width:100%}
      #gamePanel .gp-move button {padding:5px 7px}
      #gamePanel .gp-slot button.gp {font-size:13px}
    }`;
  const PADS = {
    LeftTrigger: 'LB / L1', RightTrigger: 'RB / R1', LeftTrigger2: 'LT / L2', RightTrigger2: 'RT / R2',
    Select: 'View / Create', Start: 'Menu / Options', Mode: 'Xbox / PS', LeftThumb: 'LS / L3', RightThumb: 'RS / R3',
  };
  const FACES = {
    South: ['A', '<path d="m8 8 8 8m0-8-8 8"/>'],
    East: ['B', '<circle cx="12" cy="12" r="4.5"/>'],
    West: ['X', '<rect x="8" y="8" width="8" height="8" rx=".5"/>'],
    North: ['Y', '<path d="m12 7 5 9H7Z"/>'],
  };
  const ROTATION = {Up: 0, Right: 90, Down: 180, Left: 270};
  const ARROWS = {Up: '↑', Down: '↓', Left: '←', Right: '→'};
  const CODES = {8: 'back', 13: 'enter', 16: 'shift', 32: 'space', 37: 'left', 38: 'up', 39: 'right', 40: 'down'};
  const PLAIN = {9: 'Tab', 17: 'Ctrl', 18: 'Alt', 33: 'Pg ↑', 34: 'Pg ↓'};
  const SIZES = [0, 1, 2, 4, 5];
  let t = TEXTS.fr, root = null, data = null, armed = null, before = null, timer = 0, heldBefore = null, quiet = false;
  let tab = 'pad', names = [], pending = null, busy = false;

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
    if ([35,36,45,46].includes(code)) return t.special[[35,36,45,46].indexOf(code)];
    if (code >= 112 && code <= 135) return 'F' + (code - 111);
    if ((code >= 48 && code <= 57) || (code >= 65 && code <= 90)) return String.fromCharCode(code);
    return labels()[code] || t.key + code;
  };
  const padIcon = art => {
    const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    icon.setAttribute('viewBox', '0 0 24 24');
    icon.setAttribute('class', 'gp-pad-icon');
    icon.setAttribute('aria-hidden', 'true');
    icon.innerHTML = art;
    return icon;
  };
  const padControl = input => {
    const direction = /^(DPad|Stick)(Up|Right|Down|Left)$/.exec(input);
    if (direction) {
      const [, device, dir] = direction;
      const stick = device === 'Stick';
      const shape = stick
        ? '<circle cx="12" cy="12" r="9.5" fill="none" stroke="currentColor"/><circle cx="12" cy="13" r="5" fill="currentColor" opacity=".28" stroke="currentColor"/><path d="m12 4 3 4H9Z" fill="currentColor"/>'
        : '<path d="M8 2h8v6h6v8h-6v6H8v-6H2V8h6Z" fill="none" stroke="currentColor" stroke-linejoin="round"/><path d="m12 4 3 4H9Z" fill="currentColor"/>';
      const name = (stick ? t.stick + ' ' : t.cross) + t[dir.toLowerCase()];
      return {name, icons: [padIcon(`<g transform="rotate(${ROTATION[dir]} 12 12)">${shape}</g>`)]};
    }
    const face = FACES[input];
    const labels = face ? [face[0], t.faces[input]] : (PADS[input] || input).split(' / ');
    const isXbox = /xbox|xinput/i.test(names[0]);
    const isPlayStation = !/xbox/i.test(names[0]) && /dualsense|dualshock|playstation|ps[345]|wireless controller/i.test(names[0]);
    const buttonRing = '<circle cx="12" cy="12" r="10" fill="none" stroke="currentColor" stroke-width="1.5"/>';
    const indices = isPlayStation ? [labels.length - 1] : isXbox ? [0] : labels.map((_, index) => index);
    const icons = indices.map(index => {
      if (!face) return make('span', {className: 'gp-pad-cap', ariaHidden: 'true', textContent: labels[index]});
      const mark = index === 0
        ? `<text x="12" y="16" text-anchor="middle" fill="currentColor" font-size="12" font-weight="800">${face[0]}</text>`
        : `<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${face[1]}</g>`;
      return padIcon(buttonRing + mark);
    });
    return {name: indices.map(index => labels[index]).join(' / '), icons};
  };
  const say = text => { const place = root && root.querySelector('.gp-status'); if (place) place.textContent = text; };
  const button = (label, act, props = {}) => {
    const el = make('button', {type: 'button', className: 'gp', textContent: label, ...props});
    el.addEventListener('click', act);
    return el;
  };
  const change = async (body, message = t.changed) => {
    if (busy) return;
    const panel = root;
    busy = true;
    disarm();
    let error = null;
    try {
      const reply = await ask('/api/game-settings', body);
      if (panel !== root) return;
      data = reply;
      if (!reply.ok) error = reply.error || t.failed;
    } catch { error = t.failed; } finally { busy = false; }
    if (panel !== root) return;
    draw();
    say(error || message);
  };
  const quick = async action => {
    try {
      const reply = await ask('/api/quick-state', {action});
      if (!reply.ok) return say(reply.error || t.failed);
      if (action === 'load') return shut();
      say(t.saved);
    } catch { say(t.failed); }
  };
  const disarm = () => { armed = pending = null; quiet = false; };
  const cancel = () => {
    const spot = armed?.spot || pending?.spot;
    disarm();
    draw(spot);
  };
  const marked = (el, spot) => { el.dataset.spot = spot; return el; };
  const keyPart = () => data.on3ds ? 'ctr' : data.model;
  const padPart = () => data.on3ds ? 'pad3ds' : 'pad';
  const asList = value => value == null ? [] : [].concat(value);
  const directions = Object.keys(ARROWS);
  const labelOf = name => {
    const dir = name.replace(/^Circle/, '');
    return ARROWS[dir] ? t[dir.toLowerCase()] : name;
  };
  const command = name => (name.startsWith('Circle') ? 'Circle Pad · ' : ARROWS[name] && data.on3ds ? t.dpad + ' · ' : '') + labelOf(name);
  const actions = () => ({speedUp: t.speedUp, speedDown: t.speedDown, save: t.saveShortcut, load: t.loadShortcut});
  const owner = (device, value) => Object.entries(data.settings[device === 'pad' ? padPart() : keyPart()]).find(([,v]) => asList(v).includes(value))?.[0];
  const shortcut = (device, value) => Object.keys(actions()).find(name => value != null && data.settings.shortcuts[name]?.[device] === value);
  const submit = value => {
    const {name, part, index, device, spot, current} = armed;
    const conflict = shortcut(device, value);
    const other = owner(device, value);
    disarm();
    const reject = message => { draw(spot); say(message); };
    if (device === 'key' && (value === 112 || !value || (part === 'shortcuts' && [9,16,17,18,91,92].includes(value)))) return reject(t.reserved);
    if (conflict && (part !== 'shortcuts' || conflict !== name)) return reject(t.taken + actions()[conflict]);
    const body = {action:'set', part, [device === 'pad' ? 'input' : 'code']: value};
    if (part === 'shortcuts') Object.assign(body, {shortcut:name, device});
    else Object.assign(body, {button:name, index});
    if (other && (part === 'shortcuts' || (current == null && other !== name))) {
      pending = {body, spot, message:t.override + command(other)};
      return draw(spot);
    }
    if (other === name && current == null) return reject(t.taken + command(other));
    change(body, other && other !== name ? t.swapped + command(other) + ' ↔ ' + command(name) : t.changed);
  };
  const binding = (part, name, device, current, index = 0, plus = false) => {
    const isPad = device === 'pad', quick = part === 'shortcuts';
    const spot = quick ? `shortcut-${name}-${device}` : `${part}-${name}-${index}`;
    const on = armed?.spot === spot;
    const label = quick ? actions()[name] : command(name);
    const conflict = !quick && shortcut(device, current);
    const control = isPad && current ? padControl(current) : null;
    const text = plus ? '+' : isPad ? control?.name || t.none : keyName(current);
    const caption = conflict ? `${text} · ${actions()[conflict]}` : text;
    const el = marked(button(on ? t.press : caption, () => {
      if (busy) return;
      disarm();
      if (!on) {
        if (isPad && [...(navigator.getGamepads?.() || [])].some(p=>p?.buttons[0]?.pressed)) heldBefore = null;
        armed = {part,name,device,index,spot,current};
        quiet = isPad;
      }
      draw(spot);
    }, {ariaLabel:`${label}, ${isPad ? t.pad : t.keyboard} : ${plus ? t.add : caption}`, title:plus ? t.add : caption}), spot);
    if (!on && control) el.replaceChildren(...control.icons, ...(conflict ? [` · ${actions()[conflict]}`] : []));
    if (current != null) el.dataset[isPad ? 'input' : 'code'] = current;
    el.classList.toggle('armed', on);
    el.classList.toggle('small', plus && !on);
    el.classList.toggle('conflict', !!conflict);
    return el;
  };
  const movement = () => {
    const part = padPart(), layout = data.settings[part];
    const group = make('div', {className:'gp-row gp-move',role:'group',ariaLabel:t.move}, make('span', {textContent:t.move}));
    for (const [mode, title] of [['stick',t.stick],['cross',t.dpad],['both',t.both]]) {
      const active = directions.every(dir => {
        const values = asList(layout[(data.on3ds ? 'Circle' : '')+dir]);
        const expected = mode === 'both' ? ['Stick','DPad'] : [mode === 'stick' ? 'Stick' : 'DPad'];
        return values.length === expected.length && expected.every(src => values.includes(src+dir) && !shortcut('pad',src+dir));
      });
      const spot = 'move-'+mode;
      group.append(marked(button(title, () => {
        disarm();
        const overrides = new Set();
        for (const dir of directions) for (const src of ['Stick','DPad']) {
          const other = owner('pad',src+dir), taken = shortcut('pad',src+dir);
          if (taken && (data.on3ds || mode === 'both' || (mode === 'stick') === (src === 'Stick'))) {
            draw(spot);
            return say(t.taken + actions()[taken]);
          }
          if (other && !ARROWS[other] && !other.startsWith('Circle')) overrides.add(command(other));
        }
        const body = {action:'move',part,mode};
        if (!overrides.size) return change(body);
        pending = {body,spot,message:t.replaced + [...overrides].join(', ')};
        draw(spot);
      }, {ariaPressed:String(active)}),spot));
    }
    return group;
  };
  const keysPart = () => {
    const isPad = tab === 'pad', part = isPad ? padPart() : keyPart();
    const group = (title, items) => make('section', {}, make('h3', {textContent:title}), ...items.filter(name => name in data.settings[keyPart()]).map(name => {
      const values = asList(data.settings[part][name]);
      const boxes = values.length ? values : [null];
      const slots = boxes.map((v,i) => binding(part,name,tab,v,i));
      if (isPad && values.length === 1) slots.push(binding(part,name,tab,null,1,true));
      return make('div',{className:'gp-key'},make('b',{textContent:labelOf(name)}),make('div',{className:'gp-slot'},...slots));
    }));
    return [
      isPad ? movement() : null,
      make('div',{className:'gp-columns'},
        make('div',{},data.on3ds ? group('Circle Pad',directions.map(d=>'Circle'+d)) : null,group(data.on3ds ? t.dpad : t.movement,directions)),
        make('div',{},group(t.buttons,['A','B','X','Y']),group(t.shoulders,['L','R']),group(t.menu,['Start','Select']))),
    ].filter(Boolean);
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
        ), view),
    ];
  };
  const shortcutsPart = () => {
    const rows = Object.entries(actions()).map(([name, label]) => {
      const current = data.settings.shortcuts[name] || {};
      const box = device => {
        const clear = () => change({action:'set', part:'shortcuts', shortcut:name, device, [device === 'key' ? 'code' : 'input']:null});
        return make('div',{className:'gp-slot'},binding('shortcuts',name,device,current[device]),
          current[device] == null ? null : button('×',clear,{className:'gp small',ariaLabel:`${t.remove}: ${label}, ${device === 'key' ? t.keyboard : t.pad}`}));
      };
      return make('div', {className: 'gp-short'}, make('b', {textContent: label}), box('key'), box('pad'));
    });
    return [make('h3', {textContent: t.shortcuts}),
      make('div', {className: 'gp-short gp-head', ariaHidden: 'true'}, make('span', {textContent: t.button}), make('span', {textContent: t.keyboard}), make('span', {textContent: t.pad})),
      ...rows,make('h3',{textContent:t.states}),make('div',{className:'gp-row'},button(t.save,()=>quick('save')),button(t.load,()=>quick('load')))];
  };
  const draw = spot => {
    if (!root) return;
    const body = root.querySelector('.gp-body');
    const [top, active] = [body.scrollTop, spot || document.activeElement?.dataset?.spot];
    const tabs = {pad:t.pad,key:t.keyboard,shortcuts:t.shortcuts};
    if (data.model === 'ds') tabs.screens = t.display;
    root.querySelector('.gp-tabs').replaceChildren(...Object.entries(tabs).map(([id,label]) => {
      const el = marked(button(label,()=>{
        disarm();
        tab = id;
        body.scrollTop = 0;
        draw('tab-'+tab);
      },{role:'tab',id:'gp-'+id,ariaSelected:String(id===tab),tabIndex:id===tab?0:-1}),'tab-'+id);
      el.setAttribute('aria-controls','gp-content');
      return el;
    }));
    body.setAttribute('aria-labelledby','gp-'+tab);
    const device = tab === 'key' ? t.ready : names.length ? t.withPad + names.join(', ') : t.noPad;
    const content = tab === 'screens' ? screensPart() : tab === 'shortcuts' ? shortcutsPart() : keysPart();
    body.replaceChildren(...content);
    const place = root.querySelector('.gp-pads');
    if (place.textContent !== device) place.textContent = device;
    place.hidden = tab === 'screens';
    const tools = root.querySelector('.gp-tools');
    const [part,reset] = {pad:[padPart(),t.resetPad],key:[keyPart(),t.resetKeys],shortcuts:['shortcuts',t.reset],screens:[data.on3ds?'screens3ds':'screens',t.resetScreens]}[tab];
    if (armed || pending) {
      tools.replaceChildren(marked(button(t.cancel,cancel),'cancel'));
      if (pending) tools.append(marked(button(t.confirm,()=>change(pending.body)),'confirm'));
      if (armed?.device === 'pad' && armed.current != null && armed.part !== 'shortcuts') {
        tools.append(button(t.unbind,()=>change({action:'set',part,button:armed.name,index:armed.index,input:null})));
      }
      say(pending?.message || (armed.device === 'key' ? t.captureKey : t.capturePad));
    } else {
      tools.replaceChildren(marked(button(reset,()=>change({action:'reset',part})),'reset'));
      say(tab === 'screens' ? '' : tab === 'shortcuts' ? t.shortcutNote : t.hint);
    }
    body.scrollTop = top;
    const focus = pending ? tools.querySelector('[data-spot="cancel"]') : active && root.querySelector(`[data-spot="${CSS.escape(active)}"]`);
    if (focus) focus.focus({preventScroll:true});
    else if (!root.contains(document.activeElement)) root.querySelector('[aria-selected=true]').focus();
  };
  const listen = async () => {
    if (!root) return;
    const panel = root;
    try {
      const {held, pads} = await ask('/api/game-pads');
      if (panel !== root) return;
      if (JSON.stringify(names) !== JSON.stringify(pads)) {
        names = pads;
        draw();
      }
      root.querySelectorAll('[data-input]').forEach(el => el.classList.toggle('down', !armed && held.includes(el.dataset.input)));
      const fresh = heldBefore && held.find(name => !heldBefore.has(name));
      heldBefore = new Set(held);
      if (fresh && armed?.device === 'pad') submit(fresh);
    } catch { if (panel === root) say(t.failed); }
    if (panel === root) timer = setTimeout(listen, 80);
  };
  const shut = () => {
    if (!root) return;
    clearTimeout(timer);
    disarm();
    root.remove();
    root = null;
    before?.focus?.();
  };
  const open = async (returnFocus = () => document.activeElement) => {
    if (root) return false;
    t = TEXTS[document.documentElement.lang] || TEXTS.en;
    let settings;
    try { settings = await ask('/api/game-settings'); } catch { return false; }
    if (!settings?.model || root) return false;
    const target = returnFocus();
    if (!target) return false;
    data = settings;
    tab = 'pad';
    names = [];
    before = target;
    const close = make('button', {type: 'button', className: 'tm-close', textContent: '×', ariaLabel: t.close});
    close.addEventListener('click', shut);
    root = make('div', {id: 'gamePanel', role: 'dialog', ariaModal: 'true', ariaLabel: t.title, translate: false},
      make('style', {textContent: STYLE}),
      make('div', {className: 'tm-card'}, make('div', {className: 'tm-head'}, make('b', {className: 'tm-title', textContent: t.title}), close),
        make('div',{className:'gp-tabs',role:'tablist',ariaLabel:t.title}),
        make('div',{className:'gp-pads',role:'status',style:'padding:8px 22px;overflow-wrap:anywhere;color:var(--text-dim)'}),
        make('div', {className:'gp-body',id:'gp-content',role:'tabpanel'}),
        make('div',{className:'gp-foot'},make('div',{className:'gp-status',role:'status'}),make('div',{className:'gp-tools gp-device'}))));
    root.addEventListener('pointerdown', event => { if (event.target === root) shut(); });
    document.body.append(root);
    draw('tab-pad');
    heldBefore = null;
    listen();
    return true;
  };
  window.openPklabGamePanel = open;
  const keyCode = event => navigator.platform.startsWith('Linux') && /^Digit[0-9]$/.test(event.code)
    ? event.code.charCodeAt(5) : event.keyCode;
  addEventListener('keydown', event => {
    if (!root) return;
    event.stopImmediatePropagation();
    if (!armed && !pending && event.target.role === 'tab' && ['ArrowLeft','ArrowRight','Home','End'].includes(event.key)) {
      event.preventDefault();
      const tabs = [...root.querySelectorAll('[role=tab]')];
      const index = tabs.indexOf(event.target);
      tabs[event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length-1 : (index+tabs.length+(event.key==='ArrowRight'?1:-1))%tabs.length].click();
    } else if (armed?.device === 'key' && event.key !== 'Escape') {
      event.preventDefault();
      if (event.repeat) return;
      const code = keyCode(event);
      if (event.key.length === 1) {
        try { localStorage.setItem('pklab.keyNames', JSON.stringify({...labels(), [code]: event.key.toUpperCase()})); } catch {}
      }
      submit(code);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      if (!armed && !pending) return shut();
      cancel();
    } else if (event.key === 'Tab') {
      const all = [...root.querySelectorAll('button:not([tabindex="-1"]), input')];
      const [first, last] = [all[0], all.at(-1)];
      const edge = event.shiftKey ? first : last;
      if (document.activeElement === edge || !root.contains(document.activeElement)) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
      }
    } else if (!armed) root.querySelectorAll(`[data-code="${keyCode(event)}"]`).forEach(el=>el.classList.add('down'));
  }, true);
  addEventListener('keyup',event=>root?.querySelectorAll(`[data-code="${keyCode(event)}"]`).forEach(el=>el.classList.remove('down')),true);
  addEventListener('click', event => {
    if (!(event.target instanceof Element) || !event.target.closest('#embeddedMenuBar .dsm-menu-label')) return;
    event.stopImmediatePropagation();
    open();
  }, true);
  const pads = navigator.getGamepads?.bind(navigator);
  if (pads) navigator.getGamepads = () => quiet ? [] : pads();
})();
