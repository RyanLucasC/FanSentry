# FanSentry visual identity

## Idea

**An F in motion.** Two pieces with sharp cuts form the initial of the name and suggest moving air. The top one is neutral and the bottom one carries the accent color, gold.

Personality: watchful, calm and direct.

## Logo

| File | Use |
|---|---|
| `logo-dark.svg`, `logo-light.svg` | Mark with name, for dark or light backgrounds |
| `mark-dark.svg`, `mark-light.svg` | Mark only |
| `mark-mono.svg` | One solid color, for print |
| `fansentry.ico`, `icon-256.png`, `icon-512.png` | Program icon |
| `tray-normal`, `tray-normal-light`, `tray-alert` | Dark taskbar, light taskbar and stuck fan alert |

- Leave a clear space of at least a quarter of the mark's height around it.
- Do not rotate, stretch or outline it, and do not change the colors of the two pieces.
- Do not use Dell or Alienware brands or symbols.

`node docs/brand/generate.mjs` rebuilds the SVGs and `node docs/brand/icons.mjs` exports the `.ico` and `.png` files from them (needs Chrome or Edge).

## Colors

| Name | Dark | Light | Use |
|---|---|---|---|
| Page | `#121314` | `#eeefed` | Window |
| Card | `#1c1d1f` | `#ffffff` | Surfaces |
| Text | `#f4f4f2` | `#121314` | Reading and numbers |
| Muted text | `#b3b5b8` | `#54575b` | Support |
| Gold | `#e9b44c` | `#8a5a00` | The logo's accent and the current value |
| Alert | `#ff5147` | `#c1121f` | Only a problem with the fan |

In the logo files for light backgrounds, the gold is `#bd8420`; the darker tone is for text and data.

Red is never decoration: if the dial turned red, something needs attention. The alert always carries text besides the color.

## Type

Segoe UI Variable, which comes with Windows 11. The name in the logo is its own drawing, slanted like the mark. It is not a font.

## Shapes and motion

Cards with a corner of 20, fully round buttons. No shadow, gradient or glass. One exception: the laptop of the keyboard light page, a picture with metal, glass and light that spreads as on a real one. It is dark in both themes.

The home bar has the pages on the left and the window controls on the right, filled with the color of the cards and with no outline. Its drawings say their name under the mouse. Buttons inside a card keep the thin outline.

**Opening (about 1.2 s, no text):** the two pieces of the mark arrive one after the other, the dots of the dial spread around them, and then everything flies to its place in the window. A click or any key skips it, and a stuck fan alert ends it at once.

**Controls:** 140 ms for hover and press, 170 ms for choices and the switch, 260 ms for pages and the card that opens, 420 ms for bars and color changes. All of them come from `Motion` in `parts.slint`. A page covers the previous one at once; only its contents move.

**Navigation:** the back arrow is always in the top left corner, and Esc also goes back.

The dial spins with the fan speed and has momentum, like a real fan: it takes about 2 s to follow a change, and the ring opens slightly while the fan speeds up. Never redraw it when nobody can see it. Numbers run up to the new value in 0.6 s. Everything stops when the window is minimized or behind a full-screen program, and the Windows option to reduce animations is respected.

## Text

Short sentences that say what is happening: "Fans are responding", "Fan stuck?". Never say it is cool when the temperature is high. Every text exists in English, Brazilian Portuguese and Spanish, side by side in the code.
