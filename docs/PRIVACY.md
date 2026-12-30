# Privacy

Effodio works on your computer and keeps what it learns there.

- **Your files stay put.** Reading, indexing and searching all happen on your machine. Nothing you index is
  uploaded, and there is no account and no telemetry.
- **It stays out of the way.** Indexing rests by itself while a full-screen program or a presentation has the screen,
  while battery saver is on, and while other programs use most of the processor, and goes on when that ends. It only
  asks Windows for those states; it never looks at window titles or at what you play.
- **What Effodio keeps is locked on the disk.** The index (names of your files, the words and pictures read from
  them, the vectors), its copies, your settings and the pictures it keeps for speed are encrypted with a random key.
  The key is stored wrapped by Windows for your account only (DPAPI); there is no password to remember. See
  [what is locked](#what-is-locked-and-what-is-not) below, and what that does and does not protect you from.
- **Faces are off until you turn them on.** With People on, Effodio finds the faces in your photos and keeps a
  short description of each in the index beside the files, on this computer only, so that a name you give once
  finds that person again. "Forget every face" in People deletes all of it, names included. If you share your
  computer or your index, the people in your photos are in it too: turn it on only where that's fine.
- **Dates come from the index.** Effodio looks for them in the text it has already read, and keeps the day, its sentence and
  the page in the same locked index. Turning the page off removes them. A Windows notice, off until you switch it on, shows
  the kind of date and the file's name, never the sentence. A calendar file you save is a plain file: it holds the
  sentences and is no longer locked.
- **Answers and spoken words run locally.** The answers come from the search model that is already installed; the speech
  model is a download you ask for. After that, questions, answers and transcripts never leave the machine.
- **When it does go online.** To download the models and tools (from Hugging Face and GitHub, and from ModelScope, run by Alibaba,
  only when Hugging Face does not deliver; like any website, each sees the address of the computer that downloads), and
  once at start to ask effodio.nhaajt.com for the latest version number, which sends nothing about you and can be
  switched off in Settings. The local door for other tools is off by default, listens on this computer only and
  needs a token.
- **Feedback is yours to send.** The form on the website sends only what you type into it.

### What is locked, and what is not

**Protected against:** a stolen or copied disk or laptop; another Windows account on this computer; a backup, a cloud
sync or a disk image of Effodio's folder (`%LOCALAPPDATA%\\app.effodio.search`) that ends up somewhere else, because the
key only opens on your account on your computer.

**Not protected against:** a program that runs as you. Windows gives it the same key it gives Effodio. This is true of
every program that keeps a key for you without asking you for a password, and it is the honest limit of this lock.
The files in your folders are not touched or locked: Effodio only locks what it keeps itself.

**Windows Hello (off by default, Settings, Privacy).** With it on, the key can't be unwrapped at all without your face,
fingerprint or PIN, not even by a program running as you while Effodio is closed. While Effodio is open the key is in
its memory, so a program that can read that memory still gets it. I could test the wrapping, but not the prompt itself,
which needs a person at the computer.

**If the key is lost** (a Windows account that was reset or removed, a copy of the folder moved to another
computer): Effodio says so and nothing is deleted. The index only holds what was read from your files, so *Read my
files again* makes it again; the old locked files are kept in a folder beside it. What cannot be made again is what you
made by hand: the names you gave people, your saved searches and your settings. *Settings, Privacy, Save to a file*
writes them to one file locked by a passphrase you choose (Argon2id, then ChaCha20-Poly1305), which opens on any
computer. Keep it somewhere safe; without the passphrase nobody can read it, including you.

**Updating from an index in the clear (0.5 and earlier).** The first start of this version locks the index in place: a
locked copy is written, read back and compared table by table with the original, and only then does it replace it. A stop
at any step (power cut, Task Manager) is picked up at the next start, and the original is never removed before the copy
has been proven. If the disk lacks room for the copy, nothing changes and the start says how much room is needed. After
it succeeds the plain file is overwritten with zeros and deleted. Solid-state disks, Windows' file history, restore
points and cloud sync may still hold older copies of the old file in places no program can reach, and a program cannot
promise otherwise; to be sure, encrypt the whole drive (BitLocker) and clear the old version's backups.

| File (under Effodio's folder) | What it holds | Locked? |
|---|---|---|
| `index.db`, `index.db-wal`, `index.db-shm` | file names, words, vectors, face descriptions, people's names, saved searches | Yes, SQLCipher (AES-256 with a per-page check), key in memory only; no temporary files are made (sorting stays in memory) |
| `Backups\index-1..3.db` | daily copies of the index | Yes, the same key, page for page |
| `Backups\damaged-*.db` | a damaged index, kept for you | Yes, it was locked when it was made |
| `key.bin` | the key | Wrapped by Windows for your account (and for Windows Hello when on) |
| `config.json` | folders chosen, rules, hotkey, the door's token (the settings you had before your last change are kept beside it as `config.json.previous`, and used, with a note in the window and the local door switched off, if it cannot be read) | Yes, wrapped by Windows for your account |
| `Cache\thumbs`, `faces`, `pages`, `frames` | pictures cut from your files | Yes, each file ChaCha20-Poly1305 under a key made from the main one; the window gets them through the app, not as files |
| `Cache\work` | a recording as sound, for the few minutes another program needs it | **No**: those programs can only read a plain file. Zeroed and deleted right after, and anything a stop left behind is removed at the next start |
| `Cache\examples` | a picture you dropped to search by | **No**: the search reads it as a file; removed at the next start after 10 minutes |
| `speed.json` | seconds per picture on your processor and graphics card | No: nothing of yours in it |
| `Models\*` and `verified.json` | the models and tools, their checksums | No: downloads, nothing of yours in them |
| The window's own data (`EBWebView`) | the web view's settings; Effodio keeps no history or search words in it | No: not Effodio's, and nothing private is put in it |

What the person typed into the window is not saved anywhere. The proof is `bench/planted.py`: it plants words in files,
in a folder's name, in a saved search and in the door's token, reads them, and searches the raw bytes of everything on
disk (and the temporary folder) while Effodio is running, after it was ended without warning, and after it started again.
