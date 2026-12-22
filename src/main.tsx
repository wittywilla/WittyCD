// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors
// The view "player" (views.player in witty.json): the CD player. It holds no token and asks only this
// module's own routes (api.json) through the view bridge, as the person looking. The app opens it for
// a disc of the media kind "cd" (extends.players), with params {item, play?, track?}.
import { createRoot } from 'react-dom/client'
import { CdPlayer } from './CdPlayer.tsx'
import { applyTheme, connectHost } from './host.ts'
import './player.css'

const root = createRoot(document.getElementById('root') as HTMLElement)

async function main() {
  const { host, theme, onTheme } = await connectHost()
  applyTheme(theme)
  onTheme(applyTheme)
  root.render(<CdPlayer host={host} />)
}

main().catch((e) => {
  root.render(<p role="alert" className="cdp-empty error">{e instanceof Error ? e.message : 'Something went wrong.'}</p>)
})
