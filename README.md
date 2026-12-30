<p align="center"><img src="site/icon.png" width="96" alt=""></p>
<h1 align="center">Effodio</h1>
<p align="center"><b>Describe it. Find it.</b><br>
Search your own files by what is in them: the photo, the page of the PDF, the second of the video.<br>
It runs on your Windows PC. Your files never leave it.</p>

<p align="center">
<a href="https://github.com/nhxzjt/effodio/releases/latest"><img src="https://img.shields.io/github/v/release/nhxzjt/effodio?label=release&color=2b5cff" alt="Latest release"></a>
<a href="https://github.com/nhxzjt/effodio/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/nhxzjt/effodio/ci.yml?branch=master&label=tests" alt="Tests"></a>
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011-2b5cff" alt="Windows 10 and 11">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2b5cff" alt="MIT licence"></a>
</p>

<p align="center"><a href="https://effodio.nhaajt.com"><img src="docs/search.jpg" width="900" alt="The words “a lighthouse at dusk” finding photos of a lighthouse"></a></p>

```powershell
irm https://effodio.nhaajt.com/install.ps1 | iex
```

Paste it into PowerShell. One command brings the app, every model and FFmpeg (about 1.5 GB), checks each file against its
SHA-256, and needs no administrator rights. Free, no account. [See it work](https://effodio.nhaajt.com) first, if you like.

## What you can ask

| You type | You get |
|---|---|
| `a lighthouse at dusk` | the photo |
| `a train crossing a bridge` | the clip, at the second the train comes on |
| `what the warranty says about water damage` | the PDF, open at page 3 |
| `SYNC-4412-QX` | an exact code, also when it only exists in a screenshot |
| `hoa don tien nuoc` | *Hóa đơn tiền nước tháng 9.pdf*, accents or not |

Photos, scans, PDF, Word, Excel, PowerPoint, OpenDocument, e-books, notes, recordings and videos, in one search. More than
100 languages share one space, so English words find a note written in Vietnamese.

## What is different here

Searching files by meaning is no longer rare. These five things we did not find in any similar tool we looked at
([which ones, and when](#compared-with)).

### 1. An AI assistant gets a key to one room, not to the house

Give any program that speaks the Model Context Protocol the right to read **some** of your files. Each assistant
has its own key, its own folders, an end date, and a record you can read of what it asked and what it got. Switch it off and
its very next request is refused, even in the middle of a conversation.

Then the part that matters: a file in which Effodio found a card number, a password, a key or a seed phrase is never handed
over, and **every piece of text is looked at once more on its way out**, whatever the record says about its file.

<p align="center"><img src="docs/assistants.jpg" width="820" alt="Settings, Assistants: one assistant with its folder, its days left and its record"></p>

### 2. Every document is read in a sealed room that is thrown away

A PDF, an Office file or a picture can be built to take over the program that opens it. To index one, Effodio starts **a new
process for that file alone, in a Windows AppContainer**: no network, no other files, no clipboard, 3 GB of memory, and a time
limit. It hands back text or pixels and ends. A file that takes over its reader finds nothing there but itself.

### 3. Answers that cannot be made up

Ask a question and you get **the sentences of your own files that say it**, word for word, each opened at its page or second.
No model writes them, so there is nothing to invent. When your files do not answer it, Effodio says so.

<p align="center"><img src="docs/answers.jpg" width="820" alt="A question about a lease answered with the exact sentences of two files"></p>

### 4. It shows what you left lying open

The same search that can find everything also knows where your card numbers, bank accounts, ID numbers, keys, seed phrases and
passwords lie in plain notes. The list keeps **the place, not the value**: that is read from the file again when you press Show,
and hidden after 30 seconds. Like the words of every file, it is also in the search index, which is encrypted on your disk.

<p align="center"><img src="docs/exposed.jpg" width="820" alt="The Exposed page: a card number found in a note, with the value hidden"></p>

### 5. It knows more pixels from more detail

Of near copies, the largest is not always the best. Effodio checks whether the extra pixels **hold any detail**, so a blown-up
copy does not win over the original just by its size, and it warns you when the better copy has lost the date and place another
still has. A photo that was soft to begin with can fool it, and two different shots of a similar scene can land in one group, so
it suggests, says why, and leaves the choice to you.

<p align="center"><img src="docs/tidy.jpg" width="640" alt="Tidy up: two copies of one photo, with the one to keep and the reason"></p>

## New in 1.0: the dates in your files

A bill says "pay by", a lease says "ends on", a certificate says "expires". Effodio reads those dates where they stand and
puts them on one page, soonest first, **each inside the sentence it came from** and one click from its page in the file.

- It tells you a week and a day before, if you want it to. The notice names the file, never its text.
- A date that can be read two ways (03/04) is shown with both days, never silently as one.
- One click makes a calendar file; *Done* takes a date off the list, in every copy of that paper.
- English and Vietnamese. Fixed rules, no model that writes: the same file always gives the same dates.

On 510 public contracts it found 62 of the 71 expiry dates that lawyers had marked, in 1.7 seconds. Of a hundred other dates it
listed, 92 were days something really ends or must be done by. So use it to be reminded, not as proof that nothing else is due.

<p align="center"><img src="docs/dates.jpg" width="820" alt="The Dates page: a dentist's appointment and a water bill, each with the sentence that holds the date"></p>

And the terminal has the whole search now, with `--json` for your own scripts:

```
effodio find "warranty water damage"
effodio ask "when does the lease end"
effodio due --days 30
```

## Measured, not promised

Every number has its command in [docs/BENCHMARK.md](docs/BENCHMARK.md), and the results that do not flatter are there too.

| | |
|---|---|
| Right file first, 584 questions over 200 files | 97.6% |
| Right file in the first ten | 100% |
| One search, median / 95th percentile | 18 / 28 ms |
| One search over 500,000 pieces of text and pictures, median | 0.19 s |
| Right sentence first, public XQuAD set, English / Vietnamese not seen before | 80% / 74% |
| Expiry dates marked by lawyers in 510 public contracts, found | 62 of 71 |
| Private data in 3,500 look-alike documents: false alarms | 9 |
| Enlarged copies seen through, photos not used for tuning | 87% |
| A new sealed process for every file: extra processor time, with the real model | 8%, within the noise |

Generated files are cleaner than real ones. These numbers say how the method behaves, not how many of your own questions it
will answer.

## What can reach what

| | Can reach | Cannot reach |
|---|---|---|
| **Effodio** | the folders you chose; it reads, and moves a file to the Recycle Bin only when you press the button | the internet, except to download its models and ask for the latest version number (which you can switch off) |
| **The process that opens a file** | the bytes of that one file | any other file, the network, the index, its key |
| **An assistant you added** | text in the folders you gave it, until the end date | anything else, and any file that holds private data or could not be checked |
| **Somebody with your stolen disk** | your own files, as before: Effodio does not lock them | what Effodio learned from them: the index, the thumbnails and the settings are encrypted, and the key opens only in your Windows account |

There is no account, no telemetry, and nothing to upload to.

**The honest limits.** A program that already runs as you can read your disk without asking Effodio. FFmpeg and the speech
program run as separate processes but not in the sealed container, because they have to open the file themselves, and so are the large previews in the window. HEIC and AVIF pictures
take the sealed path where Windows has the codec, and go through FFmpeg where it has not. Camera RAW pictures take the sealed path,
but have not been tried with real files. The installer is not signed, so Windows asks before
running it. All of it is in [docs/SAFETY.md](docs/SAFETY.md) and [docs/PRIVACY.md](docs/PRIVACY.md).

## And the rest

<p align="center"><img src="docs/map.jpg" width="820" alt="The map: every file beside what it resembles"></p>

- **The map**: every file beside what it resembles, whatever folder it is in.
- **Open in Rotae**: a result goes on to [Rotae](https://rotae.nhaajt.com), our file converter, when it is installed.
- **From any app**: Ctrl+Shift+Space opens a small panel over what you are doing.
- **Search by example**: drop a picture, draw a sketch, or press Tab on a result to find what is like it.
- **People**: name a face once and the name finds every photo. Off until you turn it on.
- **Words spoken** in recordings and videos, found and played from that second.
- **Why this was found**, in plain words, on every result.
- **It rests by itself** while a game or a presentation has the screen, on battery saver, and when other programs need the processor.

Everything, with the keys and filters: [docs/GUIDE.md](docs/GUIDE.md).

## How it works

```
your folders ─► a sealed reader for each file: text, pictures, pages
             ─► EmbeddingGemma 2 on llama.cpp, on your processor or graphics card
             ─► one encrypted index: a vector for every picture, page, passage, video frame and 30 s of sound,
                and an index of the exact words
your words   ─► nearest in meaning + exact words ─► the file, at its page or second
```

Written in Rust, with a Tauri window. Document readers, the query parser and the local door's parser are fuzzed on every push,
and the tests end the program at bad moments on purpose: in the middle of a write, of a file, of an update.

## Documentation

| | |
|---|---|
| [Guide](docs/GUIDE.md) | every feature, key and filter; installing without the internet |
| [Assistants and the local door](docs/ASSISTANTS.md) | letting other programs search, step by step |
| [Safety](docs/SAFETY.md) | what leaves Effodio, and what a file can do to it |
| [Privacy](docs/PRIVACY.md) | what is kept, what is locked, what is not |
| [Benchmark](docs/BENCHMARK.md) | every number, its command, and what is not claimed |
| [Building](docs/BUILD.md) | from source, and where things are |
| [Changes](CHANGELOG.md) | what is new in each version |

## Compared with

On 15 December 2026 we read the public pages of Fenn, LocalSynapse, SearchAble, PixaFind, LocalSpider, FileScope and FilePilot AI.
None of them describes the five things above. Some come near in one point: Fenn can anonymise a file before you share it, and
FilePilot limits an assistant to the folders you allow. We read pages, not their code: if one of them does more than it says,
[tell us](https://github.com/nhxzjt/effodio/issues) and this paragraph changes.

On 30 December 2026 we read two more, Trailback and Aristodoc. Both list the dates they find in files, as Effodio does since 1.0,
so that page is not on the list of five.

## Thanks and licence

Built on [EmbeddingGemma 2](https://huggingface.co/google/embeddinggemma-2) by Google DeepMind,
[llama.cpp](https://github.com/ggml-org/llama.cpp), [Tauri](https://tauri.app), [SQLite](https://sqlite.org) with
[SQLCipher](https://www.zetetic.net/sqlcipher/), and [FFmpeg](https://ffmpeg.org). Their notices are in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). Not affiliated with Google or Microsoft.

*Effodio* is Latin for "I dig out". The pictures here use made-up and freely licensed files; none is anyone's real file.

MIT © Nhaajt
