// How a file looks: as a picture on a wall, as a line in the panel's list, beside the wall with everything known about
// it, and alone over everything. Shared by every page.

import * as api from "./api";
import { Hit, Kind, Moment } from "./api";
import { ratioOf } from "./field";
import { t } from "./i18n";
import { bytes, clock, day, fileName, folderOf, h, icon, marked, markWords, place, reason, toast } from "./ui";

/** What every list of files gives. */
export interface FileLike {
  file: number;
  path: string;
  kind: Kind;
  size: number;
  modified: number;
  info?: Record<string, string | number>;
}

/** A file that wasn't searched for, as something the sheet can show. */
export const asHit = (file: FileLike): Hit => ({
  file: file.file, path: file.path, kind: file.kind, size: file.size, modified: file.modified, info: file.info ?? {},
  score: 0, z: null, cosine: null, words: 0, segment: -1, segment_kind: "name", loc: null, loc_end: null, excerpt: null, strong: true,
});

let rotaeKnown: Promise<boolean> | null = null;
const hasRotae = () => (rotaeKnown ??= api.rotaeHere().catch(() => false));

export function report(error: unknown): void {
  toast(typeof error === "string" ? error : error instanceof Error ? error.message : t("error.generic"));
}

/** Opens a result where it matched: at its page or its second. */
export function openHit(hit: Hit): Promise<void> {
  const page = hit.segment_kind === "page" ? hit.loc : null;
  const second = hit.segment_kind === "sound" || hit.segment_kind === "frame" ? hit.loc : null;
  return api.openResult(hit.path, page, second);
}

// ---- A file as a picture

export interface Tile {
  element: HTMLElement;
  shot: HTMLElement;
  file: number;
  /** Its width by its height; `onRatio` hears when the picture says otherwise. */
  ratio: number;
  onRatio?: () => void;
}

/** The picture of a file. Writing shows its own words, sound the second it matched. */
function shotOf(hit: Hit, side: number, tile: Tile): HTMLElement {
  const shot = h(`div.shot.${hit.kind}`);
  const show = (url: string) => {
    const image = h("img", { alt: "", decoding: "async", draggable: false });
    image.onload = () => {
      shot.prepend(image);
      const ratio = Math.min(2.4, Math.max(0.5, image.naturalWidth / image.naturalHeight));
      if (Math.abs(ratio / tile.ratio - 1) > 0.06) {
        tile.ratio = ratio;
        tile.onRatio?.();
      }
      requestAnimationFrame(() => shot.classList.add("ready"));
    };
    image.src = url;
  };
  const plain = () => api.thumbnail(hit.path, side).then(show, () => {});
  const here = hit.kind === "image" || hit.kind === "screenshot" ? api.small.get(hit.path) : undefined;
  if (here) shot.style.background = `url("${here}") 50% / cover`;
  if (hit.kind === "doc" || hit.kind === "audio") {
    shot.classList.add("ready", "words");
    if (hit.kind === "audio") shot.append(h("b", hit.loc !== null ? clock(hit.loc) : hit.info.duration ? clock(Number(hit.info.duration)) : ""));
    const words = h("p");
    if (hit.excerpt) words.innerHTML = marked(hit.excerpt);
    else words.textContent = fileName(hit.path);
    shot.append(words);
  } else if (hit.kind === "pdf") {
    api.pageImage(hit.path, hit.segment_kind === "page" ? (hit.loc ?? 1) : 1, side * 2).then((page) => show(api.cacheUrl(page.path)), plain);
  } else if (hit.kind === "video" && hit.segment_kind === "frame" && hit.loc !== null) {
    // The frame that matched, not the video's first one.
    api.frameImage(hit.path, hit.loc, 640).then((frame) => show(api.cacheUrl(frame.path)), plain);
  } else {
    void plain();
  }
  return shot;
}

export interface TileLook {
  side?: number;
  sub?: string;
  label?: string | null;
  onclick?: () => void;
}

/** A file on a wall: its picture, its name and a line under it. */
export function tileOf(hit: Hit, look: TileLook = {}): Tile {
  const tile: Tile = { element: h("div"), shot: h("div"), file: hit.file, ratio: hit.kind === "doc" ? 1.3 : ratioOf(hit) };
  tile.shot = shotOf(hit, look.side ?? 256, tile);
  const label = look.label === undefined ? place(hit) : look.label;
  if (label && hit.kind !== "audio") tile.shot.append(h("span.tag", label));
  const caption = h("div.caption", h("b", fileName(hit.path)), h("small", look.sub ?? folderOf(hit.path)));
  tile.element = look.onclick
    ? h("button.tile", { type: "button", title: hit.path, onclick: look.onclick }, tile.shot, caption)
    : h("div.tile", { title: hit.path }, tile.shot, caption);
  return tile;
}

export interface WallLook {
  /** The height of the pictures in a row. */
  height: (row: number, width: number) => number;
  /** The first picture stands beside two rows of others. */
  hero?: boolean;
  /** Only this many rows, and a way to the rest. */
  rows?: number;
}

export function splitLabel(text: string, below: Tile[]): HTMLElement {
  const label = h("h3.split", { role: "presentation", id: "split-label" }, text);
  for (const tile of below) tile.element.setAttribute("aria-describedby", "split-label");
  return label;
}

const GAP = 14;
const CAPTION = 46;

/** Pictures in rows that fill the width, each at its own proportions. The nearer to what was asked, the larger. */
export class Wall {
  readonly element = h("div.wall");
  private tiles: Tile[] = [];
  private split: { at: number; label: HTMLElement } | null = null;
  private boxes: { x: number; y: number; w: number; h: number }[] = [];
  private width = 0;
  private timer = 0;

  constructor(private look: WallLook) {
    new ResizeObserver(() => {
      if (Math.abs(this.element.clientWidth - this.width) > 1) this.layout();
    }).observe(this.element);
  }

  /** Shows `tiles`; those from `at` on stand under a heading of their own. */
  set(tiles: Tile[], split: { at: number; text: string } | null = null): void {
    this.tiles = tiles;
    this.split = split && split.at > 0 && split.at < tiles.length ? { at: split.at, label: splitLabel(split.text, tiles.slice(split.at)) } : null;
    for (const tile of tiles) {
      tile.onRatio = () => {
        clearTimeout(this.timer);
        this.timer = window.setTimeout(() => this.layout(), 60);
      };
    }
    this.element.replaceChildren(...(this.split ? [this.split.label] : []), ...tiles.map((tile) => tile.element));
    this.layout();
  }

  private layout(): void {
    const width = (this.width = this.element.clientWidth);
    if (!width) return;
    this.boxes = [];
    let y = 0;
    let row = 0;
    const end = this.tiles.length;
    const strong = this.split?.at ?? end;
    // How many of the files from `start` on fill a row best.
    const fill = (start: number, stop: number, room: number, height: number) => {
      let sum = 0;
      let best = 1;
      let off = Infinity;
      for (let index = start; index < stop; index++) {
        sum += this.tiles[index].ratio;
        const count = index - start + 1;
        const wide = sum * height + GAP * (count - 1);
        const miss = Math.abs(Math.log(wide / room));
        if (miss < off) [off, best] = [miss, count];
        if (wide > room * 1.6) break;
      }
      return best;
    };
    const line = (start: number, count: number, x: number, room: number, height: number, last: boolean) => {
      const ratios = this.tiles.slice(start, start + count).reduce((sum, tile) => sum + tile.ratio, 0);
      let stretch = (room - GAP * (count - 1)) / (ratios * height);
      // A last row that can't fill the width stays as it is.
      if (last && stretch > 1.25) stretch = 1;
      for (let index = start; index < start + count; index++) {
        const w = this.tiles[index].ratio * height * stretch;
        this.boxes[index] = { x, y, w, h: height };
        x += w + GAP;
      }
    };
    const rows = (from: number, stop: number) => {
      let start = from;
      while (start < stop && (!this.look.rows || row < this.look.rows)) {
        const height = this.look.height(row, width);
        const count = fill(start, stop, width, height);
        line(start, count, 0, width, height, start + count >= stop);
        start += count;
        y += height + CAPTION + GAP;
        row++;
      }
      return start;
    };
    let start = 0;
    if (this.look.hero && strong >= 4 && width > 620) {
      const height = this.look.height(0, width) * 1.62;
      const first = Math.min(this.tiles[0].ratio * height, width * 0.56);
      const half = (height - CAPTION - GAP) / 2;
      const room = width - first - GAP;
      this.boxes[0] = { x: 0, y: 0, w: first, h: height };
      const upper = fill(1, strong, room, half);
      const lower = 1 + upper < strong ? fill(1 + upper, strong, room, half) : 0;
      line(1, upper, first + GAP, room, half, lower === 0);
      if (lower) {
        y = half + CAPTION + GAP;
        line(1 + upper, lower, first + GAP, room, half, 1 + upper + lower >= strong);
      }
      start = 1 + upper + lower;
      y = height + CAPTION + GAP;
      row = 1;
    }
    let shown = rows(start, strong);
    if (this.split) {
      this.split.label.style.transform = `translateY(${y + 18}px)`;
      y += 66;
      row = 3;
      shown = rows(strong, end);
    }
    this.element.style.height = `${Math.max(0, y - GAP)}px`;
    this.tiles.forEach((tile, index) => {
      const box = this.boxes[index];
      tile.element.hidden = index >= shown || !box;
      if (!box || index >= shown) return;
      const style = tile.element.style;
      style.left = `${box.x}px`;
      style.top = `${box.y}px`;
      style.width = `${box.w}px`;
      tile.shot.style.height = `${box.h}px`;
      tile.shot.style.setProperty("--lines", String(Math.max(1, Math.floor((box.h - (tile.shot.classList.contains("audio") ? 76 : 26)) / 19))));
    });
    this.shown = shown;
  }

  /** How many of the files there's room for. */
  shown = 0;

  /** The file beside, above or below another. */
  step(index: number, key: "left" | "right" | "up" | "down"): number {
    const from = this.boxes[index];
    if (key === "left" || key === "right" || !from) return index + (key === "left" || key === "up" ? -1 : 1);
    const middle = from.x + from.w / 2;
    let best = index;
    let nearest = Infinity;
    this.boxes.forEach((box, other) => {
      const away = key === "down" ? box.y - (from.y + from.h) : from.y - (box.y + box.h);
      if (away < 0 || other === index) return;
      const aside = Math.max(0, box.x - middle, middle - box.x - box.w);
      const far = away * 4 + aside;
      if (far < nearest) [nearest, best] = [far, other];
    });
    return best;
  }
}

const still = matchMedia("(prefers-reduced-motion: reduce)");

/** Moves each picture to its place from where it stood before (`origin`), or brings it up where it is. */
export function fly(tiles: Tile[], origin: (file: number) => DOMRect | null): void {
  if (still.matches) return;
  tiles.slice(0, 60).forEach((tile, index) => {
    if (tile.element.hidden) return;
    const to = tile.shot.getBoundingClientRect();
    if (to.top > innerHeight || !to.width) return;
    const from = origin(tile.file);
    const timing = { duration: 560, delay: Math.min(index, 14) * 16, easing: "cubic-bezier(.2,.9,.2,1)", fill: "backwards" as const };
    if (from) {
      if (Math.abs(from.x - to.x) + Math.abs(from.y - to.y) + Math.abs(from.width - to.width) < 2) return;
      tile.shot.animate(
        [{ transformOrigin: "0 0", transform: `translate(${from.x - to.x}px, ${from.y - to.y}px) scale(${from.width / to.width}, ${from.height / to.height})` }, { transformOrigin: "0 0", transform: "none" }],
        timing,
      );
      tile.element.querySelector(".caption")?.animate([{ opacity: 0 }, { opacity: 0, offset: 0.6 }, { opacity: 1 }], timing);
    } else {
      tile.element.animate([{ opacity: 0, transform: "scale(.9)" }, { opacity: 1, transform: "none" }], { ...timing, duration: 380 });
    }
  });
}

// ---- A file as a line, in the panel

export function row(hit: Hit): Tile {
  const tile = tileOf(hit, { label: null });
  const where = place(hit);
  const sub = h("small");
  if (hit.excerpt) sub.innerHTML = marked(hit.excerpt);
  else sub.textContent = folderOf(hit.path);
  if (hit.kind === "doc") tile.shot.querySelector("p")!.textContent = fileName(hit.path).split(".").pop() ?? "";
  if (hit.kind === "audio") tile.shot.querySelector("p")?.remove();
  tile.element = h("div.row", { title: hit.path }, tile.shot, h("div.caption", h("b", fileName(hit.path)), sub), where ? h("span.where", where) : null);
  return tile;
}

// ---- The sheet beside: one file, and everything to do with it

function facts(hit: Hit): string {
  const taken = hit.info.taken ? String(hit.info.taken).slice(0, 10).replace(/:/g, "-") : null;
  return [
    t(`one.${hit.kind}`),
    hit.info.width && hit.info.height ? `${hit.info.width} × ${hit.info.height}` : null,
    hit.info.duration ? clock(Number(hit.info.duration)) : null,
    bytes(hit.size),
    day(taken && !Number.isNaN(Date.parse(taken)) ? Date.parse(taken) / 1000 : hit.modified),
    hit.info.camera ? String(hit.info.camera) : null,
  ].filter(Boolean).join(", ");
}

/** Where in a recording the words match, as high as they match; a click goes there. */
function momentStrip(hit: Hit, found: Moment[], media: HTMLMediaElement | null): HTMLElement {
  const total = Math.max(Number(hit.info.duration) || 0, ...found.map((m) => m.loc_end ?? m.loc + 3), 1);
  const strip = h("div.moments");
  const top = Math.max(2.5, ...found.map((m) => m.z));
  for (const moment of found) {
    const strength = Math.max(0, Math.min(1, (moment.z - 0.5) / (top - 0.5)));
    if (strength <= 0.04) continue;
    const width = moment.kind === "sound" ? ((moment.loc_end ?? moment.loc + 30) - moment.loc) / total : 3 / total;
    strip.append(
      h("i", {
        title: clock(moment.loc),
        style: { left: `${(moment.loc / total) * 100}%`, width: `max(3px, calc(${width * 100}% - 1px))`, height: `${12 + strength * 88}%`, opacity: String(0.35 + strength * 0.65) },
        onclick: (event: Event) => {
          event.stopPropagation();
          if (!media) return;
          media.currentTime = moment.loc;
          void media.play();
        },
      }),
    );
  }
  const head = h("b");
  strip.append(head);
  const follow = () => (head.style.left = `${((media?.currentTime ?? hit.loc ?? 0) / total) * 100}%`);
  follow();
  media?.addEventListener("timeupdate", follow);
  strip.addEventListener("click", (event) => {
    if (!media) return;
    const box = strip.getBoundingClientRect();
    media.currentTime = ((event.clientX - box.left) / box.width) * total;
  });
  return h("div.strip", strip, h("div.ends", h("span", "0:00"), h("span", clock(total))));
}

export interface SheetActions {
  similar(hit: Hit): void;
  thread?(hit: Hit): void;
  /** Something more to show under the buttons (the faces in a photo). */
  more?(hit: Hit): HTMLElement | null;
  /** There's a way to put the sheet away. */
  close?(): void;
}

export class Sheet {
  private shown = 0;
  /** The picture that's up, and of which file and page: it stays when another search finds the same one. */
  private up: { key: string; stage: HTMLElement } | null = null;
  constructor(private container: HTMLElement, private actions: SheetActions) {}

  clear(): void {
    this.shown += 1;
    this.up = null;
    this.container.replaceChildren();
  }

  show(hit: Hit, query: string): void {
    const token = ++this.shown;
    const current = () => token === this.shown;
    const key = `${hit.path}|${hit.loc ?? ""}|${hit.segment_kind}`;
    const same = this.up?.key === key && hit.kind !== "audio" && hit.kind !== "video" ? this.up.stage : null;
    const stage = same ?? h(`div.stage.${hit.kind}`);
    this.up = { key, stage };
    const extra = h("div.extra");
    let media: HTMLMediaElement | null = null;

    const picture = (url: string) => {
      const image = h("img", { alt: "" });
      image.onload = () => this.up?.stage === stage && stage.replaceChildren(image);
      image.src = url;
    };
    const fallback = () => void api.thumbnail(hit.path, 768).then(picture, () => {});

    if (same) {
      // It's up already.
    } else if (hit.kind === "image" || hit.kind === "screenshot") {
      stage.style.aspectRatio = String(ratioOf(hit));
      stage.classList.add("opens");
      stage.addEventListener("click", () => lightbox(hit, query));
      const small = api.small.get(hit.path);
      if (small) stage.style.background = `url("${small}") 50% / cover`;
      picture(api.fileUrl(hit.path));
    } else if (hit.kind === "pdf") {
      stage.style.aspectRatio = "0.95";
      stage.classList.add("opens");
      stage.addEventListener("click", () => lightbox(hit, query));
      api.pageImage(hit.path, hit.segment_kind === "page" ? (hit.loc ?? 1) : 1, 1100).then((page) => picture(api.cacheUrl(page.path)), fallback);
    } else if (hit.kind === "video") {
      const video = h("video", { controls: true, preload: "metadata", playsInline: true });
      video.src = `${api.fileUrl(hit.path)}#t=${hit.loc ?? 0}`;
      video.onerror = fallback;
      stage.style.aspectRatio = String(ratioOf(hit));
      stage.replaceChildren(video);
      media = video;
    } else if (hit.kind === "audio") {
      const audio = h("audio", { controls: true, preload: "metadata" });
      audio.src = `${api.fileUrl(hit.path)}#t=${hit.loc ?? 0}`;
      stage.append(h("b", hit.loc !== null ? clock(hit.loc) : hit.info.duration ? clock(Number(hit.info.duration)) : ""), audio);
      media = audio;
    } else {
      stage.append(h("b", fileName(hit.path)));
    }

    if (media && query.trim() && hit.segment >= 0) {
      const asked = media;
      api.moments(hit.file, query).then(({ moments }) => {
        if (current() && moments.length > 1) extra.append(momentStrip(hit, moments, asked));
      }, () => {});
    }

    const quote = h("p.quote", { hidden: !hit.excerpt });
    if (hit.excerpt) quote.innerHTML = marked(hit.excerpt);
    // The whole passage, page or text read in a picture, once it arrives.
    if (hit.segment >= 0 && (hit.segment_kind === "chunk" || hit.segment_kind === "page" || hit.segment_kind === "ocr")) {
      api.segmentText(hit.segment).then(({ text }) => {
        if (!current() || !text) return;
        quote.hidden = false;
        quote.innerHTML = markWords(text.length > 2400 ? `${text.slice(0, 2400)}…` : text, query);
        const first = quote.querySelector<HTMLElement>("mark");
        if (first) quote.scrollTop = first.offsetTop - quote.offsetTop - 40;
      }, () => {});
    }

    const { similar, thread, more, close } = this.actions;
    const where = place(hit);
    const rotae = h("button.button", { type: "button", hidden: true, onclick: () => void api.rotaeOpen(hit.path).catch(report) }, t("action.rotae"));
    void hasRotae().then((here) => (rotae.hidden = !here));
    this.container.replaceChildren(
      stage,
      extra,
      h("h2", fileName(hit.path)),
      h("p.facts", facts(hit)),
      hit.segment >= 0 ? h("p.why", [reason(hit), where].filter(Boolean).join(", ")) : "",
      h("button.button.primary", { type: "button", onclick: () => void openHit(hit).catch(report) }, t("action.open")),
      h(
        "div.acts",
        h("button.button", { type: "button", onclick: () => similar(hit) }, t("action.similar")),
        h("button.button", { type: "button", onclick: () => void api.reveal(hit.path).catch(report) }, t("action.reveal")),
        thread ? h("button.button", { type: "button", onclick: () => thread(hit) }, t("action.thread")) : null,
        h("button.button", { type: "button", onclick: () => void api.copyFiles([hit.path]).then(() => toast(t("action.copied")), report) }, t("action.copy")),
        rotae,
      ),
      quote,
      more?.(hit) ?? "",
      h("p.path", hit.path),
      close ? h("button.shut", { type: "button", title: t("action.close"), "aria-label": t("action.close"), onclick: close }, icon("close", 18)) : "",
    );
    this.container.scrollTop = 0;
  }
}

/** A result alone over everything, at its page or moment. Escape, Space or a click closes it. */
let closeLightbox: (() => void) | null = null;

export function lightbox(hit: Hit, query: string): void {
  // The one open before is closed properly, its key listener with it.
  closeLightbox?.();
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = h("div.lightbox", { tabIndex: -1, role: "dialog", "aria-modal": "true", "aria-label": fileName(hit.path) });
  const close = () => {
    overlay.remove();
    window.removeEventListener("keydown", onKey, true);
    if (closeLightbox === close) closeLightbox = null;
    // Back to where the keyboard was, if that's still there.
    if (opener?.isConnected) opener.focus({ preventScroll: true });
  };
  closeLightbox = close;
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape" || event.key === " ") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  };
  overlay.addEventListener("click", (event) => {
    if (!(event.target as HTMLElement).closest("video, audio, .reader")) close();
  });
  window.addEventListener("keydown", onKey, true);
  if (hit.kind === "image" || hit.kind === "screenshot") {
    overlay.append(h("img", { src: api.fileUrl(hit.path), alt: "" }));
  } else if (hit.kind === "video" || hit.kind === "audio") {
    const media = h(hit.kind, { controls: true, autoplay: true });
    media.src = `${api.fileUrl(hit.path)}#t=${hit.loc ?? 0}`;
    overlay.append(media);
  } else if (hit.kind === "pdf") {
    const image = h("img", { alt: "" });
    overlay.append(image);
    api.pageImage(hit.path, hit.segment_kind === "page" ? (hit.loc ?? 1) : 1, 2000).then((page) => (image.src = api.cacheUrl(page.path)), report);
  } else {
    const reader = h("div.reader", hit.excerpt ?? "");
    overlay.append(reader);
    if (hit.segment >= 0) {
      api.segmentText(hit.segment).then(({ text }) => {
        if (text) reader.innerHTML = markWords(text, query);
        reader.querySelector("mark")?.scrollIntoView({ block: "center" });
      }, () => {});
    }
  }
  overlay.append(h("span.tag", [fileName(hit.path), place(hit)].filter(Boolean).join(", ")));
  document.body.append(overlay);
  overlay.focus();
}
