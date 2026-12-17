// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The bridge as the player uses it (src/host.ts): which operation each thing asks, with what, and that
// a bridge without media addresses (before the SDK has them) says so instead of failing oddly.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { hostOf } from '../src/host.ts'

function bridge(extra = {}) {
  const calls = []
  const b = {
    hello: { person: { name: 'Alex', admin: true }, platform: 'web' },
    params: { item: '7', play: '1', track: '3' },
    calls,
    call: async (op, args) => {
      calls.push([op, args])
      if (op === 'getMySettings') return { values: { quality: 'compressed' } }
      if (op === 'cdGraphics') return { from: 0, sectors: 1, data: Buffer.from([1, 2, 3]).toString('base64') }
      if (op === 'cdMatches') return { matches: [{ releaseId: 'r' }] }
      if (op === 'cdCompressed') return { url: 'https://host/hls.m3u8' }
      return {}
    },
    image: async (item, o) => { calls.push(['image', item, o]); return { url: 'https://host/poster' } },
    navigate: async (to) => calls.push(['navigate', to]),
    play: async (item, pos) => calls.push(['play', item, pos]),
    notify: async (t) => calls.push(['notify', t]),
    close: async () => {},
    on: () => () => {},
    ...extra,
  }
  return b
}

test('what opened the view, and who is looking', () => {
  const h = hostOf(bridge())
  assert.deepEqual(h.params, { item: '7', play: true, track: 3 })
  assert.equal(h.admin, true)
  assert.equal(h.tv, false)
  assert.equal(hostOf(bridge({ hello: { person: { admin: false }, platform: 'tvos' }, params: {} })).tv, true)
  assert.deepEqual(hostOf(bridge({ params: {} })).params, { item: '', play: false, track: undefined })
})

test('each part asks its own route, with its id in the path', async () => {
  const b = bridge()
  const h = hostOf(b)
  await h.disc(7)
  await h.matches('7')
  await h.identify('7', 'r')
  assert.deepEqual([...(await h.graphics('7', 150, 1000))], [1, 2, 3])
  assert.equal(await h.compressed('7', { tracks: [2], loops: 8 }), 'https://host/hls.m3u8')
  assert.deepEqual(await h.settings(), { quality: 'compressed', insertEffect: true, insertSound: true }, 'the defaults fill in what isn’t set')
  await h.saveSettings({ quality: 'lossless' })
  await h.library(2)
  await h.playInApp('7', -3)
  assert.equal(await h.poster('7'), 'https://host/poster')
  assert.deepEqual(b.calls, [
    ['getCd', { path: { id: '7' } }],
    ['cdMatches', { path: { id: '7' } }],
    ['identifyCd', { path: { id: '7' }, body: { releaseId: 'r' } }],
    ['cdGraphics', { path: { id: '7' }, query: { from: '150', sectors: '1000', encoding: 'base64' } }],
    ['cdCompressed', { path: { id: '7' }, body: { tracks: [2], loops: 8 } }],
    ['getMySettings', undefined],
    ['putMySettings', { body: { values: { quality: 'lossless' } } }],
    ['navigate', { library: '2' }],
    ['play', '7', 0],
    ['image', '7', { kind: 'primary', width: 600 }],
  ])
})

test('the stream and covers come from media addresses, and a bridge without them says so', async () => {
  const asked = []
  const h = hostOf(bridge({ media: async (op, args) => { asked.push([op, args]); return { url: `https://host/${op}` } } }))
  assert.equal(h.canStream, true)
  assert.equal(await h.stream('7', { format: 'flac' }), 'https://host/cdStream')
  assert.equal(await h.cover('7', 'r'), 'https://host/cdCover')
  assert.deepEqual(asked, [['cdStream', { path: { id: '7' }, query: { format: 'flac' } }], ['cdCover', { path: { id: '7' }, query: { release: 'r' } }]])
  const old = hostOf(bridge())
  assert.equal(old.canStream, false)
  await assert.rejects(old.stream('7', { format: 'flac' }), /can’t play discs in this view yet/)
})
