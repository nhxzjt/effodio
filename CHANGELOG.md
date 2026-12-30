# Changes

## 1.0.1

- **Dates** no longer stops at a file in which a sentence next to a date opens with a curly quote, a bullet or another special
  sign, as many Word and PDF files have them. In 1.0.0 one such file kept every file after it off the page, and no notice came.
  Nothing has to be set again: after the update the page reads what it had missed.

## 1.0.0

- **Dates**: a new page with the days in your own files that something depends on: a bill to pay, a contract that ends, a
  certificate that expires, an appointment. Each stands in the sentence it was found in and opens at its page. Done, a calendar
  file, and, if you switch it on, a Windows notice a week and a day before. English and Vietnamese; found by fixed rules in the
  text Effodio has already read, so there is nothing to download and nothing to index again.
- **The terminal**: `effodio find`, `effodio ask` and `effodio due`, with `--json` for scripts. `effodio` alone opens the window,
  as before.
- **Assistants** have a fourth tool, `dates`, with the same key, folders and gate as the others.
- **Open in Rotae** beside a result, when Rotae is installed.
- In a narrow window the name of the open page is always in view in the bar at the top.
- The engine's own warnings no longer appear between the answers in the terminal.
- Measured and not used: Windows ML, which was slower than the engine Effodio has (docs/BENCHMARK.md).
- From 1.0 on, an export and the settings made by one version can be read by every later one. The index can always be made
  again from your files.

## 0.6.5

- A drive that is unplugged while its files are being read no longer turns them into files that failed for good: they wait. When the
  drive is back, Effodio notices within about ten seconds, watches it again and reads what changed. Before, that took a restart.
- "Only on power": what was put off on battery is read as soon as the computer is plugged in again.
- A change inside a folder no longer makes Effodio walk through all chosen folders again.
- Settings: a change made elsewhere (speech, pause, the language) is no longer undone by the next change on the page, and what you
  are typing stays when a run of reading ends.
- Taking back the pause while a full-screen program is open leaves the reading at rest until that program is closed.

## 0.6.4

- Nothing in how Effodio works has changed. The two programs, `effodio.exe` and `effodio-helper.exe`, no longer carry the folder
  paths of the computer they were built on.

## 0.6.3

- **A second address for every model.** The search and speech models came from Hugging Face alone, so a new install stopped while it was
  down. When it does not deliver, the install command and the app now go on to ModelScope, Alibaba's model site, at fixed revisions.
  The size and SHA-256 are checked as before, so the files are the same ones. FFmpeg and the speech program still come from GitHub alone.

## 0.6.2

In short: the install command now brings everything Effodio needs on a computer that has nothing, and the graphics card is used
where it is faster.

- **The graphics card.** The installer now carries the graphics card version of the model's engine (Vulkan: NVIDIA, AMD and
  Intel), beside the one for the processor. Until now the choice in Settings had nothing behind it unless you built Effodio
  yourself. The speed check decides: the card is used only when it is faster and gives the same vectors. After an update Effodio
  measures again, once. When the card cannot take the model, or a run died while it was used, the processor does the work. Add-ons that
  screen recorders and overlays put into every program that uses the card are kept out of Effodio.
- **Speech on a bare Windows.** The speech program needs Microsoft's C++ runtime. The app carried it for itself but not for that
  program, so on a computer without it, listening to recordings failed. It gets the app's copy now.
- **New recordings and photos.** A recording added while Effodio runs was listened to, and a new photo looked at for faces, only at the
  next start. Both happen right after the file is read now.
- **iPhone pictures.** HEIC and AVIF pictures were read only where Windows had the codecs from its Store, one of them paid. Where
  they are missing, FFmpeg reads the picture now, held to that one format and three decoders, for at most 60 seconds.
- **HDR video.** Frames of a video with 10 bits to a colour (what an iPhone records by default) were read as noise, so such a
  video could not be found by what is in it. Its colours are right now. After the update Effodio looks once for such videos, and
  for HEIC and AVIF pictures it had to refuse, and reads them again by itself.
- **FFmpeg.** The command always brings FFmpeg 9.0.2, and Effodio uses that copy first. An older FFmpeg already on the computer
  used to be taken instead.
- **The install command holds on.** When a server is slow or the connection drops, it goes round the addresses again, up to five times
  without progress, and goes on where it stopped. One timeout used to end the whole install. The two face models now come from
  OpenCV's own GitHub first, with Hugging Face behind it.
- A date in a search with a year no calendar has (`after:66663333333333332/2`, found by the query fuzzer) is no longer read as a
  date. In 0.6.1 and earlier it gave a filter with a meaningless date.

## 0.6.1

- The old 2.5 GB answers model is now removed from the folder the install command fills (`Models\Pack`) as well. 0.6.0 left that
  copy, with the 25 MB of programs beside it, on computers where 0.5 was installed with the command.

## 0.6.0

In short: an AI assistant can be let in to some of your files, with its own key, folders and end date, and private data is
stopped on its way out; every document and picture is read in a sealed process of its own; what Effodio keeps is encrypted; answers
are exact sentences from your files instead of a chat model's; a new page shows private data you left lying open; of near
copies it can tell which one holds real detail. An index made by 0.5 is taken over and locked at the first start.


**Hostile or broken files**
- PDF text, Word and other documents, and pictures are now read by a reader process of their own, with a memory limit, a time limit,
  no network, no right to open or write your files and no sight of the key or the index. A PDF that makes a program crash or
  hang (a page tree that contains itself, a form that draws itself) used to end the indexing for good: the next start died at
  the same file. Now that file alone is marked "could not be read", with the reason, and the next files are read.
- Each file gets a new reader, which ends after it: a file that takes over its reader finds no other file there.
- Only the file's own doing is held against it: it ended the reader twice while it was read alone, or it cannot be opened.
  Quitting, a power cut or a blue screen in the middle of a file costs nothing, the file is read at the next start. A reader
  that cannot be started leaves the files waiting, and the window says why. A file that takes too long gets one more go
  with three times as long. A PDF whose pages cannot be drawn keeps the words that were read. "Try them again" in Settings
  takes the files that were left out back in.

**"Not looked at" is not "clean"**
- Exposed now has three states for a file: clean, has findings, not known (with the reason). Recordings, videos, pictures whose
  words were not read and files that cannot be read were counted as clean; assistants could be handed what was said in a recording
  (a card number spoken in a call). Only "clean" opens a door now, the words said in recordings are looked at when they are
  written down, and looking again at a file that another program holds open keeps what was known.
- Everything that leaves for a program that is not the window (the assistants' door, the local search door) is looked at once
  more on its way out; a hit stays, and the answer says that something was held back.
- The local search door gives what the assistants' door gives (the folders given to assistants, files looked at and clean),
  not the whole index. A token without a date from an older version gets the date it is first seen and ends after 90 days.
  It returns the path, the place and the words around the match, no longer where and with what camera a picture was taken,
  and its status says only that it is open.
- The limit on an assistant's requests holds over restarts of its door, and is counted apart from the record. The record
  keeps at least 30 days, and requests that are turned away cannot push out what was given.
- The look for private data sees what someone who reads the text sees: a card number with invisible characters in it, in
  digits of another script or style, or one digit to a line is found, and long texts are looked at to the end. On the
  generated corpus of docs/BENCHMARK.md it finds the same and raises the same nine false alarms as before.
- A recording FFmpeg could not read is "not known", no longer "clean".

**Moved files**
- A file that moved (or a renamed folder) keeps its row: the faces named by hand, the words read and the vectors stay, and the
  file is not read again. This holds when the app is running too, where the watcher tells one path at a time (the old
  one gone, the new one seen, in any order), and when the two arrive in two rounds (the copy first, the original deleted later).
- A different file that happens to have the size and time of one that went does not get its words: with another name the
  content has to be the same too (docs/SAFETY.md says what is compared when the name stayed).
- Deleting a folder of 30,000 files while the app runs took 43 seconds in a test build and now takes less than one.

**A file that kills the helper**
- Before the helper starts on a file it leaves a mark; a run that finds the mark of a run that died reads that file last
  and alone. If the helper dies on it again, the file is marked "could not be read", with the reason, and left alone until it
  changes or you choose to try it again. The same for the face search and for speech.
- Pictures in formats only Windows can open (HEIC, AVIF, RAW), the pages of scanned PDFs drawn as pictures, and the words
  Windows reads in them are now done by the reader process too. FFmpeg and the speech program stay outside the container
  (docs/SAFETY.md says why).

**Smaller**
- An index locked with a key, opened by a program without the key, is refused with a sentence instead of being set aside as damaged.
- The settings file is written whole and flushed before it replaces the old one, and the one before is kept as
  `config.json.previous`; if the new file cannot be read, that one is used, with the local door switched off, and the window
  says so.

**A file is never lost for good**
- "Move to Recycle Bin" (Exposed secrets) could delete a file for good, without asking, on a network drive, a stick, a
  drive with the Recycle Bin switched off, or when the file did not fit in the bin. Now the file is only touched when
  Windows says it will be recycled, and it counts as moved only when it is in the bin. Otherwise nothing is touched
  and the page says: "This drive has no Recycle Bin, so Effodio left the file where it is."
- Saving the names-and-settings export no longer replaces a file that is not an earlier Effodio export.

**Tidier library**
- In the tidy-up view, every group of copies and every burst of photos now names the one to keep and says why in plain
  words: larger, sharper, less burnt-out light, fewer compression marks, largest file, or no clear difference. It is
  worked out from measures taken on your computer (size in pixels, sharpness, burnt-out light, compression marks), and
  you can choose another picture from the list above the group. Nothing is deleted or moved.
- A copy blown up to more pixels is no longer suggested over the original just for having more pixels. Effodio checks
  whether the extra pixels hold anything (what is lost when the picture goes down to the size of the smaller one and
  back up); where they hold nothing, the size does not count, and the group says "the enlarged copy has no more detail".
- What the file itself still knows now counts: of two pictures of equal quality, the one that keeps the date taken, the
  camera and the place is suggested ("keeps the date taken and place"). When the better picture has lost what another one
  still has, one line says which file has it, because deleting that one loses it.
- Pictures read before this version are measured again in the background the next time Effodio indexes.

**Window**
- The label of a picture on the map goes away when you change the page. The heading above weaker results no longer breaks the
  list for a screen reader.
- What the window has to say when the settings were put back waits until the window is before you, and is in your language.
- Assistants page and the lines that say why an answer was given are set in regular, calmer text.
- In a narrow window the places in the top bar show a soft edge and an arrow on the side where more are, and the arrows
  can be reached with the keyboard.
- On the map, a name never lies on a card, and cards are made smaller instead of lying on each other.
- On the map no card is cut by the edge of the window any more and no two cards touch, at any window size (the cards'
  own rectangles are used, not the distance between their middles); the card under the pointer stays whole in the window.
- A question that is longer than the two lines it is given (it ends in "…") is the name of its field, as well as its
  tooltip, so the whole of it can be reached.
- A question too long for one line above the results, for instance with the detail panel open in a narrow window, shows on up to two lines instead of being cut at the first.

**Calm and fast**
- Indexing rests by itself while a full-screen program or a presentation has the screen, while Windows battery saver is
  on, and while other programs use most of the processor. The window says why, and it goes on by itself when that
  ends. A rest only ever happens between two files, so nothing is cut off. Effodio never looks at window titles or at
  what is being played; it asks Windows only for these three states.
- Assistants: the record shows the latest 8 asks; dates follow the language of the window; no text in the settings
  page is cut off in a narrow window; the question above the answers is made smaller instead of cut when it is long.

**Assistants and the window**
- Settings > Assistants: give an assistant folders and a number of days, see before pressing what it will read and
  until when, copy its key and settings text once, switch it off, remove it, read what it asked and got.
- A file below a granted folder whose path holds `.ssh`, `.aws` or a password manager's folder is no longer given.
  A folder that holds a closed place (AppData moved to another drive) can no longer be granted.
- Answers: a heading, a list mark or the bars of a table are no longer part of the sentence. The answers have air
  between them. The card for words spoken in recordings moved to Settings > Reading files. The buttons in Settings >
  Privacy no longer run together, the top bar stays on one line in a narrow window, the map's folder names stand
  above their pictures, and the Vietnamese texts say "file" everywhere.

**Trust**
- `in:` names whole folders: `in:downloads` no longer finds files in `old-downloads` or `downloads2`.
- Copies of pictures: no limit of 20,000 pictures any more, and the time no longer grows with the square of the
  number of pictures. Files over 256 MB are told apart by size and by their first and last bytes, and read whole
  only when another file looks the same.
- A model file that already has its final name is no longer taken for the right one: its SHA-256 is worked out once,
  remembered with its size and time of change, and worked out again when either changes. A wrong one is replaced.
- Pictures kept for speed (thumbnails, faces, video frames, pages) are written whole or not at all, and one cut short
  by a crash is made again.
- The index is checked each time it is opened for long work, copied once a day (the last three copies are kept in
  `Backups`), and put back from a copy, with a message, when it is found damaged. The damaged file is kept.
- Changing the model of an existing index is one step: a stop in the middle changes nothing.
- The search door's token stops working after 90 days; Settings says so and makes a new one. The door no longer ends
  the app on an odd connection.
- Spoken words: silence, hiss and music give no invented words any more (Whisper's own speech finder, Silero VAD, a
  885 KB download that arrives with the speech kit and is fetched by kits already installed).
- A word made only of a space, or a capital sharp s, is handled the same way in a search and in the index.

**Evidence instead of a chat model**
- The 2.5 GB chat model (Gemma 3) and "Ask your files" are gone; the first start of this version says so and removes
  what they left on the disk. "Answers in your own words" takes its place: it shows exact sentences from your files,
  opened at their place, and says so when nothing is good enough. It never writes text of its own.
- Whether "nothing is good enough" is shown is now decided on English and Vietnamese together (0.73 instead of 0.75
  closeness): numbers in docs/BENCHMARK.md.
- Every result says in plain words why it was found: the words it holds, whether its meaning is close, the name, the
  filters.
- "Strong" no longer means "best of this list": a text result needs a close meaning or all the words. On the repository
  benchmark, 11 of 24 questions without an answer showed a strong result; now 2 do, with recall unchanged. Numbers,
  commands and what is not claimed: docs/BENCHMARK.md.
- A word found in nearly every segment no longer slows a search: at 500,000 segments a query with such a word took
  4.3 s (p95, locked index) and takes 0.23 s.

**Exposed**
- A new page, Exposed, lists private data lying open in your own files: card numbers (checksum and card prefix), bank
  accounts (IBAN checksum and length), US social security numbers and Vietnamese ID numbers (with a word that says what
  they are), keys and tokens by the shapes services issue, private key files, seed phrases (word list and checksum) and
  passwords in notes. It says what a place looks like and where (file, line), never that it is certain.
- The finding holds the place, not the value, and the value is never written to a log, a file name or a picture. It is read
  again from the file only when you press Show, and hidden again after 30 seconds or when you leave the page or the window.
  The words of the file stay in the search index, as those of every file do, encrypted on the disk.
- Nothing is changed by itself. Show in folder, Not a problem, and Move to Recycle Bin (asks first, moves exactly one
  file, and refuses when the file changed or moved since it was found).
- Measured on a generated corpus with hard negatives (order numbers, ISBN, phone lists, hashes, sample keys from
  documentation, random digits); the table is in docs/BENCHMARK.md. Turn it off in the page itself; that forgets what was found.

**Assistants, with your permission**
- Off until you add one. `effodio-helper assistant add` makes an assistant with its own random secret (shown once, only
  a hash is kept), its own folders (never "everything"), an end date, and a switch that works in the middle of a
  connection. It speaks the Model Context Protocol over standard input and output; no network port is opened.
- It can search, read and list the files in its folders, as text marked as untrusted data, in small pieces, at a limited
  rate. Files with an Exposed finding, files not looked at yet, and folders left out of the index are never given.
- A log you can read (which assistant, when, what it asked, which files it got) is kept in the locked index and can be
  emptied.

**Locked index**
- The index, its daily copies, the pictures kept for speed (thumbnails, faces, pages, frames) and the settings (folders,
  the door's token) are encrypted on the disk. The index and its copies use SQLCipher (AES-256, a check on every page)
  under a random key; the key is stored wrapped by Windows for your account (DPAPI), so a stolen or copied disk, another
  account on the computer and a backup or cloud copy of the folder show nothing. A program running as you can still ask
  Windows for the key, and the README says so. Pictures and the export use ChaCha20-Poly1305.
- An index from 0.5 or earlier is locked in place the first time this version starts: a locked copy is written, read back
  and compared table by table, and only then replaces the original, which is overwritten and deleted. Ended at any step,
  short of room on the disk, or with another program holding the file, it loses nothing and finishes at the next start.
  Solid-state disks, file history and cloud sync may keep older copies of the old file where no program can reach.
- A lost key (a reset Windows account, a folder copied to another computer) is told plainly and nothing is deleted or
  replaced: *Read my files again* moves the locked files aside whole and makes a new index. Names given to people, saved
  searches and settings can't be made again, so Settings, Privacy saves them to one file locked by a passphrase
  (Argon2id, ChaCha20-Poly1305) that opens on any computer, and puts them back.
- Windows Hello can be required to open the key (off by default). The wrapping is tested; the Hello prompt itself needs a
  person at the computer and has not been exercised.
- The window keeps no cache or stored data of its own. Files handed to other programs (a recording as sound, the text for
  the answering model) can't be locked: they are zeroed and deleted straight after, and swept at the next start.
- A phrase with a quote inside it reads the same the second time (found by the query property test).
- Proof: `bench/planted.py` plants words in files, a folder name, a saved search and the door's token, and searches the raw
  bytes of everything Effodio wrote and the temporary folder, open, after a kill, and after a restart: none found, and
  the same script finds them in `index.db`, `index.db-wal` and `config.json` of the version before.
- Cost, measured on this PC, processor only. On the benchmark corpus (200 files, three runs each, alternating): search
  p50 21.5 to 23.9 ms before and 21.6 to 21.8 after, p95 30.0 to 39.2 and 30.0 to 30.8, indexing 18.3 to 19.4 s and 18.0
  to 22.0 s, the index 766,224 bytes and 778,512 (+1.6%), start of the search helper 16 to 25 ms and 40 to 149 ms (the
  first includes making the key), the same recall. At 100,000 segments (synthetic vectors): loading the index takes 2.3 s
  instead of 0.5 s, a search by meaning 40 ms instead of 38 ms, a search with a word found in every segment 1.2 s instead
  of 0.27 s. The page check (HMAC) accounts for nearly all of that difference.

**Measuring**
- Baseline of 0.5.0 on the benchmark corpus (200 files, 584 queries with an answer, 24 without; processor only, this
  PC): recall@1 97.6%, recall@10 100%, MRR 0.985; sentences in the other language than the document 92.7% at the
  first place; a search takes 19 ms at the median and 27 ms at the 95th percentile; the helper peaks at 275 MB; 11 of
  the 24 questions with no answer still got a strong result. This version gives the same numbers.
- Search on synthetic vectors (768 numbers each, three segments to a file): 10,000 segments load at once and gain 18 MB
  with a search at 3 ms; 100,000 gain 160 MB, 33 ms; 500,000 take 2.3 s to load, gain 781 MB, 158 ms. A search that
  also has a word found in every segment takes 252 ms at 100,000 and 1.2 s at 500,000; a rare word costs nothing extra.
- `bench/`: a generated corpus (no private or third-party files) with 608 queries in English and Vietnamese, and the
  commands that report recall, MRR, speed and memory; `cargo run --release -p effodio-core --example scale` does the
  same for 10,000 to 500,000 segments. A small version without the model runs in CI.
- Tests: property tests for the readers and parsers, a test that ends the index writer at random moments, a test that
  opens an index made by 0.5.0, and fuzz targets for each reader, the query parser and the door's request parser.

## 0.5.0

**A new look**
- The window is now the space your files are in: the newest in front, the rest behind it, further back the older they
  are. Scroll to go back in time; what you search for flies out of it.
- Your own pictures are there seconds after you choose a folder, before they've been read.
- The map shows the files themselves beside what they resemble, with the names of its parts; come closer, drag, or
  point at one to see what it belongs with.
- Results are a wall of pictures, the best the largest, with everything about the chosen file beside it.
- Copies are part of tidying up, with what each group takes on disk and which of a burst to keep.
- The first launch, the panel, the settings, the people, the albums and the answers follow the same plain, flat look,
  light and dark. The window is solid: no blur behind it any more.
- The app speaks English unless you choose Vietnamese, on the first page or in the settings.

## 0.4.1

- Every library is up to date; this closes three reports against serde_json, which reads the settings and the
  answers of the local door.

## 0.4.0

- One command installs the app with every model and FFmpeg, each checked; a cut-off download goes on where it stopped.
- `effodio` opens the app from any terminal: the installer puts its folder on your PATH, the uninstaller takes it off.
- New app icon: a periodic-table tile for element Ef, Effodio.

**Safer**
- The interface may only open, show, copy or read files in the chosen folders, the app's own folder, or files you
  picked or dropped; network paths and programs are refused, and only the kinds of file Effodio reads are opened.
- ffmpeg reads local files only, even an older one on the PATH.
- Downloads give up when a connection stalls and never read past their known size.
- The watcher no longer reads files reached through links, junctions or hidden folders.
- The local door lets go of its port when closed (changing its token no longer leaves it dead) and answers eight
  requests at a time.

**Sturdier**
- A damaged settings file no longer empties the index; it's kept as `config.json.unreadable`.
- A chosen folder that can't be listed for a moment keeps its files, as an unplugged drive does.
- A malformed RTF file, an HTML page full of `&`, or an Office or EPUB file that unpacks to gigabytes no longer stops
  or stalls indexing.
- A search helper that quits no longer fails a search already sent to the next one.
- Views stop listening when you leave them; the shortcut recorder lets go of the keyboard; the large preview hands the
  focus back when it closes; the result lists have names for screen readers.

**Website**
- The feedback form's server reads at most its limit, and answers bad input with an error instead of failing.

## 0.3.5

The release this list starts from.
