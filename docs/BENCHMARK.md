# Benchmark

Every number below was measured; the commands are listed so anyone can repeat them. The machine is a shared
desktop (i9-14900KS, Windows 11) that other jobs used at the same time, so times carry some noise.

## Repository benchmark (`bench/run.py`)

200 made-up files, 584 questions with an answer in them and 24 questions with none. Model: EmbeddingGemma 2 Q8_0.

    python bench/run.py <corpus folder> <effodio-helper.exe> --models <models> --home <state> --out result.json --rows rows.json --answers

| | before | after |
|---|---|---|
| first result right (recall@1) | 0.976 | 0.976 |
| right file in the first 10 (recall@10) | 1.000 | 1.000 |
| MRR | 0.985 | 0.985 |
| questions with no answer that still show a "strong" result | 11 of 24 | 2 of 24 |
| questions with no answer where the answers page says "nothing good enough" | 15 of 24 | 22 of 24 |
| questions with an answer where the answers page says "nothing good enough" | 5 of 584 | 12 of 584 |
| search time p50 / p95 | 26.6 / 50.1 ms | 17.8 / 27.8 ms |

The "strong" mark was relative to the best result only, so the best result of a question about nothing was always
strong. It now also needs the meaning to be close (cosine 0.69 or more with the question) or every word of the question
to be in the result. The value 0.69 is the lowest first-result cosine among the 584 questions with an answer (0.693);
no question without an answer reaches above 0.685. A sentence is shown as an answer when its score is at least 0.73 (0.75 before Vietnamese was measured),
the point where on this set 99% of the questions with an answer keep one and 78% of those without lose it (on English
XQuAD: 99% and 64%).
The times differ because the runs happened under different machine load; they are not a claim of a faster search.

## Public set: XQuAD (measuring only, CC-BY-SA, not shipped)

`bench/answers.py` indexes each article's paragraphs as files, asks each question, and counts an answer as right when the
sentence given holds the answer text. Every fourth paragraph is left out of the files, and its questions are the
questions without an answer. Source: google-deepmind/xquad at 7d30520c717524000f0d9d2f9c10a069acd9d285
(`xquad.en.json` SHA-256 e4c57d1c9143aaa1c5d265ba5987a65f4e69528d2a98f29d6e75019b10344f29, `xquad.vi.json`
f619a1eb11fb42d3ab0834259e488a65f585447ef6154437bfb7199d85161a04).

English (894 questions with an answer, 296 without):

| | before | after |
|---|---|---|
| right file first / in 10 | 0.960 / 0.999 | 0.960 / 0.999 |
| right sentence given first | 0.822 | 0.817 |
| questions without an answer called strong by search | 282 | 114 |
| questions without an answer met with "nothing good enough" | 14 | 193 |
| questions with an answer met with "nothing good enough" | 0 | 11 |

### Vietnamese XQuAD, split by article

The 48 articles of Vietnamese XQuAD were split in two by article (so no paragraph is in both): the first 24 (632
questions, 476 with an answer) were used to look at the thresholds, the second 24 (558 questions, 418 with an answer)
were kept unseen and read once. Each run writes one row per question to disk and resumes where it stopped.

| | English (all) | Vietnamese, first half | Vietnamese, second half (unseen) |
|---|---|---|---|
| right file first | 0.95 | 0.947 | 0.947 |
| right sentence given first | 0.80 | 0.761 | 0.742 |
| questions with an answer called strong (cosine 0.69) | 0.946 | 0.958 | 0.952 |
| questions without an answer called strong | see above | 67 of 156 | 87 of 140 |
| "nothing good enough" rule at 0.75: with an answer keeps one / without an answer loses it | 0.988 / 0.652 | 0.924 / 0.840 | 0.933 / 0.764 |
| the same at 0.73 (now in use) | 0.997 / 0.517 | 0.968 / 0.737 | 0.957 / 0.643 |

The English threshold 0.75 is worse for Vietnamese: 7 to 8% of Vietnamese questions with an answer were told "nothing
good enough", against about 1% in English. The strong mark (0.69) holds for Vietnamese as it is. One value that serves
both better is 0.73: Vietnamese with an answer lose 4 to 3% instead of 7%, English 0.3% instead of 1.2%, and what is
paid is that fewer questions without an answer are met with "nothing good enough" (English 52% instead of 65%,
Vietnamese 64 to 74% instead of 76 to 84%). The value was chosen on the first half and the English set; on the unseen
half it gives 0.957 and 0.643, close to the first half. A wrong answer shown is worse than silence only for the owner
to judge; the setting trades one for the other and no value removes both. The rows of the second half were produced
by a build that still had 0.75, and the 0.73 row is computed from the saved scores of the same rows, not from a new run.

## Exposed: private data lying open (`crates/core/tests/exposed.rs`, `cargo test -p effodio-core --test exposed -- --nocapture`)

A corpus is generated from a fixed seed: for each kind, short made-up notes that hold one planted value (a card number
with a valid checksum and issuer prefix, an IBAN with valid check digits, a social security number, a Vietnamese ID, a
token of a known shape, a private key block, a seed phrase made from random entropy, a password line), some with a word
about it nearby, some written in groups, and 10% of the cards, social security numbers and ID numbers written bare, with
no word near them (the rules leave those on purpose, so recall for those three kinds is capped at 0.90 by design).
Negatives are the things that look alike: order and tracking numbers that even pass the card checksum, ISBN, EAN and UPC,
phone lists, hashes (also one named like a key), random digits, timestamps, sample keys, cards, IBANs, social security
numbers and seed phrases from documentation, near misses (wrong province, invalid social security areas, a private key
header with no body, a certificate, a UUID), twelve random words of the seed list, and talk about passwords with no
password in it.

The rules were written while looking at seed 7. The numbers below are from seed 987654321, run once afterwards, 500
planted values per kind:

| kind | found | false alarms | missed | precision | recall |
|---|---|---|---|---|---|
| card numbers | 450 | 0 | 50 | 1.000 | 0.900 |
| IBAN | 500 | 3 | 0 | 0.994 | 1.000 |
| US social security numbers | 450 | 0 | 50 | 1.000 | 0.900 |
| Vietnamese ID numbers | 450 | 0 | 50 | 1.000 | 0.900 |
| keys and tokens | 497 | 0 | 3 | 1.000 | 0.994 |
| private key files | 500 | 0 | 0 | 1.000 | 1.000 |
| seed phrases | 500 | 6 | 0 | 0.988 | 1.000 |
| passwords in notes | 500 | 0 | 0 | 1.000 | 1.000 |

The three false IBANs are random country-code-plus-digits strings that pass the 1-in-97 checksum by chance; the six
false seed phrases are runs of twelve random words of the list that pass its 4-bit checksum (1 in 16). Nine false
alarms in all, in 3,500 negative documents, and none for order numbers, ISBN, phone lists, hashes, sample keys or
random digits. This is a generated corpus written by the same hand as the rules:
perfect lines (passwords, private keys) say the corpus is easy there, not that real files are. Real notes hold card
numbers in forms this corpus does not (spaced oddly, split over lines, read by OCR with a wrong digit); a number read
with a wrong digit fails its checksum and is missed. Recordings and videos are not looked at.

## Dates that something depends on (`bench/due_contracts.py`)

Public set: CUAD v1 (510 commercial contracts filed with the SEC, CC BY 4.0, not shipped), in which lawyers marked the clause that
says when the contract ends. 66 of them write a day there, 71 days in all. Effodio is given the plain text of every contract, 40 MB.

```
cargo build --release -p effodio-core --example due
python bench/due_contracts.py CUAD_v1.zip target/release/examples/due.exe
```

| | |
|---|---|
| marked expiry days found | 62 of 71 |
| time for all 510 contracts, one core | 1.7 s |
| dates listed that were not in the marked clause | 215 |

At least three of the nine missed are not the day the contract ends but another day in the marked clause. The set marks only one
kind of date, so the 215 others are not mistakes by themselves: one hundred of them, drawn at random after the last
change of the rules, were read by hand. 92 are a day something ends, must be paid or must be done by; most of the other eight are the
ends of accounting periods. The same person wrote the rules and read the hundred, and an earlier hundred was used to improve
the rules, so some lines may have been in both.

Contracts are long and formal. Bills, letters and Vietnamese papers were tried only on made-up examples (the unit tests). Not found,
on purpose: a day described and not written ("thirty days after delivery"), and a date with no word beside it that says what it is for.

## Windows ML: tried, not used

Windows ML runs a model through ONNX Runtime and can use a neural processor (NPU). Tried on 30 December 2026 with ONNX Runtime
1.24.4 and the ONNX files of the same model (onnx-community/embeddinggemma-2-ONNX), one passage of 388 tokens, twenty rounds,
Core i9-14900KS and GeForce RTX 3080:

| | ONNX Runtime | llama.cpp, as shipped |
|---|---|---|
| processor, 8-bit weights, 8 threads | 397 ms | 263 ms |
| graphics card (DirectML, 16-bit / Vulkan, 8-bit) | 20.9 ms | 15.5 ms |
| pictures on the graphics card | the picture part of the model stops with an error | 52 ms |

The vectors agree, so it could be swapped in, but it is slower here and pictures did not run on the card. This computer has no NPU, so
nothing is known about one, and Effodio does not claim to use it.

## Time at scale (`crates/core/examples/scale`, release, locked index, synthetic vectors)

Time of one search in milliseconds, p50 / p95.

| segments | meaning, before | meaning, after | query with a common word, before | after |
|---|---|---|---|---|
| 100,000 | 35.5 / 38.0 | 38.3 / 46.5 | 813 / 843 | 43.6 / 52.6 |
| 500,000 | 176.3 / 193.8 | 187.9 / 198.6 | 3,981 / 4,327 | 221.7 / 233.0 |

Plain (unlocked) index: 100,000 segments, meaning 35.9 / 39.0 before and 36.2 / 40.7 after, common word 266 / 287
before and 38.9 / 43.4 after; 500,000 segments, meaning 183.9 / 193.7 before and 173.3 / 186.8 after, common word
1,324 / 1,401 before and 188.4 / 206.0 after. A query made only of a common word: 54.9 / 71.9 ms at 100,000 and
211.6 / 225.0 ms at 500,000 (locked).

A word found in more than 5% of the segments (at least 500) is left out of the keyword step when the question holds a
rarer word, and otherwise only the newest 2,000 segments holding it are looked at. This costs nothing on the 200-file
benchmark (no word reaches the 500 floor).

## A new reader for every file: what it costs

Processor time of all processes together, three rounds in turns with a build that kept one reader for all files (4ebc88b).

| | one reader | a new one for each file | |
|---|---|---|---|
| 5,000 made-up files, a stand-in for the model (3,501 readers) | 76.0 s (74.6 to 77.3) | 101.9 s (100.0 to 104.9) | +34% |
| 200 of them with the real model on the processor (about 140 readers) | 1,076 s (1,015 to 1,170) | 1,163 s (1,121 to 1,198) | +8% |

The first row is the cost itself, about 7 ms for each file that needs the reader. In the second row the model takes nearly all the
time; the rounds of one build differ by more than the two builds do, so the 8% is not a measure of the readers, which
account for about one second of it. With the model on a graphics card, the processor does less and the share is larger;
that was not measured.

## Windows change journal: tried, taken out

Reading the NTFS change journal at start, to list again only the folders that changed, was built and checked equal to a full walk (made-up tree of 20,000 files in 400 folders; before each of 10 starts, 1,200 random changes to files and 6 folder changes, on a drive other programs were writing to). It needed no crawl in 10 of 10 starts, but it took 5.03 s on average (4.85 to 5.15) against 0.133 s (0.115 to 0.149) for the full walk, because the changes touch 380 to 393 of the 400 folders and each of those is listed again. Warm only: the file cache could not be emptied without administrator rights, so a cold start on a slow disk was not measured. Because it is not clearly shorter, it is not in the program.

## Best picture of a group (`crates/core/tests/best.rs`, release)

Which picture of a group of near copies is suggested to keep. Measures are taken on the processor, once per picture, when it is read: size in pixels, whether the extra pixels hold any detail, edge sharpness at the same scale (set against the picture's own tonal spread), share of burnt-out or crushed pixels, block marks of JPEG compression, bytes per pixel between pictures of about the same size, and what the file still knows (date taken, camera, place). The face model is not used, and nothing says "eyes open". Nothing is deleted or moved by it.

**Do the extra pixels hold anything?** Six windows of the full-size picture are shrunk by 1.25, 1.5, 1.75, 2, 2.5, 3 and 4 and enlarged again, and what is lost is set against what is lost going down by 8. A picture that was only enlarged loses almost nothing going down by up to the factor it was enlarged by, however many pixels it has. For a pair of pictures, the larger one's pixels count only if what it loses going down to the size of the smaller one is at least 0.3 of what a picture that really has those pixels loses (that share, 0.3, was chosen on the first 80 photographs below). Where they do not count, the larger picture is treated as an enlarged copy: it is not held up as the one the others are measured against, and it loses to a smaller one.

Test: 160 free photographs (CC0, Wikimedia Commons, 1,600 pixels wide), the first 80 used to choose the 0.3 and the second 80 kept apart. Each is saved at quality 92 and copied ten ways, each copy in a group with the original: shrunk to half, blurred (sigma 2.5), over-exposed (brightness x1.7 + 25), compressed (quality 18), and enlarged by a bicubic filter, a Lanczos filter and a bicubic filter followed by sharpening, each at 1.5 and at 2 times (quality 92). The original has to be chosen. Its place in the group alternates; a last group holds the original with all ten copies.

| copy | first 80 | second 80 (not used to choose) | before (extra pixels always count) |
|---|---|---|---|
| shrunk | 73 of 80 | 74 of 80 | 160 of 160 |
| blurred | 78 of 80 | 80 of 80 | 158 of 160 |
| over-exposed | 79 of 80 | 80 of 80 | 159 of 160 |
| compressed | 79 of 80 | 80 of 80 | 159 of 160 |
| enlarged, bicubic x1.5 | 78 of 80 | 69 of 80 | 0 of 160 |
| enlarged, Lanczos x1.5 | 79 of 80 | 69 of 80 | 0 of 160 |
| enlarged, sharpened x1.5 | 73 of 80 | 66 of 80 | 0 of 160 |
| enlarged, bicubic x2 | 79 of 80 | 74 of 80 | 0 of 160 |
| enlarged, Lanczos x2 | 79 of 80 | 73 of 80 | 0 of 160 |
| enlarged, sharpened x2 | 77 of 80 | 66 of 80 | 0 of 160 |
| the original with all ten copies | 66 of 80 | 57 of 80 | 0 of 160 |

The old four copies: 623 of 640 groups (97.3%; it was 636 of 640 before, 99.4%). The six enlarged copies: 882 of 960 (91.9%; it was 0 of 960: an enlarged copy always won as "larger", because sharpness is compared at the same scale). On the second half alone the enlarged copies are 417 of 480 (86.9%), on the first 465 of 480 (96.9%): the share was chosen on the first half, so the second half is the number to expect on photographs not seen.

What goes wrong, and why it cannot be fully mended: a photograph that is soft to begin with (out of focus, smoothed by a phone) holds no more detail at its full size than its own half-size copy does, which is the same signature as an enlarged copy. In those groups the shrunk copy is suggested (7 of 80 on the first half and 6 of 80 on the second): it has the same detail in less space, but it is not "the original". Enlarging with sharpening puts detail back that was not there, so those copies are caught least often (66 of 80 on the second half). Between 0.1 and 0.35 the share trades one kind of miss for the other; the table for each limit is printed by the test. The time the extra measure takes was not timed separately.

**What the file knows.** The same 160 photographs, the originals given a date taken, a camera and a place (written as EXIF), copies from messengers and editors given none. Of two pictures of equal quality the one that still has them is suggested; when the better picture has lost what another still has, the suggestion says which file has it.

| group of two | right | warning "this file still has the date and place" |
|---|---|---|
| equal quality, one lost the date, camera and place | 160 of 160 | none needed |
| the original (with them) and a messenger copy (3/4 size, quality 70, none) | 145 of 160 | none while the original is suggested; given in the 15 groups where the copy was suggested |
| the better picture lost them, a half-size copy has them | 147 of 160 suggested the better one | in all 147, naming the right file |
| nobody has them | 147 of 160 | none (no warning that is not true) |

The 13 to 15 misses in the last three rows are the soft photographs of the table above, suggested the other way for the same reason.

Not done: the 30 groups judged by eye from free series of real shots. No free series of near-identical shots was found among the CC0 files tried, and groups of numbered files with one title were different views, not repeats. Nor were real messenger copies tried: the "messenger" copy here is made by shrinking and compressing, so it says the measures work, not that every pair of real shots is judged right.

## What is not claimed

- XQuAD paragraphs are short and clean; real files are not. The numbers say how the method behaves, not how many of
  your questions it will answer.
- The 0.69 value was chosen on the repository questions it is reported on. The 0.73 value was chosen looking at the repository questions, the English XQuAD questions and the first half of
  the Vietnamese ones; no set was kept apart for it, so the "after" columns are
  not a test on unseen data.
