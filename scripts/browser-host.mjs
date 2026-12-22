// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The made-up host scripts/browser.mjs uses: serves a page that holds the view in a sandboxed frame
// and answers the view bridge, serves the built view under the content rules a host gives a view,
// and answers the module's routes (api.json) with a made-up disc. The Rust tests prove the routes
// themselves; this proves the page. The only audio it serves is silence, and nothing plays it aloud.
import { existsSync, readFileSync } from 'node:fs'
import { extname, join } from 'node:path'

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' }

const HOST_PAGE = `<!doctype html><meta charset="utf-8"><title>host</title>
<style>html,body,iframe{margin:0;width:100%;height:100%;border:0}</style>
<iframe id="v" sandbox="allow-scripts"></iframe>
<script src="/host.js"></script>`

// The host's side of the bridge. window.__log has what the view asked. ?person=sam is someone who
// isn't an administrator, ?disc=odd a disc with a problem, and ?media=0 a bridge with no media addresses.
const HOST_JS = `
const query = new URLSearchParams(location.search)
const sam = query.get('person') === 'sam'
const disc = query.get('disc') || '7'
const frame = document.getElementById('v')
window.__log = []
const poster = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#468"/></svg>')
const answers = {
  hello: () => ({ api: '7.0', module: 'wittycd', view: 'player', params: { item: disc }, person: { name: sam ? 'Sam' : 'Alex', admin: !sam }, platform: 'web', theme: { mode: 'dark', tokens: {} }, locale: 'en' }),
  call: async (p) => {
    // The SDK's witty.media, until the bridge has it: browser.mjs gives the view a stand-in that asks over call.
    if (p.operation === '__media') {
      const m = p.body
      window.__log.push(['media', m.operation, m.path ?? null, m.query ?? null])
      if (m.operation === 'cdCover') return { url: poster }
      return { url: location.origin + '/media/silence.wav?' + new URLSearchParams(m.query ?? {}) }
    }
    window.__log.push([p.operation, p.path ?? null, p.query ?? null, p.body ?? null])
    const r = await fetch('/api/' + p.operation + '?person=' + (sam ? 'sam' : 'alex') + '&disc=' + disc, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(p) })
    const j = await r.json()
    if (!r.ok) throw { code: -32000, message: j.title || 'failed', data: j }
    return j
  },
  image: (p) => { window.__log.push(['image', p.item, p.kind ?? null, p.width ?? null]); return { url: poster } },
  navigate: (p) => { window.__log.push(['navigate', p]); return {} },
  play: (p) => { window.__log.push(['play', p]); return {} },
  notify: (p) => { window.__log.push(['notify', p.text]); return {} },
  resize: () => ({}), close: (p) => { window.__log.push(['close', p ?? null]); return {} }, theme: () => ({ mode: 'dark', tokens: {} }), save: () => ({ saved: false }),
}
frame.addEventListener('load', () => {
  const { port1, port2 } = new MessageChannel()
  port1.onmessage = async ({ data: m }) => {
    if (!m.method || m.id === undefined) return
    try { port1.postMessage({ jsonrpc: '2.0', id: m.id, result: await answers[m.method](m.params) }) }
    catch (e) { port1.postMessage({ jsonrpc: '2.0', id: m.id, error: e && e.message !== undefined ? e : { code: -32000, message: String(e) } }) }
  }
  frame.contentWindow.postMessage({ witty: 7 }, '*', [port2])
})
frame.src = '/view/player/index.html'
`

/** Silence: 60 seconds of 8-bit mono WAV, all at the middle level. The player counts time, not samples. */
function silence() {
  const rate = 8000, n = rate * 60
  const b = Buffer.alloc(44 + n, 128)
  b.write('RIFF', 0); b.writeUInt32LE(36 + n, 4); b.write('WAVE', 8); b.write('fmt ', 12)
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22); b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate, 28)
  b.writeUInt16LE(1, 32); b.writeUInt16LE(8, 34); b.write('data', 36); b.writeUInt32LE(n, 40)
  return b
}

const track = (number, title, pregap, start, end, extra = {}) => ({ number, title, audio: true, pregap, start, end, indexes: [], preEmphasis: false, ...extra })

/** The made-up disc: four tracks of music, one of them with pre-emphasis and an index 2, then data. */
function discOf(id, named) {
  const odd = id === 'odd'
  return {
    id, libraryId: 2, title: named ? 'Chosen album' : 'Sample disc', artist: 'Sample artist', year: 2001, poster: '', format: 'cue', discId: 'sample-disc-id', cddbId: '1a2b3c4d',
    toc: '', sizeBytes: 600 * 2 ** 20, sessions: 1, samples: 4500 * 588, durationSec: 60, positionSec: 0, hiddenTrack: true, hasGraphics: false,
    warnings: odd ? [{ code: 'not-audio', message: 'This disc may hold data rather than music.' }] : [{ code: 'data-track', message: 'The last track is data, and isn’t played.' }],
    problem: odd ? 'not-audio' : undefined,
    formats: ['flac', 'wav', 'pcm'], suggested: 'flac', insertEffect: true, insertSound: true, lookup: named ? 'matched' : 'ask', matches: 2, source: named ? 'musicbrainz' : 'sheet',
    ...(named && { releaseId: 'release-1', attribution: 'Album data from MusicBrainz (CC0).' }),
    tracks: [
      track(1, 'First song', 0, 300, 1200),
      track(2, 'Second song', 1200, 1275, 2400, { indexes: [{ number: 2, lba: 1800 }] }),
      track(3, 'Third song', 2400, 2400, 3300, { preEmphasis: true, artist: 'A guest' }),
      track(4, 'Fourth song', 3300, 3300, 4200),
      { ...track(5, 'Data', 4200, 4200, 4500), audio: false },
    ],
  }
}

/** The request handler of the made-up host. */
export function fixtures(module) {
  const wav = silence()
  const named = new Set()
  const settings = new Map()
  return (req, res) => {
    const url = new URL(req.url, 'http://x')
    const send = (code, type, body, extra = {}) => { res.writeHead(code, { 'content-type': type, 'cache-control': 'no-store', ...extra }); res.end(body) }
    const json = (o, code = 200) => send(code, 'application/json', JSON.stringify(o))
    if (url.pathname === '/favicon.ico') return send(204, 'text/plain', '')
    if (url.pathname === '/') return send(200, 'text/html', HOST_PAGE)
    if (url.pathname === '/host.js') return send(200, 'text/javascript', HOST_JS)
    if (url.pathname === '/media/silence.wav') return send(200, 'audio/wav', wav, { 'accept-ranges': 'none' })
    if (url.pathname.startsWith('/view/')) {
      const [, , name, ...rest] = url.pathname.split('/')
      const file = join(module, 'web/built', name, rest.join('/') || 'index.html')
      if (!existsSync(file)) return send(404, 'text/plain', 'no')
      // What a host gives a view: nothing, except its own files, and (the SDK's to settle) the host's media addresses.
      const csp = `sandbox allow-scripts; default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src http://${req.headers.host}; font-src 'self'; base-uri 'none'; form-action 'none'`
      return send(200, TYPES[extname(file)] || 'application/octet-stream', readFileSync(file), { 'content-security-policy': csp, 'access-control-allow-origin': '*' })
    }
    const op = /^\/api\/(\w+)$/.exec(url.pathname)
    if (!op) return send(404, 'text/plain', 'no')
    let body = ''
    req.on('data', (c) => (body += c))
    req.on('end', () => {
      const admin = url.searchParams.get('person') !== 'sam'
      const person = url.searchParams.get('person')
      const { path = {}, body: b } = body ? JSON.parse(body) : {}
      const denied = () => json({ title: 'Only for administrators', status: 403, code: 'WM4004' }, 403)
      switch (op[1]) {
        case 'getCd': return json(discOf(path.id, named.has(path.id)))
        case 'getMySettings': return json({ values: { quality: 'auto', insertEffect: true, insertSound: false, ...settings.get(person) } })
        case 'saveCdPosition': return send(204, 'text/plain', '')
        case 'putMySettings': settings.set(person, { ...settings.get(person), ...b.values }); return json({ values: settings.get(person) })
        case 'cdGraphics': return json({ from: 0, sectors: 0, data: '' })
        case 'cdCompressed': return json({ title: 'This disc has no compressed audio', status: 404, code: 'WM3001' }, 404)
        case 'cdMatches':
          if (!admin) return denied()
          return json({ itemId: path.id, discId: 'sample-disc-id', attribution: 'Album data from MusicBrainz (CC0).', matches: [
            { releaseId: 'release-1', title: 'Chosen album', artist: 'Sample artist', date: '2001-05-01', country: 'GB', label: 'Sample label', barcode: '0123456789012', disc: 1, discs: 2, exact: true, hasCover: true, url: '', tracks: [1, 2, 3, 4].map((n) => ({ number: n, title: `Song ${n}` })) },
            { releaseId: 'release-2', title: 'Another album', artist: 'Sample artist', date: '2003', disc: 1, discs: 1, exact: false, hasCover: false, url: '', tracks: [1, 2, 3, 4].map((n) => ({ number: n, title: `Tune ${n}` })) },
          ] })
        case 'identifyCd':
          if (!admin) return denied()
          if (b?.releaseId) named.add(path.id); else named.delete(path.id)
          return json(discOf(path.id, !!b?.releaseId))
        default: return json({ title: `no route ${op[1]}`, status: 404, code: 'WM3001' }, 404)
      }
    })
  }
}
