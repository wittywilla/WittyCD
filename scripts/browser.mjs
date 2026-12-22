// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

// Opens WittyCD's player in a headless Chrome the way a host does, and uses it as a person would: the
// disc goes in, its tracks are listed, Play asks the stream route for a media address, the keys move
// between tracks and set Repeat and Shuffle, Stop goes back to the start, a program is made, the
// quality is chosen and kept for the person, an administrator finds the album, the disc is handed to
// the app's player and ejected back to its library; a person who isn't an administrator never sees the
// album search, a disc with a problem asks first, and a bridge with no media addresses says so. No
// request may be blocked by the view's content rules and nothing may be said on the console as an
// error. It needs Node 22 or later, Chrome and a built module (npm run build), and nothing from npm:
//
//   node scripts/browser.mjs [screenshots-folder]
//
// Without Chrome it says so and does nothing. The host is made up (scripts/browser-host.mjs). The only
// audio is silence, Chrome runs with --mute-audio, and every media element is muted before it may
// play: nothing is ever heard.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createInterface } from 'node:readline'
import { createServer } from 'node:http'
import { fixtures } from './browser-host.mjs'

const [shots] = process.argv.slice(2)
const module = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const chrome = [
  process.env.CHROME,
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
].find((f) => f && existsSync(f))
if (!chrome) {
  console.log('Chrome is missing, so the page was not tried in a browser. Set CHROME to its program.')
  process.exit(0)
}
assert(existsSync(join(module, 'web/built/player/index.html')), 'build the view first: npm run build')

// Put in every frame before its own scripts. Every media element is muted before it may play, and the
// view gets a stand-in for the SDK's witty.media, which the bridge doesn't have yet: it asks the host
// over call, and the made-up host answers with the address of silence.
const PRELUDE = `(() => {
  const play = HTMLMediaElement.prototype.play
  HTMLMediaElement.prototype.play = function () { this.muted = true; this.volume = 0; return play.call(this) }
  const load = HTMLMediaElement.prototype.load
  HTMLMediaElement.prototype.load = function () { this.muted = true; this.volume = 0; return load.call(this) }
  if (!location.pathname.startsWith('/view/')) return
  Object.defineProperty(Object.prototype, 'media', {
    configurable: true,
    get() {
      if (!(typeof this.call === 'function' && 'hello' in this && 'params' in this) || self.__noMedia) return undefined
      return (operation, args = {}) => this.call('__media', { body: { operation, ...args } })
    },
  })
})()`

const profile = mkdtempSync(join(tmpdir(), 'wittycd-browser-'))
const running = []
const start = (file, args) => {
  const p = spawn(file, args, { stdio: ['ignore', 'pipe', 'pipe'] })
  running.push(p)
  return p
}
/** The first line of a stream that matches. The rest is read too, so the program never waits. */
const line = (stream, re) =>
  new Promise((ok, no) => {
    const late = setTimeout(() => no(new Error(`nothing said ${re}`)), 180_000)
    createInterface({ input: stream }).on('line', (l) => {
      const m = re.exec(l)
      if (m) {
        clearTimeout(late)
        ok(m[1])
      }
    })
  })

let server
try {
  server = createServer(fixtures(module)).listen(0, '127.0.0.1')
  await new Promise((ok) => server.on('listening', ok))
  const page = `http://127.0.0.1:${server.address().port}/`
  const browser = start(chrome, ['--headless=new', '--mute-audio', '--autoplay-policy=no-user-gesture-required', '--no-first-run', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--window-size=1280,900', 'about:blank'])
  const ws = new WebSocket(await line(browser.stderr, /(ws:\S+)/))
  await new Promise((ok, no) => {
    ws.onopen = ok
    ws.onerror = no
  })

  let last = 0
  const waiting = new Map()
  const bad = []
  const frames = new Map()
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, no) => {
      const id = ++last
      waiting.set(id, (m) => (m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result)))
      ws.send(JSON.stringify({ id, method, params, sessionId }))
    })
  const ready = (s) =>
    Promise.all([
      send('Runtime.enable', {}, s),
      send('Log.enable', {}, s),
      send('Page.enable', {}, s).catch(() => {}),
      send('Page.addScriptToEvaluateOnNewDocument', { source: PRELUDE }, s).catch(() => {}),
      send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, s),
    ])
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data)
    if (m.id) {
      waiting.get(m.id)(m)
      return
    }
    const p = m.params
    if (m.method === 'Runtime.exceptionThrown') bad.push(p.exceptionDetails.exception?.description ?? p.exceptionDetails.text)
    if (m.method === 'Log.entryAdded' && p.entry.level === 'error') bad.push(`${p.entry.text} ${p.entry.url ?? ''}`)
    if (m.method === 'Runtime.executionContextCreated' && p.context.auxData?.isDefault) frames.set(p.context.auxData.frameId, { session: m.sessionId, context: p.context.id })
    if (m.method === 'Target.attachedToTarget') ready(p.sessionId).catch(() => {}) // it may be gone already
  }
  const { targetInfos } = await send('Target.getTargets')
  const { sessionId } = await send('Target.attachToTarget', { targetId: targetInfos.find((t) => t.type === 'page').targetId, flatten: true })
  await ready(sessionId)

  const run = async (expression, at = { session: sessionId }) => {
    const r = await send('Runtime.evaluate', { expression, contextId: at.context, awaitPromise: true, returnByValue: true }, at.session)
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text)
    return r.result.value
  }
  let top = ''
  const seen = async () => { let out = ''; for (const [id, at] of frames) out += `[${id === top ? 'page' : 'frame'}] ${(await run('document.body.innerText', at).catch(() => '?')).slice(0, 600)}\n`; return out }
  const until = async (what, f, ms = 15_000) => {
    const end = Date.now() + ms
    for (;;) {
      const v = await f().catch(() => null)
      if (v) return v
      if (Date.now() > end) throw new Error(`it never came: ${what}\n${bad.join('\n')}\n${await seen().catch(() => '')}`)
      await new Promise((r) => setTimeout(r, 100))
    }
  }
  const shot = async (name) => {
    if (!shots) return
    const { data } = await send('Page.captureScreenshot', {}, sessionId)
    writeFileSync(join(shots, `${name}.png`), Buffer.from(data, 'base64'))
  }

  if (shots) mkdirSync(shots, { recursive: true })
  const frameOf = async () => {
    for (const [id, at] of frames) if (id !== top && (await run('location.protocol', at).catch(() => '')) === 'http:' && (await run('!!document.getElementById("root")', at).catch(() => false))) return at
    return null
  }
  const open = async (q = '', ready = '.cdw') => {
    frames.clear()
    await send('Page.navigate', { url: `${page}${q ? `?${q}` : ''}` }, sessionId)
    top = (await send('Page.getFrameTree', {}, sessionId)).frameTree.frame.id
    return until(`the player is there (${q})`, async () => {
      const at = await frameOf()
      return at && (await run(`!!document.querySelector(${JSON.stringify(ready)})`, at)) ? at : null
    })
  }
  const hostLog = async () => JSON.parse(await run('JSON.stringify(window.__log)'))
  const calls = async (name) => (await hostLog()).filter(([o]) => o === name)
  const click = (at, sel) => run(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) throw new Error('no ' + ${JSON.stringify(sel)}); e.click() })()`, at)
  const clickText = (at, tag, t) => run(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(tag)})].find((b) => b.textContent.trim() === ${JSON.stringify(t)} || b.getAttribute('aria-label') === ${JSON.stringify(t)}); if (!e) throw new Error('no ' + ${JSON.stringify(t)}); e.click() })()`, at)
  const key = (at, k) => run(`document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)}, bubbles: true }))`, at)
  const text = (at) => run('document.body.innerText', at)
  const audio = (at) => run('(() => { const a = document.querySelector("audio"); return { muted: a.muted, volume: a.volume, paused: a.paused, src: a.src, t: a.currentTime } })()', at)
  const current = (at) => run('document.querySelector("[aria-current=true] .t b")?.textContent ?? ""', at)

  // The disc goes in: the animation, then the player, with the disc's own look and nothing from outside.
  let view = await open('', '.cdp-insert, .cdw')
  console.log('DEBUG', await run('typeof Object.prototype.media + location.pathname', view))
  assert.equal(await run('origin', view), 'null', 'a view has no origin')
  assert.equal(await run("fetch('/api/getCd', { method: 'POST' }).then(() => 'let in', () => 'refused')", view), 'refused', 'a view reaches nothing itself')
  bad.length = 0 // refused on purpose
  assert.equal(await run("document.querySelectorAll('style, script:not([src])').length", view), 0, 'no inline script or style is in the page')
  await until('the disc has gone in (CD-034)', () => run('!document.querySelector(".cdp-insert") && !!document.querySelector(".cdw")', view), 6000)
  assert.deepEqual((await calls('getCd'))[0].slice(0, 2), ['getCd', { id: '7' }])
  assert.equal((await calls('getMySettings')).length, 1, 'the person’s settings are read')
  assert.deepEqual((await calls('image'))[0], ['image', '7', 'primary', 600], 'the poster comes from the app')
  assert.equal(await run('getComputedStyle(document.body).backgroundColor', view), 'rgb(18, 19, 24)', 'the page brings its own look')
  await until('the display says READY (CD-048)', async () => /READY/.test(await text(view)))
  let t = await text(view)
  for (const s of ['Sample disc', 'Hidden track', 'Before track 1, where most players never look', 'First song', 'Fourth song', 'Not played: this is the disc’s data', '4 tracks', 'TOTAL', 'Choose from 2 matches'])
    assert.ok(t.includes(s), `the page shows “${s}”`)
  assert.equal(await run('document.querySelectorAll(".cdp-row:disabled").length', view), 1, 'only the data track can’t be pressed')
  assert.equal((await calls('media')).length, 0, 'nothing is asked of the stream before Play')
  await shot('ready')

  // Play: a media address of the stream route, lossless, muted here.
  await click(view, '.cdp-key.play')
  await until('the stream is asked for (CD-028)', async () => (await calls('media')).length > 0)
  const [, op, path, q] = (await calls('media'))[0]
  assert.equal(op, 'cdStream')
  assert.deepEqual(path, { id: '7' })
  assert.ok(['flac', 'wav'].includes(q.format), `a lossless format (${q.format}) (CD-035)`)
  await until('it plays', async () => { const a = await audio(view); return !a.paused && a.t > 0 })
  const a = await audio(view)
  assert.ok(a.muted && a.volume === 0, 'the element is muted')
  assert.match(await text(view), /ELAPSED/)
  assert.equal(await current(view), 'First song')
  assert.equal(await run('document.querySelector(".cdp-key.play").getAttribute("aria-label")', view), 'Pause')
  assert.match(await run('document.querySelector("[role=status][aria-live=polite]").textContent', view), /^Track 1: First song by Sample artist$|^Track 1: First song$/, 'the live region reads the track (CD-054)')
  assert.match(await run('document.querySelector(".cdp-seek").getAttribute("aria-valuetext")', view), /^\d+ minutes? \d+ seconds?$|^\d+ seconds?$/, 'the seek bar speaks its time (CD-047)')
  await shot('playing')

  // The keys (CD-040 to CD-042).
  await key(view, 'n')
  await until('N goes to the next track', async () => (await current(view)) === 'Second song')
  await key(view, 'PageDown')
  await until('PageDown goes on too', async () => (await current(view)) === 'Third song')
  assert.match(await text(view), /PRE/, 'pre-emphasis is marked')
  assert.match(await run('document.querySelector("[role=status][aria-live=polite]").textContent', view), /^Track 3: Third song by A guest$/)
  await key(view, 'ChannelUp')
  await until('a remote’s channel key goes back', async () => (await current(view)) === 'Second song')
  assert.ok(await run('[...document.querySelectorAll(".cdp-mode")].some((b) => b.textContent === "Index +")', view), 'a track with indexes gets Index − and +')
  await key(view, 'r')
  await until('R repeats the disc (CD-037)', () => run('document.querySelector("[aria-label^=\'Repeat:\']").getAttribute("aria-label") === "Repeat: the whole disc"', view))
  await key(view, 'r')
  await until('then this track', () => run('document.querySelector("[aria-label^=\'Repeat:\']").getAttribute("aria-label") === "Repeat: this track"', view))
  await until('one track loops in its own stream (CD-053)', async () => (await calls('media')).some(([, , , q]) => q.tracks === '2' && Number(q.loops) > 1))
  await key(view, 'r')
  await until('then off', () => run('document.querySelector("[aria-label^=\'Repeat:\']").getAttribute("aria-label") === "Repeat: off"', view))
  await key(view, 'h')
  await until('H shuffles (CD-038)', () => run('document.querySelector("button[aria-pressed=true]")?.textContent === "Shuffle"', view))
  await until('the shuffle starts with the track playing', async () => (await calls('media')).some(([, , , q]) => /^2,/.test(q.tracks ?? '') && q.tracks.split(',').length === 4))
  await key(view, 'h')
  await key(view, 's')
  await until('S stops at the start (CD-040)', async () => /TOTAL/.test(await text(view)) && (await audio(view)).paused)

  // The time cycles (CD-044).
  await key(view, ' ')
  await until('Space plays again', async () => !(await audio(view)).paused)
  const label = () => run('document.querySelector(".d-time small").textContent', view)
  await until('elapsed', async () => (await label()) === 'ELAPSED')
  await click(view, '.d-time')
  assert.equal(await label(), 'REMAIN')
  await click(view, '.d-time')
  assert.equal(await label(), 'DISC LEFT')
  await click(view, '.d-time')
  assert.equal(await label(), 'ELAPSED')

  // A program (CD-039).
  await clickText(view, 'button', 'Program')
  await until('the program opens', () => run('!!document.querySelector(".cdp-program")', view))
  await click(view, 'button[aria-label="Add Fourth song to the program"]')
  await click(view, 'button[aria-label="Add First song to the program"]')
  await until('it plays in that order', async () => (await calls('media')).some(([, , , q]) => q.tracks === '4,1'))
  assert.equal(await run('[...document.querySelectorAll(".cdp-row .p")].map((e) => e.textContent).join()', view), '2,PRE,1', 'each chosen track shows its place in the order')
  await click(view, 'button[aria-label="Remove Fourth song from the program"]')
  await until('one comes out', async () => (await calls('media')).some(([, , , q]) => q.tracks === '1'))
  await clickText(view, 'button', 'Clear')
  await clickText(view, 'button', 'Done')
  await until('the program closes', () => run('!document.querySelector(".cdp-program")', view))
  await shot('program')

  // About this disc, and the sound quality kept for the person (CD-035, CD-049).
  await clickText(view, 'button', 'About this disc')
  await until('the details open', () => run('!!document.querySelector(".cdp-details select")', view))
  assert.deepEqual(JSON.parse(await run('JSON.stringify([...document.querySelectorAll(".cdp-details option")].map((o) => o.textContent))', view)),
    ['Automatic: lossless, compressed if the connection struggles', 'Always lossless'], 'no compressed choice when the disc offers none')
  await run('(() => { const s = document.querySelector(".cdp-details select"); s.value = "lossless"; s.dispatchEvent(new Event("change", { bubbles: true })) })()', view)
  await until('the choice is kept', async () => (await calls('putMySettings')).some(([, , , b]) => b?.values?.quality === 'lossless'))
  await clickText(view, 'button', 'About this disc')

  // The administrator finds the album (CD-050).
  await clickText(view, 'button', 'Choose from 2 matches')
  await until('the matches are there', async () => /Which album is this\?/.test(await text(view)) && (await run('document.querySelectorAll(".cdp-match").length', view)) === 2)
  t = await text(view)
  for (const s of ['Chosen album', '2001 · GB · Sample label · disc 1 of 2 · 4 tracks · 0123456789012', 'Close match: its track lengths are similar, but it isn’t listed as this exact disc.', 'Album data from MusicBrainz (CC0). Covers from the Cover Art Archive.'])
    assert.ok(t.includes(s), `the dialog shows “${s}”`)
  assert.ok((await calls('media')).some(([, o]) => o === 'cdCover'), 'the cover comes from a media address')
  await clickText(view, '.cdp-link', 'Show tracks')
  await until('the tracks show', async () => /Song 3/.test(await text(view)))
  await shot('identify')
  await clickText(view, 'button', 'This one')
  await until('the album is used', async () => /Chosen album/.test(await run('document.querySelector(".cdw-side h1").textContent', view)) && !(await run('!!document.querySelector("[role=dialog]")', view)))
  assert.deepEqual((await calls('identifyCd'))[0].slice(1), [{ id: '7' }, null, { releaseId: 'release-1' }])
  await clickText(view, 'button', 'Change album')
  await until('the names of the disc can come back', () => run('[...document.querySelectorAll("button")].some((b) => b.textContent === "Use the disc’s own names")', view))
  await clickText(view, 'button', 'Close')

  // Handing the disc to the app's player, then eject (CD-045, CD-051).
  await clickText(view, 'button', ' Play on another device'.trim())
  await until('the app is asked to play it', async () => (await calls('play')).length === 1)
  assert.equal((await calls('play'))[0][1].item, '7')
  await click(view, 'button[aria-label="Eject"]')
  await until('eject goes back to the library', async () => (await calls('navigate')).length === 1)
  assert.deepEqual((await calls('navigate'))[0][1], { library: '2' })
  assert.ok((await audio(view)).paused, 'and stops the music')

  // Someone who isn't an administrator: no album search.
  view = await open('person=sam')
  await until('their player is ready', async () => /READY/.test(await text(view)))
  assert.ok(!/Find this album|Change album|Choose from/.test(await text(view)), 'no album search')
  assert.equal((await calls('cdMatches')).length, 0)

  // A disc with a problem asks first (CD-046).
  view = await open('disc=odd', '.cdp-empty')
  assert.match(await text(view), /This disc may hold data rather than music\./)
  await clickText(view, 'button', 'Play it anyway')
  await until('it can be played anyway', () => run('!!document.querySelector(".cdw")', view), 6000)

  // A bridge with no media addresses: Play says it can't, instead of failing oddly.
  await send('Page.addScriptToEvaluateOnNewDocument', { source: 'self.__noMedia = true' }, sessionId)
  for (const [, at] of frames) if (at.session !== sessionId) await send('Page.addScriptToEvaluateOnNewDocument', { source: 'self.__noMedia = true' }, at.session).catch(() => {})
  view = await open()
  await until('ready', async () => /READY/.test(await text(view)), 6000)
  await click(view, '.cdp-key.play')
  await until('it says why it can’t play', async () => /This app can’t play discs in this view yet/.test(await text(view)))
  assert.equal(await run('document.querySelector("audio").getAttribute("src")', view), null, 'and has nothing to play')

  assert.ok(!(await run('[...document.querySelectorAll("audio, video")].some((m) => !m.muted && !m.paused)', view)), 'nothing was ever heard')
  assert.deepEqual(bad, [], 'the page loads without an error or a blocked request')
  console.log('WittyCD player works')
} finally {
  server?.close()
  for (const p of running) p.kill('SIGINT')
  await Promise.all(running.map((p) => p.exitCode ?? p.signalCode ?? new Promise((r) => p.on('exit', r))))
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 })
}
