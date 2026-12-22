// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The CD player's arithmetic (src/engine.ts): the keys, Repeat's order, shuffle, the program, the
// display's time, the loops of a stream, which format is asked for, and what is read out.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  CD_RATE, HIDDEN, SECTOR_SAMPLES, KEYS, announcement, audioTrack, clock, discPlace, displayTitle, hiddenTrack, identifyLabel, keyAction, layout, lengthOf, loopsFor, nextRepeat, nextTimeMode,
  offersCompressed, placeAt, playableFormat, programAdd, programRemove, repeatLabel, repeatText, resumeAt, sampleOfLba, shuffled, spoken, startOfDisc,
  streamQuery, timeDisplay,
} from '../src/engine.ts'
import { INSERT_SEC, insertSamples } from '../src/sound.ts'

const track = (number, pregap, start, end, extra = {}) => ({ number, title: `Track ${number}`, audio: true, pregap, start, end, indexes: [], preEmphasis: false, ...extra })
const disc = (extra = {}) => ({
  id: '7', libraryId: '2', title: 'A disc', artist: 'Someone', year: null, poster: '', format: 'cue', discId: 'x', toc: '', sizeBytes: 0, sessions: 1,
  samples: 0, durationSec: 60, positionSec: 0, hiddenTrack: false, hasGraphics: false, warnings: [], formats: ['flac', 'wav', 'pcm'], suggested: 'flac',
  insertEffect: true, insertSound: true,
  tracks: [track(1, 0, 150, 1500), track(2, 1500, 1575, 3000, { indexes: [{ number: 2, lba: 2000 }] }), { ...track(3, 3000, 3000, 4500), audio: false, title: 'Data track' }],
  ...extra,
})

test('every key of the old player does the same, media keys and a remote’s channel keys too (CD-040, CD-041, CD-042)', () => {
  const want = {
    ' ': 'toggle', k: 'toggle', MediaPlayPause: 'toggle', j: 'back10', MediaRewind: 'back10', l: 'forward10', MediaFastForward: 'forward10',
    n: 'next', PageDown: 'next', MediaTrackNext: 'next', ChannelDown: 'next', p: 'prev', PageUp: 'prev', MediaTrackPrevious: 'prev', ChannelUp: 'prev',
    s: 'stop', MediaStop: 'stop', e: 'eject', r: 'repeat', h: 'shuffle',
  }
  for (const [k, a] of Object.entries(want)) assert.equal(keyAction(k), a, k)
  assert.deepEqual(Object.keys(KEYS).sort(), Object.keys(want).sort(), 'no key more, no key less')
  for (const k of ['v', 'ArrowLeft', 'ArrowRight', 'Enter', 'x', 'toString', 'constructor']) assert.equal(keyAction(k), null, `${k} is left alone`)
})

test('Repeat goes round off, the whole disc, this track (CD-037)', () => {
  assert.equal(nextRepeat('off'), 'all')
  assert.equal(nextRepeat('all'), 'one')
  assert.equal(nextRepeat('one'), 'off')
  assert.deepEqual(['off', 'all', 'one'].map(repeatText), ['Repeat', 'Repeat all', 'Repeat 1'])
  assert.deepEqual(['off', 'all', 'one'].map(repeatLabel), ['Repeat: off', 'Repeat: the whole disc', 'Repeat: this track'])
})

test('a repeat is several loops in one stream: WAV 8 or 4, FLAC and AAC 32 or 8 (CD-053)', () => {
  assert.equal(loopsFor('off', 'flac'), 1)
  assert.equal(loopsFor('off', 'wav'), 1)
  assert.equal(loopsFor('one', 'wav'), 8)
  assert.equal(loopsFor('all', 'wav'), 4)
  assert.equal(loopsFor('one', 'flac'), 32)
  assert.equal(loopsFor('all', 'flac'), 8)
  assert.equal(loopsFor('one', 'aac'), 32)
  assert.equal(loopsFor('all', 'aac'), 8)
})

test('shuffle keeps the track playing first and plays every track once (CD-038)', () => {
  let seed = 1
  const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647)
  for (let i = 0; i < 50; i++) {
    const s = shuffled([1, 2, 3, 4, 5, 6], 4, random)
    assert.equal(s[0], 4)
    assert.deepEqual([...s].sort(), [1, 2, 3, 4, 5, 6])
  }
  const s = shuffled([1, 2, 3], undefined, () => 0)
  assert.deepEqual([...s].sort(), [1, 2, 3])
  assert.deepEqual(shuffled([2, 5], 9, () => 0).sort(), [2, 5], 'a track not in the order isn’t added')
})

test('a program plays the chosen tracks in order from index 1, without their pregaps; empty is none (CD-029, CD-039)', () => {
  const d = disc()
  let p = programAdd(null, 2)
  p = programAdd(p, 1)
  p = programAdd(p, 2)
  assert.deepEqual(p, [2, 1, 2])
  const segs = layout(d, p)
  assert.deepEqual(segs.map((x) => [x.track.number, x.lba, x.samples / SECTOR_SAMPLES]), [[2, 1575, 1425], [1, 150, 1350], [2, 1575, 1425]])
  assert.deepEqual(programRemove(p, 1), [2, 2])
  assert.equal(programRemove([3], 0), null, 'the last one out clears it')
  assert.deepEqual(layout(d, [3, 9]), [], 'a data track or a missing one is never played')
  // The disc as it is: pregaps and all, data left out.
  const whole = layout(d, null)
  assert.deepEqual(whole.map((x) => [x.track.number, x.lba]), [[1, 0], [2, 1500]])
  assert.equal(lengthOf(whole), 3000 * SECTOR_SAMPLES)
  assert.equal(startOfDisc(d.tracks[0]), 150 * SECTOR_SAMPLES)
  assert.equal(sampleOfLba(whole, 1575), 1575 * SECTOR_SAMPLES)
})

test('audio before track 1 is track 0: listed, played, repeated and in a program like any other (CD-023, CD-036)', () => {
  const d = disc({ hiddenTrack: true })
  const h = hiddenTrack(d)
  assert.deepEqual([h.number, h.start, h.end], [HIDDEN, 0, 150])
  assert.equal(audioTrack(d, HIDDEN).title, 'Hidden track')
  // The disc as laid out has the same samples, with track 1 from its index 1.
  const whole = layout(d, null)
  assert.deepEqual(whole.map((x) => [x.track.number, x.lba]), [[0, 0], [1, 150], [2, 1500]])
  assert.equal(lengthOf(whole), lengthOf(layout(disc(), null)))
  assert.equal(startOfDisc(d.tracks[0]), 150 * SECTOR_SAMPLES, 'the disc still starts at track 1')
  const at = placeAt(whole, 75 * SECTOR_SAMPLES)
  assert.deepEqual([at.track.number, at.trackSec, at.index], [0, 1, 1])
  assert.deepEqual(layout(d, [2, HIDDEN]).map((x) => [x.track.number, x.lba, x.samples / SECTOR_SAMPLES]), [[2, 1575, 1425], [0, 0, 150]])
  assert.equal(announcement(h, false), 'Before track 1: Hidden track')
  assert.equal(discPlace(d, h, 1), 1)
  // A disc with nothing there has none.
  assert.equal(hiddenTrack(disc()), null)
  assert.equal(audioTrack(disc(), HIDDEN), null)
  assert.deepEqual(layout(disc(), [HIDDEN]), [])
})

test('a disc carries on where it was left, but not from its first seconds or past its end', () => {
  const whole = layout(disc(), null)
  assert.equal(resumeAt(whole, 0), null)
  assert.equal(resumeAt(whole, 3), null)
  assert.equal(resumeAt(whole, 10), 10 * CD_RATE)
  assert.equal(resumeAt(whole, 40), null, 'the disc is 40 seconds long')
  assert.equal(resumeAt([], 10), null)
})

test('the sound of a disc going in is short and never too loud (CD-048)', () => {
  const s = insertSamples(8000, () => 0.9)
  assert.equal(s.length, Math.round(8000 * INSERT_SEC))
  assert.ok(s.every((v) => v >= -1 && v <= 1) && s.some((v) => Math.abs(v) > 0.05))
  assert.ok(Math.abs(s[s.length - 1]) < 0.05, 'it ends quietly, without a click')
})

test('where a sample is: the track, the pregap below zero, the index, and the loops (CD-043, CD-044)', () => {
  const whole = layout(disc(), null)
  let at = placeAt(whole, 75 * SECTOR_SAMPLES)
  assert.equal(at.track.number, 1)
  assert.equal(at.index, 0, 'in the pregap')
  assert.equal(at.trackSec, -1)
  at = placeAt(whole, 2100 * SECTOR_SAMPLES)
  assert.equal(at.track.number, 2)
  assert.equal(at.index, 2)
  assert.equal(at.trackSec, (2100 - 1575) / 75)
  assert.equal(at.discSec, 2100 / 75)
  at = placeAt(whole, lengthOf(whole) + 2100 * SECTOR_SAMPLES)
  assert.equal(at.track.number, 2, 'the second time round is the same place')
  assert.equal(placeAt([], 5), null)
  assert.equal(CD_RATE, 75 * SECTOR_SAMPLES)
})

test('the time shows elapsed, remaining, or the disc left, PREGAP before index 1 and TOTAL when nothing plays (CD-044)', () => {
  const now = { trackSec: 65.4, trackLen: 200, discSec: 100 }
  assert.deepEqual(timeDisplay(300, now, true, 'elapsed'), { value: '05:00', label: 'TOTAL', spokenSec: 300 })
  assert.equal(timeDisplay(300, null, false, 'elapsed').label, 'TOTAL')
  assert.deepEqual(timeDisplay(300, now, false, 'elapsed'), { value: '01:05', label: 'ELAPSED', spokenSec: 65.4 })
  assert.deepEqual(timeDisplay(300, now, false, 'remain').value, '-02:14')
  assert.equal(timeDisplay(300, now, false, 'remain').label, 'REMAIN')
  assert.deepEqual(timeDisplay(300, now, false, 'disc').value, '-03:20')
  assert.equal(timeDisplay(300, now, false, 'disc').label, 'DISC LEFT')
  assert.deepEqual(timeDisplay(300, { ...now, trackSec: -1.5 }, false, 'elapsed'), { value: '-00:01', label: 'PREGAP', spokenSec: -1.5 })
  assert.equal(nextTimeMode('elapsed'), 'remain')
  assert.equal(nextTimeMode('remain'), 'disc')
  assert.equal(nextTimeMode('disc'), 'elapsed')
  assert.equal(clock(3599), '59:59')
  assert.equal(spoken(125), '2 minutes 5 seconds', 'the seek bar’s words (CD-047)')
})

test('the display says LOADING, then READY, then what plays (CD-048)', () => {
  const t = track(4, 0, 0, 10, { title: 'Song', artist: 'Guest' })
  assert.equal(displayTitle('A disc', false, true, null), 'LOADING  ·  A disc')
  assert.equal(displayTitle('A disc', true, true, null), 'READY  ·  A disc')
  assert.equal(displayTitle('A disc', true, false, t), 'Song · Guest')
})

test('a screen reader hears "Track N: title by artist" when a track plays, and nothing when stopped (CD-054)', () => {
  assert.equal(announcement(track(3, 0, 0, 1, { title: 'Song', artist: 'Guest' }), false), 'Track 3: Song by Guest')
  assert.equal(announcement(track(3, 0, 0, 1, { title: 'Song' }), false), 'Track 3: Song')
  assert.equal(announcement(track(3, 0, 0, 1), true), '')
  assert.equal(announcement(null, false), '')
})

test('the format asked for: FLAC, else WAV; AAC only when the disc offers it and the element plays HLS (CD-034, CD-035)', () => {
  const lossless = disc()
  const all = disc({ formats: ['flac', 'wav', 'pcm', 'aac'] })
  const yes = () => true
  assert.equal(playableFormat(lossless, 'auto', yes, true), 'flac')
  assert.equal(playableFormat(lossless, 'compressed', yes, true), 'flac', 'no AAC on offer')
  assert.equal(playableFormat(all, 'compressed', yes, true), 'aac')
  assert.equal(playableFormat(all, 'compressed', yes, false), 'flac', 'no HLS in this element')
  assert.equal(playableFormat(all, 'lossless', yes, true), 'flac')
  assert.equal(playableFormat({ ...all, suggested: 'aac' }, 'auto', yes, true), 'aac', 'a slow connection starts compressed')
  assert.equal(playableFormat({ ...all, suggested: 'aac' }, 'lossless', yes, true), 'flac')
  assert.equal(playableFormat(all, 'auto', (t) => t !== 'audio/flac', true), 'wav')
  assert.equal(playableFormat(all, 'auto', () => false, true), 'aac')
  assert.equal(playableFormat(lossless, 'auto', () => false, false), 'wav')
  assert.equal(offersCompressed(all, true), true)
  assert.equal(offersCompressed(all, false), false)
  assert.equal(offersCompressed(lossless, true), false, '"Always compressed" only when the disc offers AAC')
})

test('the stream route’s query: tracks, loops, and start except for WAV, which seeks itself (CD-028, CD-053)', () => {
  assert.deepEqual(streamQuery({ format: 'flac', tracks: null, loops: 1, start: 0 }), { format: 'flac' })
  assert.deepEqual(streamQuery({ format: 'flac', tracks: [3, 1], loops: 8, start: 4410.4 }), { format: 'flac', tracks: '3,1', loops: '8', start: '4410' })
  assert.deepEqual(streamQuery({ format: 'wav', tracks: [2], loops: 4, start: 99999 }), { format: 'wav', tracks: '2', loops: '4' })
})

test('the admin’s button says what finding the album will do (CD-050)', () => {
  assert.equal(identifyLabel({}), 'Find this album')
  assert.equal(identifyLabel({ lookup: 'ask', matches: 3 }), 'Choose from 3 matches')
  assert.equal(identifyLabel({ lookup: 'matched' }), 'Change album')
})

test('the app’s player is handed the place on the whole disc, whatever the view plays (CD-051)', () => {
  const d = disc()
  const [t1, t2] = d.tracks
  assert.equal(discPlace(d, t1, 0), 150 * SECTOR_SAMPLES / CD_RATE, 'track 1 starts after its two-second pregap')
  assert.equal(discPlace(d, t2, 5), 1575 * SECTOR_SAMPLES / CD_RATE + 5)
  assert.equal(discPlace(d, t2, -1), 1575 * SECTOR_SAMPLES / CD_RATE, 'a pregap is its track’s index 1')
  assert.equal(discPlace(d, null, 9), 0, 'nothing playing is the start')
})
