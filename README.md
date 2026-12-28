# Nox

A desktop book reader that keeps your place and highlights inside the book file.

Nox reads `.nox` files. Each one is a zip holding a book's words along with your bookmark and highlights, so moving the file moves your marks with it. The words themselves are never changed.

The repository has three parts, each built on its own:

| Folder | Package | What it is |
| --- | --- | --- |
| [`src/`](src) | `nox-converter` | The `nox` command, which turns a text file into a `.nox` book |
| [`reader/`](reader) | `reader` | The desktop app for Linux and Windows |
| [`web/`](web) | `nox` | The website at [nox.tapt.so](https://nox.tapt.so) |

Nox is at an early stage. It takes PDF and EPUB files, and nothing else for now. The converter behind them is still being built, and the `nox` command only reads UTF-8 text. On the website you can create and open a labyrinth, a private space unlocked by twelve words, and for now every labyrinth's shelf holds the same two books, to try the reader.

## Table of Contents

- [Install](#install)
- [Usage](#usage)
- [File format](#file-format)
- [Development](#development)
- [Contributing](#contributing)
- [License](#license)

## Install

There are no packaged releases, so build from source:

```sh
git clone https://github.com/maagana/Nox.git
cd Nox
cargo build --release
cargo build --release --manifest-path reader/Cargo.toml
```

This makes `target/release/nox` and `reader/target/release/reader`, with `.exe` at the end on Windows.

### Dependencies

Both programs need a recent stable [Rust](https://rust-lang.org/tools/install/).

On Linux the reader also needs:

- Noto Serif in `/usr/share/fonts/noto/`: the Regular, Italic, Bold and BoldItalic `.ttf` files. The path is fixed, and the reader does not start without them.
- [xdg-desktop-portal](https://flatpak.github.io/xdg-desktop-portal/) with a file chooser, which most desktops include.

On Windows it uses Georgia, which comes with the system.

## Usage

### CLI

```sh
target/release/nox convert book.txt
```

This writes `book.nox` beside the original. It never overwrites an existing file.

Separate paragraphs with a blank line. The reader also sets a paragraph starting with `CHAPTER ` as a chapter heading, the paragraph after it as the chapter's title, and text between `‹` and `›` in italics.

### Reader

```sh
reader/target/release/reader
```

The window opens empty. Open a single book, or a folder of books to see them as a shelf of covers.

| Input | Action |
| --- | --- |
| `Ctrl+O` | Open a book or a folder (on Windows, a book only) |
| `Ctrl+Shift+O` | Open a folder on Windows |
| `←` `→` or the mouse wheel | Turn pages |
| Drag, double-click, triple-click | Select text, a word, a paragraph |
| `Ctrl+C` | Copy the selection |
| `H` | Highlight the selection, or change the highlight you clicked. Each press moves to the next of five colors, then to none |
| `Ctrl+/` | Switch between dark and light |
| `Esc` | Go back one step |

Your place and highlights save on their own. Each save writes a new copy, checks it against the original, and only then replaces the book.

## File format

A `.nox` file is an ordinary zip:

| Entry | Contents |
| --- | --- |
| `words.txt` | The text, byte for byte as it was in the source |
| `source.txt` | The source file's full path, size and SHA-256 hash |
| `cover.jpg` | Optional cover for the shelf. The converter does not add one |
| `marks/bookmark.txt` | Your place, such as `byte: 13059` |
| `marks/highlights.txt` | One highlight per line, such as `yellow 13059-13120` |
| `pages/` | Empty for now |

Positions are byte offsets into `words.txt`.

`source.txt` can reveal your user name and folder names, and your marks travel with the book. Keep that in mind before sharing a `.nox` file.

## Development

Run the reader's tests with:

```sh
cargo test --manifest-path reader/Cargo.toml
```

`opening_the_book_measures_two_pages` has a time limit and can fail on a busy computer. Run it alone before treating a failure as real.

The website needs [Node.js](https://nodejs.org) 22.19 or later. `npm ci` installs the rest, including [Wrangler](https://developers.cloudflare.com/workers/wrangler/), which runs the labyrinth server:

```sh
cd web
npm ci
npm run dev
```

This serves the site at <http://localhost:3000>, with a local database that never touches nox.tapt.so. `npm run lint` checks the code, and `npm run build` writes the static site to `web/out/`.

A labyrinth's twelve words turn into a signing key in the browser, using BIP-39, SLIP-0010 and SLIP-0013. The words and the private key are never sent. The server stores only the public key and when the labyrinth was created. See [`key.ts`](web/app/key.ts) and [`labyrinth.ts`](web/worker/labyrinth.ts).

## Contributing

Report bugs and ask questions in [GitHub issues](https://github.com/maagana/Nox/issues).

## License

[AGPL-3.0-only](LICENSE) © [maagana](https://github.com/maagana)

The text of *Alice's Adventures in Wonderland* in `web/` is in the public domain.
