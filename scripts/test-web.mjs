// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The CD player (the view "player"), checked without a browser:
//  - witty.json's view is the one the build makes, in the folder it names, and that folder holds a page
//    that runs under a view's strict content rules: one module script, one stylesheet, no inline
//    script or style, and nothing loaded from outside;
//  - every route the page calls (witty.call) or asks an address of (witty.media) is one api.json
//    documents, for a signed-in person, and for an administrator where it chooses the album;
//  - the page reaches nothing but the bridge, and only src/host.ts talks to it;
//  - src/witty.js is the SDK's bridge;
//  - the settings the page reads are the ones settings.json declares for each person;
//  - every control, key and label of the old CD player is on the page.
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { buildViews, views } from './build.mjs'

const root = resolve(fileURLToPath(new URL('..', import.meta.url)))
const read = (f) => readFileSync(join(root, f), 'utf8')
const json = (f) => JSON.parse(read(f))
const sources = readdirSync(join(root, 'src')).filter((f) => /\.(tsx?|js)$/.test(f))
const page = sources.filter((f) => f !== 'witty.js').map((f) => read(`src/${f}`)).join('\n')

test('witty.json declares the view the build makes, and the page holds nothing a view may not load', async () => {
  const manifest = json('witty.json')
  assert.deepEqual(Object.keys(manifest.views), Object.keys(views))
  const out = mkdtempSync(join(tmpdir(), 'wittycd-'))
  try {
    await buildViews(out)
    const v = manifest.views.player
    assert.equal(v.root, 'web/built/player')
    assert.equal(v.title, views.player.title)
    assert.equal(typeof v.fallback, 'string', 'apps without web views get an SDUI page')
    assert.deepEqual(readdirSync(join(out, 'player')).sort(), ['app.css', 'app.js', 'index.html'])
    const html = readFileSync(join(out, 'player/index.html'), 'utf8')
    assert.deepEqual([...html.matchAll(/<script\b[^>]*>/g)].map((m) => m[0]), ['<script type="module" src="./app.js">'], 'one module script')
    assert.ok(!/<script[^>]*>\s*[^<\s]/.test(html), 'no inline script')
    assert.ok(!/<style|\sstyle=|\son\w+=/i.test(html), 'no inline style or handler')
    assert.ok(!/(?:src|href)=["']?(?:https?:)?\/\//.test(html), 'nothing from outside')
    const css = readFileSync(join(out, 'player/app.css'), 'utf8')
    assert.ok(!/url\(\s*["']?(?:https?:)?\/\//.test(css) && !/@import/.test(css), 'the stylesheet loads nothing from outside')
    assert.ok(statSync(join(out, 'player/app.js')).size < 600 * 1024, 'the page stays small')
  } finally {
    rmSync(out, { recursive: true, force: true })
  }
})

test('the view is the player of audio CDs, and plays on in the app’s own player', () => {
  const manifest = json('witty.json')
  const players = manifest.extends?.players ?? []
  assert.ok(players.some((p) => p.view === 'player' && p.mediaKinds.includes('cd') && p.stream === 'cdStream'), 'extends.players has the view for cd, and the app’s player streams cdStream')
  assert.match(page, /addEventListener\('pagehide'/, 'leaving the view hands the disc over')
  assert.match(page, /playInApp\([^)]*discPlace\(/, 'at its place on the whole disc')
})

test('every route the page calls is one api.json documents, for the right people, with the parameters it sends', () => {
  const api = json('api.json')
  const documented = new Map()
  for (const [path, item] of Object.entries(api.paths)) for (const op of Object.values(item)) documented.set(op.operationId, { path, op })
  const used = new Set()
  for (const m of page.matchAll(/\b(?:call|media)\(\s*'(\w+)'/g)) used.add(m[1])
  assert.deepEqual([...used].sort(), ['cdCompressed', 'cdCover', 'cdGraphics', 'cdMatches', 'cdStream', 'getCd', 'getMySettings', 'identifyCd', 'putMySettings', 'saveCdPosition'])
  const admin = ['cdMatches', 'identifyCd']
  for (const name of used) assert.equal(documented.get(name)?.op['x-witty-auth'], admin.includes(name) ? 'admin' : 'user', name)
  const params = (id) => (documented.get(id).op.parameters ?? []).filter((p) => p.in === 'query').map((p) => p.name).sort()
  for (const q of ['tracks', 'loops', 'format', 'start']) assert.ok(params('cdStream').includes(q), `cdStream takes ${q}`)
  for (const q of ['from', 'sectors', 'encoding']) assert.ok(params('cdGraphics').includes(q), `cdGraphics takes ${q}`)
  assert.ok(params('cdCover').includes('release'))
  assert.equal(documented.get('cdStream').path, '/cds/{item}/stream', 'the app’s player fills only a parameter named item')
  for (const id of ['getCd', 'saveCdPosition', 'cdCompressed', 'cdGraphics', 'cdMatches', 'identifyCd', 'cdCover']) assert.match(documented.get(id).path, /^\/cds\/\{id\}/, id)
  assert.ok(documented.get('identifyCd').op.requestBody, 'identify takes the release in its body')
  assert.ok(documented.get('putMySettings').op.requestBody)
})

test('the page reaches nothing but the bridge, and only host.ts talks to it', () => {
  for (const f of sources.filter((f) => f !== 'witty.js')) {
    const text = read(`src/${f}`)
    assert.ok(!/\bfetch\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|localStorage|sessionStorage|indexedDB|document\.cookie|createObjectURL|\.download\b|window\.open/.test(text), `src/${f} makes no request, keeps nothing and downloads nothing itself`)
    assert.ok(!/@wms\/app|react-router/.test(text), `src/${f} needs nothing of the app's own code`)
    if (f !== 'host.ts') assert.ok(!/witty\.js\b|\bwitty\.(?!json)/.test(text), `src/${f} leaves the bridge to host.ts`)
  }
  assert.match(read('src/host.ts'), /from '\.\/witty\.js'/)
  assert.ok(!/@import|url\(\s*["']?(?:https?:)?\/\//.test(read('src/player.css')))
})

test('src/witty.js is the SDK bridge', () => {
  const bridge = read('src/witty.js')
  assert.ok(/params:\s*hello\.params/.test(bridge) && /ask\('image'/.test(bridge) && /ask\('play'/.test(bridge), 'a bridge with witty.params, image and play')
})

test('the settings the page reads are the ones settings.json declares, each for the person', () => {
  const settings = json('settings.json')
  const text = read('src/host.ts')
  for (const k of ['quality', 'insertEffect', 'insertSound']) {
    assert.ok(settings.properties[k], `settings.json has ${k}`)
    assert.equal(settings.properties[k]['x-witty-scope'], 'person', k)
    assert.match(text, new RegExp(`\\b${k}\\b`), `${k} is read`)
  }
  assert.deepEqual(settings.properties.quality.oneOf.map((c) => c.const), ['auto', 'lossless', 'compressed'])
})

test('every control, key and label of the old CD player is on the page (CD-036 to CD-054)', () => {
  const labels = [
    // CD-036 the track list
    'Not played: this is the disc’s data', 'Hidden track', 'Before track 1, where most players never look', 'Place in the order', 'This track has pre-emphasis, which is being corrected', 'aria-current', 'cdp-eq',
    // CD-037 to CD-039
    'Shuffle', 'Program', 'Choose your own order', 'Clear', 'Done', 'to the program', 'from the program',
    'Plays in this order, without gaps between neighbouring tracks of the disc.', 'Add tracks with the plus buttons below to choose your own order.',
    // CD-040 to CD-043
    'Previous track', 'Back 10 seconds', 'Play or pause', 'Forward 10 seconds', 'Next track', 'Eject', 'Stop: back to the start of the disc', 'Index −', 'Index +', 'Previous index', 'Next index',
    // CD-044 time
    'Change what the time shows', 'TRACKS', 'INDEX',
    // CD-035 quality
    'Sound quality', 'Automatic: lossless, compressed if the connection struggles', 'Always lossless', 'Always compressed, to save data',
    'This connection is slow, so the disc has switched to compressed audio',
    // CD-046 to CD-049
    'Pictures', 'Position in this track', 'This disc can’t be played', 'Play it anyway', 'This disc may not sound like music.', 'About this disc', 'aria-expanded', 'Play on another device',
    // CD-050
    'Which album is this?', 'Show tracks', 'Hide tracks', 'This one', 'Use the disc’s own names', 'Close match: its track lengths are similar, but it isn’t listed as this exact disc.',
    'Nobody has told MusicBrainz about this disc yet, so it keeps the names it came with.', 'Album data from MusicBrainz (CC0). Covers from the Cover Art Archive.',
    // CD-054
    'aria-live="polite"',
    // the key help
    '<kbd>Space</kbd> play or pause',
  ]
  for (const l of labels) assert.ok(page.includes(l), `the page has “${l}”`)
  for (const k of ['RPT', 'RPT 1', 'SHUF', 'PROG', 'PRE', 'LOSSLESS', 'AAC']) assert.ok(page.includes(`'${k}')`), `the display has the flag ${k}`)
  for (const s of ['e', 'Space', 's', 'p', 'j', 'l', 'n']) assert.ok(page.includes(`aria-keyshortcuts="${s}"`), `a button says its key ${s}`)
})
