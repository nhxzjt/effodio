# Guide

Everything Effodio does, and the keys for it. The short version is in the [README](../README.md).

## Search

- **One search for every kind of file.** Pictures, screenshots, PDFs (scans too), Word, Excel, PowerPoint and
  OpenDocument files, text and Markdown, e-books, audio and video. The model puts text, pictures and sound in one
  space, in more than 100 languages, so a search in English can find a note written in Vietnamese.
- **To the page, the passage, the moment.** Long files are read in pieces; a result opens where it matched. A strip
  under a recording or a video shows every place the search matches.
- **Exact words count too.** Names, numbers and codes are matched as written, in file names, document text, and the
  text Windows reads in pictures and scans.
- **Search by example.** Drop or paste a picture, press Tab on a result, or draw a rough sketch, to find what's
  like it.
- **Filters you type.** `kind:video`, `in:Downloads`, `ext:pdf`, `after:2026-10`, `after:30d`, `"exact words"`,
  `-word` to steer away from something, `color:blue` for the main colour of a picture, `subject:left` for where its
  subject sits, and `person:` with a name you've given.
- **Saved searches** stay in the sidebar and say when something new matches.

## People

Off until you turn it on.

- Name a face once, in any photo; from then on typing the name finds that person.
- Or give it a photo and it finds the others with the same face.
- Drag one person onto another to join two groups that are the same person.

## Other ways in

- **The map**: every file beside what it resembles, placed by meaning. Pick one to see what is most like it.
- **Albums that make themselves**, gathered from what the photos show.
- **The thread**: from one file, on through the files most like it.
- **Tidy-up and duplicates**: bursts, exact copies, and pictures that are mostly the same (resized, recompressed,
  lightly edited). Each group names the picture to keep and says why in plain words (larger, sharper, less burnt-out
  light, fewer compression marks, largest file, or that there is no clear difference), from measures taken on your
  computer. More pixels count only if they hold more detail (a copy blown up to a larger size does not), and of two
  equal pictures the one that still has its date taken, camera and place is suggested; if the picture suggested has
  lost them and another one still has them, a line says which. You can pick another one; nothing is deleted or moved.
- **Answers in your own words**: a question gets the sentences of your own files that say it, exactly as written, best
  first, each opened at its page or second. Nothing is written by a model, so nothing can be invented; when nothing in
  your files answers well enough, it says so. It uses the search model that is already there: no extra download.
- **Dates**: the days in your own files that something depends on (pay by, due, ends, expires, renews, an appointment),
  soonest first, each in its sentence and opened at its page. A date counts only beside such words, in English or
  Vietnamese, or under such a heading in a table; a letter's own date does not. A date that can be read two ways, such as
  03/04/2027, is read the way your Windows writes dates and shown with the other day beside it. *Done* takes it off the
  list; the same line in several copies of a paper is one line. *To a calendar file* writes an `.ics` that any calendar
  opens. *Tell me a week and a day before* shows a Windows notice with the kind of date and the name of the file while
  Effodio is running, and waits while a full-screen program is open. It is off until you switch it on. *Turn off* stops
  the looking and forgets what was found.
- **Open in Rotae**: beside a result, when Rotae is installed. It hands over the path of that one file.
- **Why this was found**: every result says, in plain words, which of your words it has, whether it is close in meaning,
  and which filters it passed.
- **Words spoken in recordings and videos**: a download you ask for; after it, you can search for what was said.
- **Ctrl+K** in the window: every place and action, found by typing.
- **A local search door for your own tools**, off unless you open it (see [ASSISTANTS.md](ASSISTANTS.md#the-local-search-door)).

The interface is in English and Vietnamese.

## The search panel

Press **Ctrl+Shift+Space** in any app for the search panel.

| Key | What it does |
|---|---|
| ↓ ↑ | Move through the results |
| Enter | Open the result: a PDF at its page, a recording or video at its moment |
| Ctrl+Enter | Show it in Explorer |
| Space | A large preview (once you've moved to a result) |
| Tab | More like this |
| Ctrl+C | Copy the file |
| Ctrl+O | The same search in the window |
| Esc | Clear, then close |

## In the terminal

The installer puts `effodio` on your PATH. On its own it opens the window; with a word after it, it answers where you are:

```
effodio find <words>          files by what is in them; the same filters as in the window
effodio ask <question>        the sentences of your files that answer it
effodio due [--days 30]       the dates in your files that something depends on
```

`--json` gives each answer as one line of JSON, `--limit 20` sets how many files `find` shows, and the exit code is 0 unless
something went wrong. It reads the same locked index as the window, whether the window is open or not. With Windows Hello
switched on, every command asks for it first. These commands are you:
they see everything Effodio knows. To let another program see only some folders, make it an assistant
([ASSISTANTS.md](ASSISTANTS.md)).

## Installing, in detail

```powershell
irm https://effodio.nhaajt.com/install.ps1 | iex
```

Paste it into PowerShell (5.1 or 7). That one command downloads the installer and every model and tool Effodio can use (about 1.5 GB: 1,515,789,203 bytes of
models and tools, with the 20.9 MB installer), installs it for the current user and opens it ready, with an icon on the desktop and the command `effodio` in new
terminals. For each file it shows what it is, who made it
and under what licence, where it comes from, and a bar with the size, speed and time left; each is checked against the
SHA-256 written into the script before it's used. A download that's cut off goes on where it stopped next time, and
files already here aren't downloaded again. When a server is slow or the connection drops, the command goes round the addresses again by
itself. A file that is already there is checked once, and again whenever its size
or time of change differs from the last time. Run it again to update.

On disk it takes about 2 GB: the 1.52 GB of files, FFmpeg's three programs unpacked from their zip (329 MB), the
speech program unpacked (23 MB) and the app (about 110 MB). The sizes are those of the files in the install list
(`effodio-helper files`) and of the zips' contents.

Nothing else has to be on the computer: the C++ runtime, FFmpeg, the speech program and the engine for graphics cards all come with
it. What Windows itself brings is used as it is: its reader of words in pictures (in the languages Windows is set up for) and
WebView2, which the installer fetches from Microsoft on the rare computer without it.

**The graphics card.** The first start measures the processor and the graphics card (NVIDIA, AMD or Intel, through Vulkan) and uses the
card for reading your files when it is faster and gives the same vectors. Settings > Reading files shows the result and lets you
choose. Searching stays on the processor. If the card cannot take the model, the processor does the work.

**Where the files come from.** The places their makers publish them: Hugging Face and GitHub. Every model has a second address: OpenCV's
GitHub for the two face models, and ModelScope (Alibaba's model site) for the search and speech models. ModelScope is asked only when
Hugging Face does not deliver, and it can be a good deal slower. Its copy of the speech model was put there by a private person, not by
the makers. The size and SHA-256 of every file are checked whatever its source, so no source has to be trusted. FFmpeg and the speech
program come from GitHub alone. The app asks `effodio.nhaajt.com/models/` first, where a copy of Effodio's own can stand; there is none
yet. A company can point `EFFODIO_MIRROR` at its own copy.

**Without the internet.** `Effodio_<version>_x64-full-setup.exe` carries the search model, the face models and FFmpeg.
For everything, run `effodio-helper pack <folder> --all` on a connected computer and copy the folder to
`%LOCALAPPDATA%\app.effodio.search\Models\Pack` (or set `EFFODIO_PACK` to it): the app takes its files from there.

## Files that are moved

A file that is gone and a new one with the same size, modified time and kind, one to one with no other like it, are taken
for the same file moved: its row, with the faces you named, the words read and the vectors, only changes its place. A
renamed folder of thousands of pictures is not read again. When there is any doubt (two files alike), the old row goes and
the new file is read, as before.
