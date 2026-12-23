'use strict';
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const path = require('path');
const tls = require('tls');

const ACCEPT_MS = 5 * 60 * 1000;
const REASONS = {
  204: 'aucun fichier accepté', 401: 'code PIN demandé', 403: 'refusé', 409: 'autre transfert en cours',
  422: 'fichier abîmé pendant le transfert', 429: 'trop de demandes',
};

function settings() {
  const raw = JSON.parse(fs.readFileSync(path.join(process.env.APPDATA, 'LocalSend', 'settings.json'), 'utf8'));
  const favorites = (raw['flutter.ls_favorites'] || []).map((f) => JSON.parse(f));
  if (favorites.length !== 1) throw new Error(`il faut exactement un favori dans LocalSend, trouvé : ${favorites.length}`);
  return {
    alias: raw['flutter.ls_alias'],
    identity: JSON.parse(raw['flutter.ls_security_context']),
    target: favorites[0],
  };
}

function connect(cfg, ip, timeout) {
  return new Promise((resolve, reject) => {
    const socket = tls.connect({
      host: ip, port: cfg.target.port, key: cfg.identity.privateKey, cert: cfg.identity.certificate,
      rejectUnauthorized: false,
    });
    const timer = setTimeout(() => socket.destroy(new Error('pas de réponse')), timeout);
    socket.once('error', (e) => { clearTimeout(timer); reject(e); });
    socket.once('secureConnect', () => {
      clearTimeout(timer);
      const cert = socket.getPeerCertificate();
      const seen = cert.raw ? crypto.createHash('sha256').update(cert.raw).digest('hex') : '';
      if (seen.toUpperCase() !== cfg.target.fingerprint.toUpperCase()) {
        socket.destroy();
        reject(new Error('empreinte différente du favori'));
        return;
      }
      resolve(socket);
    });
  });
}

async function locate(cfg) {
  const known = cfg.target.ip;
  try {
    (await connect(cfg, known, 8000)).destroy();
    return known;
  } catch (first) {
    const base = known.split('.').slice(0, 3).join('.');
    const others = Array.from({ length: 254 }, (_, i) => `${base}.${i + 1}`).filter((ip) => ip !== known);
    try {
      return await Promise.any(others.map(async (ip) => {
        (await connect(cfg, ip, 5000)).destroy();
        return ip;
      }));
    } catch {
      throw new Error(`« ${cfg.target.alias} » introuvable (${first.message}) : ouvrir LocalSend sur l'ordi principal`);
    }
  }
}

async function post(cfg, ip, route, headers, body, idle) {
  const socket = await connect(cfg, ip, 8000);
  return new Promise((resolve, reject) => {
    const req = http.request({
      method: 'POST', path: `/api/localsend/v2/${route}`, createConnection: () => socket,
      headers: { Host: `${ip}:${cfg.target.port}`, Connection: 'close', ...headers },
    }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('error', reject);
      res.on('end', () => resolve({ status: res.statusCode, text: Buffer.concat(chunks).toString('utf8') }));
    });
    req.setTimeout(idle, () => req.destroy(new Error('délai dépassé')));
    req.on('error', reject);
    if (Buffer.isBuffer(body)) {
      req.end(body);
    } else {
      body.on('error', (e) => req.destroy(e));
      body.pipe(req);
    }
  });
}

function check(step, res) {
  if (res.status !== 200) throw new Error(`${step} : ${REASONS[res.status] || 'erreur'} (HTTP ${res.status})`);
}

async function sha256(file) {
  const hash = crypto.createHash('sha256');
  for await (const chunk of fs.createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

async function main() {
  const file = process.argv[2];
  if (!file || process.argv.length !== 3) throw new Error('usage : node C:\\pkmn\\envoi_exe.js <chemin de l\'exe>');
  const stat = fs.statSync(file);
  if (!stat.isFile() || !stat.size) throw new Error('fichier absent ou vide');
  const cfg = settings();
  const digest = await sha256(file);
  const ip = await locate(cfg);
  const id = crypto.randomUUID();
  const info = {
    alias: cfg.alias, version: '2.0', deviceModel: 'Windows', deviceType: 'desktop',
    fingerprint: cfg.identity.certificateHash, port: 53317, protocol: 'https', download: false,
  };
  const meta = Buffer.from(JSON.stringify({
    info,
    files: { [id]: { id, fileName: path.basename(file), size: stat.size, fileType: 'application/octet-stream', sha256: digest } },
  }));
  const prepared = await post(cfg, ip, 'prepare-upload',
    { 'Content-Type': 'application/json', 'Content-Length': meta.length }, meta, ACCEPT_MS);
  check('demande', prepared);
  const session = JSON.parse(prepared.text);
  const token = session.files[id];
  if (!token) throw new Error('fichier refusé');
  const query = new URLSearchParams({ sessionId: session.sessionId, fileId: id, token });
  try {
    check('envoi', await post(cfg, ip, `upload?${query}`,
      { 'Content-Type': 'application/octet-stream', 'Content-Length': stat.size }, fs.createReadStream(file), 120000));
  } catch (e) {
    await post(cfg, ip, `cancel?${new URLSearchParams({ sessionId: session.sessionId })}`,
      { 'Content-Length': 0 }, Buffer.alloc(0), 8000).catch(() => {});
    throw e;
  }
  console.log(`ENVOYÉ : ${path.basename(file)} (${stat.size} octets, sha256 ${digest.slice(0, 12)}) -> ${cfg.target.alias}`);
}

main().catch((e) => {
  console.error('ÉCHEC envoi :', e.message);
  process.exitCode = 1;
});
