# Building Effodio

## How it works

```
your folders ─► readers turn files into pictures, text and sound
             ─► EmbeddingGemma 2 on llama.cpp, in a helper process that quits when it's done
             ─► one SQLite file: a vector for every picture, page, passage, video frame and 30 s of sound,
                plus a keyword index of names and text
your words   ─► the model's text part (while you search) ─► nearest vectors + exact words
```

Every piece of a file gets a point with its place in the file. A search scores every point against your words and
puts each on a scale of how far it stands out from the others of its kind, so a photo and a PDF page can be ranked
together; words found in the file add to that. Results that trail far behind the best are folded under "weaker
matches", and a search for something that isn't there says so.

Files are read by Windows itself where it has a reader: its OCR for text in pictures, its PDF renderer for scanned
pages, its codecs for HEIC and RAW. Audio and video go through FFmpeg, running as a separate process, and so do HEIC and AVIF pictures
where Windows has no codec for them.

The index remembers which model and vector version made it, and never mixes them. A test checks that this build's
vectors match stored reference vectors (cosine ≥ 0.999) before anything else is trusted.

## Building

You'll need Rust, Node 20 or later, Python 3, Git and Visual Studio's C++ build tools.

```bat
git clone --depth 1 --branch b11461 https://github.com/ggml-org/llama.cpp vendor\llama.cpp
python -m venv vendor\tools-venv && vendor\tools-venv\Scripts\pip install cmake ninja
scripts\build-llama.cmd cpu
cargo test --release
scripts\build-vulkan-deps.cmd && scripts\build-llama.cmd vulkan
pwsh scripts\package.ps1          # -Full: with the search model, the face models and FFmpeg inside
```

The installer lands in `target\release\bundle\nsis`. It installs for the current user, with no administrator
rights. It isn't signed, so Windows asks before running it: More info, then Run anyway.

To work on it: `cargo build -p effodio-helper`, then `cd app && npx tauri dev`.

**FFmpeg.** Effodio looks for `ffmpeg` and `ffprobe` beside `effodio.exe`, then for the copy it fetched itself (`effodio-helper model`
gets it), then on the PATH.

**Graphics card.** The installer carries llama.cpp's Vulkan engine beside the one for the processor, and the speed check decides which
is used. `scripts\build-vulkan-deps.cmd` makes what that build needs from source, at fixed versions, so the Vulkan SDK does not have to
be installed. `pwsh scripts\package.ps1 -Flavor cpu` makes an installer for the processor only, about 5 MB smaller.

## Checking it

```sh
pwsh scripts\check.ps1                   # all of it at once: formatting, lints, tests, the interface's types and build
cargo test --release                     # the engine, and the vectors against their reference
python scripts/eval.py evals/testbed.json   # how often the right file comes first
python scripts/smoke.py                  # everything the app asks of the helper
```

`EFFODIO_HOME` points all three (and the app) at another data folder, so a test index never touches yours.

## Where things are

| | |
|---|---|
| `crates/embed` | The model on llama.cpp: text, pictures and sound into vectors |
| `crates/core` | Rules, readers, the index, the search |
| `crates/faces` | Finding faces in photos and telling them apart |
| `crates/helper` | The helper process: indexing, searching, the speed check, the model download |
| `app/src-tauri` | The app: tray, shortcut, windows (`windows.rs`), indexing runs and the folder watcher (`indexing.rs`), what the interface may ask (`commands.rs`, with the paths it may use in `paths.rs`), the local door (`door.rs`) |
| `app/src` | The interface |
| `docs` | The pictures in this file |
| `site` | The website and the install script (`pwsh scripts\site.ps1 -Deploy` publishes them with the installer) |

Your data is in `%LOCALAPPDATA%\app.effodio.search`: the model, the index, the settings and a cache of thumbnails.
Uninstalling with "Delete the application data" ticked removes it.
