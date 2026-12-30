# What leaves Effodio, and what a file can do to it

## The doors

Two doors let a program that is not Effodio's window ask for the text of your files. Both are off until you switch them on.

| | Assistants' door (MCP) | Local search door (HTTP) |
|---|---|---|
| How | `effodio-helper mcp --assistant <id>` over standard input and output | `http://127.0.0.1:<port>`, a token with every request |
| Reaches | the folders given to that assistant | the folders given to any assistant that is switched on, nothing if there is none |
| Gives | search, read, list, dates: text, read-only | `/search`: the path, the place in the file and the words around the match, nothing else (not where a picture was taken, nor the camera); `/status`: only that the door is open |
| Ends | on the assistant's end date, or when you switch it off | after 90 days (a token with no date gets today's date when first seen), or when you switch it off |
| Limit | the assistant's requests a minute, counted in the index for that assistant (starting it again, or emptying the record, does not reset it) | the same folders and the same gate |

Both use one gate. A file opens a door only if Effodio looked at it for private data and found nothing ("clean").
A file with findings, and a file Effodio could not look at, are left out: a recording whose words are not written down yet,
a recording FFmpeg could not read, a picture whose words were not read, a file that could not be opened, a file another
program holds. Looking again at a
file that cannot be read keeps what was known about it.

The last gate: the very text that is about to leave (an excerpt, a page, a name) is looked at once more, whatever the record
says. If it holds a card number, a key, a password or the like, the text stays and the answer says something was held back.
It is looked at the way someone who reads it sees it: characters that cannot be seen are dropped, and digits of other scripts
and styles, odd spaces and dashes count as the plain ones.

The record of what an assistant asked and was given keeps at least the last 30 days and the newest 20,000 lines (at most a
million lines). Requests that are turned away one after another are one line in it, so they cannot push anything out.

If the settings file cannot be read and the copy from before your last change is used, the local door comes back switched off
and without its token: that last change may have been the one that closed it. The window says so.

Not covered: a program that runs as you can read your disk without asking Effodio. The doors limit what a program gets by
asking Effodio.

## The reader process

A PDF, Word or other document, or a picture can be made to crash, hang or eat all the memory of the program that opens it.
Effodio opens them in a process of its own, `effodio-helper reader`:

- Every file gets a new reader, which ends when it has answered. A file that takes over its reader finds no other file there,
  and cannot change what is read of the next. The next reader is started while one works, so that little time is lost.
  What it costs is in docs/BENCHMARK.md.
- It is sent the bytes of the file and answers with text or pixels, every length checked. It is given no file, no folder and
  nothing of the helper's environment.
- It runs in a Windows AppContainer without any capability: no network (not even this computer's own address), no right to
  open or write your files, no other program to start, no desktop or clipboard. It cannot see the key or the index.
- It is held to 3 GB of memory and a time that grows with the file (20 seconds and 2 more for each MB, at most 2 minutes),
  sending it the file included. A file that takes longer is tried once more, alone, with three times as long.
- It is made inside a Windows job that ends it with the program that started it, from its first moment.
- A file that ended its reader is tried once more, alone, in a new one. When that one ends too, or the reader answers that the
  file cannot be opened, the file is marked "could not be read" with the reason in plain words, and is not tried again until
  it changes or you choose "Try them again" in Settings. Nothing else is held against a file: when the reader cannot be
  started at all, the files wait, the window says why, and nothing is read outside the container instead.
- To start, it needs to read and run the helper program and its libraries. That right is given when it starts. `effodio-helper
  reader-forget` takes it, and the container, away (the uninstaller runs it).

Pictures in formats only Windows has a codec for (HEIC, AVIF, RAW and the like), the pages of a scanned PDF drawn as
pictures, and the words Windows reads in them, are done by the reader too. A test ends the reader in exactly those requests and
checks that the file is left out rather than opened by the helper; another test reads an AVIF picture, a PDF page and the
words in them in the real container. A HEIC picture was read that way too, on a computer with the codecs; a camera RAW file takes the
same path but was not tried.

Windows reads HEIC and AVIF only with codecs from its Store, and a new computer often lacks them. When the reader answers that it
cannot decode such a picture, FFmpeg does, as it does for videos: a separate process outside the container, told to open nothing
but that file, to take it for nothing but that format, to use only the HEVC and AV1 decoders, and ended after 60 seconds. What the
camera wrote about the picture still comes from the sealed reader. A picture that ended the reader is never given to FFmpeg.

If the helper process itself dies on a file (a decoder that crashes in it, the model, memory that runs out), it has left a
mark on that file before it started, and the next run finds it. The first time the file goes to the end of the queue and is
read alone, because a power cut or a blue screen leaves the same mark. The second time, on the same unchanged file, it is
marked "could not be read" with the reason and left alone, and the files after it are read. A run that is told to stop
(you quit, or stop it) takes its mark away. The same goes for the face search and for speech.

The helper tells Vulkan, which it uses for the graphics card, to load no add-ons of other programs. Screen recorders and overlays
(OBS, Medal and the like) register themselves to be loaded into every program that uses the card, and the helper holds the key.

What cannot go in the container, and why:

- FFmpeg, ffprobe and the speech program run as separate processes, so a crash in them does not end the helper, and FFmpeg is
  told to open nothing but local files. They are not in the AppContainer: they have to open the file themselves and seek in
  it. Fed the file through a pipe instead, FFmpeg read 0 frames of a 1.5 MB MP4 whose index is at its end (the way FFmpeg
  writes one by default). Giving a container the right to read the file would change the permissions of your own files, which
  Effodio does not do.
- The pictures for the previews in the window (a page of a PDF, a frame of a video) and "look again" on a file read the file
  in the helper.

Words read from scanned PDF pages are looked at only by the last gate, not in the list of findings.

## Files that move

A file that moved keeps what Effodio knows about it, "clean" included, so another file must never be taken for it. Size, time to
the last digit and kind must be the same, with nothing else like either of them; with another name the content must be the same
too. Files that kept their name went with their folder: of those, only files up to 1 MB are compared by content (256 MB of them at
once), because a folder of photos can hold a hundred gigabytes. A different file of more than 1 MB with the same name, size, time
and kind as one that went at the same moment would be taken for it.
