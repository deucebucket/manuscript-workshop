# Third-party notices

Manuscript Workshop is MIT-licensed (see `LICENSE`). Builds of it contain the
third-party works below. This file covers what is copied into this repository
or embedded in the binaries and the built web app; every Rust crate and npm
package keeps its own licence, listed in `Cargo.lock` / `web/package-lock.json`
and in each package's own files (`cargo tree`, `npm ls`).

## Vendored in this repository

### Phosphor Icons (`web/src/lib/icons.ts`)

The SVG paths of the icons the browser UI uses (regular weight), from
<https://phosphoricons.com>.

```
MIT License

Copyright (c) 2023 Phosphor Icons

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Embedded in the native app (`ws-native`)

Fonts compiled in through crates; their licence texts ship inside those crates.

| Font | Through | Licence |
|---|---|---|
| Phosphor (icon font) | `egui-phosphor` 0.13 | MIT (Phosphor Icons); the crate itself MIT OR Apache-2.0 |
| Ubuntu Light | `epaint_default_fonts` 0.35 (egui) | Ubuntu Font Licence 1.0 |
| Hack Regular | `epaint_default_fonts` 0.35 | MIT (Source Foundry), Bitstream Vera Licence parts, DejaVu public-domain parts |
| Noto Emoji | `epaint_default_fonts` 0.35 | SIL Open Font Licence 1.1 |
| emoji-icon-font | `epaint_default_fonts` 0.35 | MIT (John Slegers) |

Anyone distributing native binaries should ship this file together with the
licence texts from those crates (`fonts/*.txt` in `epaint_default_fonts`,
`LICENSE-MIT` in `egui-phosphor`).

## Bundled in the built web app (`web/dist`)

| Package | Licence |
|---|---|
| OpenSeadragon 6 | BSD-3-Clause |
| Svelte 5 (runtime) | MIT |

Their licence texts are in `web/node_modules/<package>/LICENSE*` after `npm ci`.

## Test data

`crates/ws-discover/tests/fixtures/` holds trimmed catalogue metadata from
public search APIs; see the README there for sources and terms. The sample
pages in `samples/` are generated (`samples/make_sample.py`) and dedicated CC0.
