# Letting other programs search

Two doors let another program ask Effodio about your files. Both are closed until you open them. The exact rules, and what
they do not cover, are in [SAFETY.md](SAFETY.md).

## Assistants, with your permission

In the window: Settings > Assistants. Before the button there is a plain sentence of what the assistant will be able to
read and until which day. The key is shown once, with the settings text to copy into the other program; it is cleared
from the page when you press "I have copied it" or leave the page. Effodio never writes to another program's settings.
The list shows each assistant with a switch, the days left, and its record ("asked ..., got 2 files"), which can be
emptied. Two assistants cannot share a name, so the record tells them apart.

An assistant (an AI program, a script) can be allowed to read some of your files through a local server that speaks the
Model Context Protocol over standard input and output. It is off until you add one:

```
effodio-helper assistant add --name "Reader" --folder "D:\Notes\Garden" --days 30
```

It prints an id and a secret once. The assistant's program is started as `effodio-helper mcp --assistant <id>` with the
secret in the environment variable `EFFODIO_ASSISTANT_SECRET`. `assistant list`, `off`, `on`, `remove`, `log` and
`clear-log` manage it. What can reach what:

- The assistant can reach: the text of the files inside the folders you named for it, found through Effodio's index.
  Read-only. Four tools (search, read, list, dates), fixed descriptions, answers cut to a few thousand characters, at most 30
  requests a minute. File text comes back marked as untrusted data.
- It cannot reach: any other folder, however the path is written (links, junctions, `..`, other letter case, short names,
  Unicode forms, `\\?\` and share paths, alternate streams, device names, hard links to files outside); files with an
  Exposed finding or not yet looked at; folders left out of the index. A refusal is always the same sentence, so
  nothing tells a missing file from one outside the grant. The path is judged on the real path at the moment of reading.
- The last gate: whatever the record says about a file, the very text that is about to go to the assistant (an excerpt, a
  page of a file, a file name) is looked at for private data once more; a hit stays here and the answer says that
  something was held back.
- Switching an assistant off, removing it, or reaching its end date stops it at its very next request, also in the middle
  of a connection. The secret is stored only as a hash. No network port is opened. The limit on requests is counted in the
  index for each assistant, so starting the door again, or emptying the log, does not start the count again.
- The log of what it asked and which files it got is kept in the locked index for at least 30 days and can be emptied.
  Requests that are turned away one after another are one line in it, so they cannot push out what was given.
- Not covered: a program that runs as you can read your disk without asking Effodio. The grant limits what an
  assistant gets by asking this server, nothing more.
- Tested with the official MCP client library for Python over standard input and output (`bench/assistants_matrix.py`).

## The local search door

Off by default. Switched on in Settings, it lets other programs on the same computer search the index:

```sh
curl -H "Authorization: Bearer <token>" "http://127.0.0.1:47600/search?q=lighthouse+at+dusk&limit=5"
```

After that: only this computer can reach it (it listens on 127.0.0.1, never on the network); every request needs the
token from Settings (a token works for 90 days, then Settings offers a new one; a token made by an older version, which
has no date, gets the date it is first seen and ends 90 days after); it answers `GET /search` and `GET /status` and nothing
else; it can't change or read your files. `/search` returns the path of each file, the place in it and the words around the
match, and nothing else Effodio knows about the file; `/status` says only that the door is open.

What `/search` gives is what the assistants' door gives (see above), no more: only files in the folders you gave to an
assistant that is switched on, only files that were looked at for private data and had nothing, and the text that is about
to leave is looked at once more on its way out. A file that may hold private data, or that Effodio could not look at, is
left out, and the answer says that something was held back (`"held_back"`). With no folder given to an assistant the
door gives nothing. Settings says the same in plain words next to the switch.

## Exposed: private data lying open

Effodio looks in your own files, on this computer, for things that look like private data and lists where they are:
card numbers, bank account numbers (IBAN), US social security numbers, Vietnamese ID numbers, keys and tokens, private key
files, seed phrases and passwords in notes. The rules are fixed (checksums, shapes, and words nearby); nothing is
learned and nothing leaves the computer. A finding says what a place looks like and where, never that it is certain.

- The finding holds the place and the kind, not the value, and the value is never written to a log, a file name or a picture. It
  is read again from the file when you press Show, and hidden again after 30 seconds, or when you leave the page or the window.
- The words of the file itself are in the search index, like those of every file, so the value is there too, encrypted on the
  disk with the rest, and a search of your own can show it. To keep a file out altogether, leave its folder out in Settings.
- Nothing is changed by itself. You can show the file in its folder, mark a place "not a problem" (remembered while the
  file stays the same), or move that one file to the Recycle Bin after a question. If the file changed or moved since
  it was found, nothing is done. The file only goes to the Recycle Bin if Windows says it will be recycled and the bin
  then holds it. On a network drive, a stick, a drive with the bin switched off, or when the bin cannot take it,
  nothing is touched and the page says so; the file stays where it is.
- It reads the text Effodio already reads (documents, PDF text, text in pictures, and the words said in recordings and
  videos once they are written down). A file can be in one of three states: looked at and clean, looked at and with
  findings, or not known, with the reason (a recording not listened to yet or that FFmpeg could not read, a picture whose words were not read, a file that
  could not be read or that another program holds open). Only "clean" opens a door: files that are not known are never
  handed to an assistant or to the local door. Looking again at a file that cannot be read keeps what was known about it.
  Words that Windows reads from the scanned pages of a PDF are looked at only when they are about to leave (the last gate
  above), not in the list.
- Measured, per kind, on a generated corpus with hard negatives: [BENCHMARK.md](BENCHMARK.md). Real files are messier than a
  generated corpus; the numbers say how the rules behave, not how many of your own secrets they find.
