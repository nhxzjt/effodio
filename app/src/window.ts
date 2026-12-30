// The window: one space with your files in it. Asking brings them forward, the map lays them out by meaning, and the
// other pages are walls of them. The line you type in is the headline until there's something to show.

import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { Hit, IndexState, Kind } from "./api";
import { mountAlbums, mountThread } from "./albums";
import { mountAsk } from "./ask";
import { Field, Point, Tile as Spot } from "./field";
import { Finder } from "./finder";
import { locale, t } from "./i18n";
import { mountMap } from "./map";
import { belongs, sketchPad, timeline } from "./more";
import { togglePalette } from "./palette";
import { statusLine } from "./panel";
import { facesOf, mountPeople } from "./people";
import { asHit, fly, report, Sheet, Tile, tileOf, Wall } from "./results";
import { mountDue } from "./due";
import { mountExposed } from "./exposed";
import { mountSettings } from "./settings";
import { mountSetup } from "./setup";
import { mountTidy } from "./tidy";
import { day, fileName, folderOf, h, icon, number, toast, whenSeen } from "./ui";

type View = "search" | "map" | "duplicates" | "tidy" | "albums" | "people" | "ask" | "due" | "exposed" | "thread" | "settings" | "setup";

interface Collection {
  id: number;
  name: string;
  query: string;
  fresh: number;
}

/** What a page gets to work with. */
export interface Room {
  content: HTMLElement;
  field: Field | null;
  /** Shows one file beside the page. */
  look(hit: Hit | null): void;
  search(query: string): void;
}

export async function mountWindow(root: HTMLElement): Promise<void> {
  const settings = await api.getConfig();
  let view: View = settings.setup_done ? "search" : "setup";
  let hasFolders = settings.roots.length > 0;
  let kind: Kind | "all" = "all";
  let files: number | null = null;
  let pendingQuery: string | null = null;
  let threadFrom: Hit | null = null;
  let facesOn = !!settings.faces;
  const appWindow = getCurrentWindow();
  const field = Field.make();
  if (settings.restored_notice) {
    const door = settings.restored_notice === "restored, door off" ? ` ${t("settings.restored.door")}` : "";
    whenSeen(() => toast(t("settings.restored") + door, 14000));
  }
  // 0.5 could download a 2.5 GB chat model for answers. This version doesn't use it: the person is told, then the space
  // comes back.
  void (async () => {
    const left = await api.ask<{ bytes: number }>({ op: "retired" }).catch(() => ({ bytes: 0 }));
    if (!left.bytes) return;
    toast(t("retired.removing"), 7000);
    await new Promise((resolve) => setTimeout(resolve, 7500));
    const freed = await api.ask<{ bytes: number }>({ op: "retired_remove" }).catch(() => null);
    if (freed) toast(t("retired.done", { gb: (freed.bytes / 2 ** 30).toFixed(1) }), 5000);
  })();

  // ---- The bar along the top: the places, and the window's own buttons. Dragging it moves the window.
  const places: [View, string][] = [["search", t("nav.search")], ["map", t("nav.map")], ["albums", t("nav.albums")], ["people", t("nav.people")], ["ask", t("nav.ask")], ["due", t("nav.due")], ["tidy", t("nav.tidy")], ["exposed", t("nav.exposed")]];
  const links = new Map<View, HTMLElement>(places.map(([name, label]) => [name, h("button", { type: "button", onclick: () => (name === "search" ? home() : go(name)) }, label)]));
  const gear = h("button", { type: "button", title: t("nav.settings"), "aria-label": t("nav.settings"), onclick: () => go("settings") }, icon("settings", 18));
  links.set("settings", gear);
  const news = h("span.news");
  // A narrow window cannot hold every place: a soft edge and an arrow show on the side where more are, and the arrows
  // are buttons, so the keyboard reaches them too (Tab to a place outside the bar scrolls it into view as well).
  const nav = h("nav", { "aria-label": t("nav.places") }, ...places.map(([name]) => links.get(name)!));
  const arrow = (side: "previous" | "next") => {
    const step = () => nav.scrollBy({ left: (side === "next" ? 1 : -1) * Math.max(120, nav.clientWidth * 0.7), behavior: "smooth" });
    return h(side === "next" ? "button.more.next" : "button.more.previous", { type: "button", "aria-label": t(side === "next" ? "nav.more" : "nav.earlier"), onclick: step }, icon(side, 16));
  };
  const earlier = arrow("previous");
  const later = arrow("next");
  const edges = () => {
    const hidden = nav.scrollWidth - nav.clientWidth > 1;
    const atStart = nav.scrollLeft <= 1;
    const atEnd = nav.scrollLeft + nav.clientWidth >= nav.scrollWidth - 1;
    nav.dataset.edge = !hidden ? "" : atStart ? "end" : atEnd ? "start" : "both";
    earlier.hidden = !hidden || atStart;
    later.hidden = !hidden || atEnd;
  };
  nav.addEventListener("scroll", edges, { passive: true });
  new ResizeObserver(edges).observe(nav);
  const bar = h(
    "header.bar",
    { "data-tauri-drag-region": "" },
    h("div.mark", { "data-tauri-drag-region": "" }, h("img", { src: "/icon.png", alt: "", draggable: false }), "Effodio"),
    h("div.places", earlier, nav, later),
    h("div.grow", { "data-tauri-drag-region": "" }),
    news,
    h(
      "div.controls",
      gear,
      h("button", { type: "button", title: t("window.minimize"), "aria-label": t("window.minimize"), onclick: () => void appWindow.minimize() }, icon("minimize", 18)),
      h("button", { type: "button", title: t("window.maximize"), "aria-label": t("window.maximize"), onclick: () => void appWindow.toggleMaximize() }, icon("maximize", 18)),
      h("button.close", { type: "button", title: t("action.close"), "aria-label": t("action.close"), onclick: () => void appWindow.close() }, icon("close", 18)),
    ),
  );

  // ---- The line
  const input = h("input", { type: "text", placeholder: t("search.headline"), spellcheck: false, autocomplete: "off", "aria-label": t("search.placeholder") });
  const draw = h("button.tool", { type: "button", title: t("sketch.open"), "aria-label": t("sketch.open"), onclick: () => sketchPad((path) => (show(), finder.searchBy(path))) }, icon("pencil", 22));
  const wipe = h("button.tool", { type: "button", title: t("action.clear"), "aria-label": t("action.clear"), onclick: () => home() }, icon("close", 22));
  // When the question is too long for one line even at the smallest size, it shows over two lines (the field underneath
  // still holds it whole and takes over the moment it is focused).
  const mirror = h("span.mirror", { "aria-hidden": "true" }, h("span"));
  const line = h("div.line", input, mirror, draw, wipe);

  // ---- The search: before anything is typed…
  const kept = h("div.kept");
  const status = h("div.status");
  const tries = (["example.1", "example.2", "example.3", "example.4"] as const).map((key) => h("button", { type: "button", onclick: () => search(t(key)) }, t(key)));
  const opening = h(
    "section.opening",
    h("p.second", { "aria-hidden": "true" }, t("search.headline2")),
    h("p.lede", t("search.empty.body")),
    hasFolders ? h("div.tries", ...tries) : h("button.button.primary", { type: "button", onclick: () => go("settings") }, t("search.empty.choose")),
    kept,
  );
  const front = h("button.front", { type: "button", hidden: true });

  // ---- …and once it is
  const kinds = (["all", "image", "screenshot", "pdf", "doc", "audio", "video"] as const).map((option) => {
    const button = h("button", { type: "button", "aria-pressed": String(option === kind) }, t(`kind.${option}`));
    button.addEventListener("click", () => {
      kind = option;
      for (const other of kinds) other.setAttribute("aria-pressed", String(other === button));
      void finder.run(false);
      input.focus();
    });
    return button;
  });
  const meta = h("span.meta");
  const keep = h("button.plain", { type: "button" }, t("action.save"));
  keep.addEventListener("click", () => {
    const query = finder.query.trim();
    if (query) api.ask({ op: "collection_add", name: query, q: query }).then(() => (toast(t("collections.kept")), loadCollections()), report);
  });
  const filters = h("div.filters");
  const insight = h("div.insight");
  const nothing = h("div.nothing", h("h2", t("search.nothing")), h("p", t("search.nothingHint")));
  const wall = new Wall({ hero: true, height: (row, width) => Math.max(120, Math.min(300, width * 0.24) * [1, 0.86, 0.72, 0.6][Math.min(row, 3)]) });
  wall.element.setAttribute("role", "listbox");
  wall.element.setAttribute("aria-label", t("search.list"));
  const scroller = h("div.scroll", insight, wall.element, nothing);
  const found = h("section.found", h("div.sorts", h("div.kinds", ...kinds), h("span.grow"), filters, meta, keep), scroller);

  const content = h("main.page");
  const aside = h("aside.sheet", { "aria-label": t("sheet.label") });
  const frame = h("div.window", bar, line, opening, front, found, content, aside, status);
  fitQuestion(frame, line, input);
  if (field) frame.prepend(field.canvas);
  root.replaceChildren(frame);

  const sheet = new Sheet(aside, {
    similar: (hit) => (show(), finder.similarTo(hit)),
    thread: (hit) => {
      threadFrom = hit;
      go("thread");
    },
    more: facesOf,
    close: () => look(null),
  });
  /** One file beside the page, or none. */
  const look = (hit: Hit | null) => {
    frame.classList.toggle("looking", !!hit);
    if (field) {
      field.focus = hit && view === "map" ? (field.get(hit.file) ?? null) : null;
      field.arrange(view === "map" ? "map" : atHome() ? "home" : "away", hit ? aside.offsetWidth : 0);
      field.nudge();
    }
    if (hit) sheet.show(hit, "");
    else sheet.clear();
  };

  // ---- Between the headline and the results
  let asked = false;
  const atHome = () => view === "search" && !asked;
  let tiles: Tile[] = [];
  /** The search page, as the headline or as results. */
  const stand = (asking: boolean) => {
    const was = asked;
    asked = asking;
    frame.dataset.view = view === "search" ? (asking ? "found" : "home") : view;
    if (!field) return;
    if (was && !asking) {
      const places = new Map<number, DOMRect>();
      for (const tile of tiles) if (!tile.element.hidden) places.set(tile.file, tile.shot.getBoundingClientRect());
      field.back(places);
      tiles = [];
    }
    if (view === "search") field.arrange(asking ? "away" : "home");
  };

  const finder: Finder = new Finder({
    searchbox: line,
    input,
    filters,
    results: wall.element,
    sheet,
    render: (hits) => {
      const before = new Map<number, DOMRect>();
      for (const tile of tiles) if (tile.element.isConnected && !tile.element.hidden) before.set(tile.file, tile.shot.getBoundingClientRect());
      const known = new Map(tiles.map((tile) => [tile.element.dataset.key, tile]));
      tiles = hits.map((hit, index) => {
        const key = `${hit.file} ${hit.segment} ${hit.excerpt ?? ""}`;
        const tile = known.get(key) ?? tileOf(hit, { side: index < 12 ? 512 : 256 });
        tile.element.dataset.key = key;
        return tile;
      });
      frame.classList.toggle("looking", hits.length > 0);
      stand(true);
      nothing.hidden = hits.length > 0;
      const strong = hits.filter((hit) => hit.strong).length;
      wall.set(tiles, strong ? { at: strong, text: t("search.weaker") } : null);
      scroller.scrollTop = 0;
      fly(tiles, (file) => before.get(file) ?? field?.take(file) ?? null);
      return tiles;
    },
    step: (index, key) => wall.step(index, key),
    limit: 120,
    idle: () => {
      look(null);
      stand(false);
    },
    suffix: () => (kind === "all" ? "" : `kind:${kind === "image" ? "photo" : kind}`),
    onChange: (result, selected) => {
      if (result) meta.textContent = t("search.found", { n: number(result.hits.length), ms: Math.max(1, Math.round(result.ms)) });
      keep.hidden = !finder?.query.trim();
      if (!result && selected) return;
      // When the results fall across months, the months; for a search by example, the folder it belongs in.
      const months = timeline(result, (after, until) => {
        const words = finder.query.replace(/\b(after|before|since|sau|truoc):\S+/gi, "").trim();
        finder.setQuery(`${words} after:${after} before:${until}`.trim());
      });
      const sample = finder?.example;
      // A picture to search by can be read two ways: what it looks like, or whose face is in it.
      const turn = sample && facesOn ? h("button.button", { type: "button", onclick: () => finder.searchBy(sample, !finder.faces) }, t(finder.faces ? "face.looks" : "face.find")) : null;
      insight.replaceChildren(...[turn, sample && !finder.faces ? belongs(result) : null, months].filter((part): part is HTMLElement => !!part));
    },
  });

  // ---- The places
  const go = (next: View) => {
    // Duplicates are a part of tidying up.
    const before = view;
    view = next;
    if (field) field.words = view === "setup" ? 0.6 : 0.415;
    for (const [name, link] of links) link.toggleAttribute("aria-current", name === (view === "duplicates" ? "tidy" : view === "thread" ? "search" : view));
    const open = nav.querySelector<HTMLElement>("[aria-current]");
    if (open) nav.scrollLeft = open.offsetLeft - nav.offsetLeft - (nav.clientWidth - open.offsetWidth) / 2;
    look(null);
    content.replaceChildren();
    content.className = `page ${view}`;
    if (view !== "search") {
      input.blur();
      if (field) {
        if (before === "search" && asked) field.back(new Map(tiles.map((tile) => [tile.file, tile.shot.getBoundingClientRect()])));
        field.labels = [];
        field.arrange(view === "map" ? "map" : view === "setup" ? "home" : "away");
      }
      frame.dataset.view = view;
    }
    const room: Room = { content, field, look, search };
    switch (view) {
      case "search":
        tiles = [];
        asked = false;
        if (pendingQuery) finder.setQuery(pendingQuery);
        else if (pendingQuery === null && (finder.query || finder.example || finder.likeness)) void finder.run(false);
        else finder.showIdle();
        pendingQuery = null;
        finder.focus();
        break;
      case "map":
        void ready.then(() => (view === "map" ? mountMap(room) : undefined));
        break;
      case "people":
        void mountPeople(content, {
          search,
          byFace: (path) => {
            facesOn = true;
            show();
            finder.searchBy(path, true);
          },
        });
        break;
      case "ask":
        void mountAsk(room);
        break;
      case "due":
        void mountDue(room);
        break;
      case "exposed":
        void mountExposed(room);
        break;
      case "tidy":
      case "duplicates":
        void mountTidy(room, view === "duplicates");
        break;
      case "albums":
        void mountAlbums(room);
        break;
      case "thread":
        if (threadFrom) void mountThread(room, threadFrom, () => go("search"));
        break;
      case "settings":
        void mountSettings(content);
        break;
      case "setup":
        void mountSetup(content, () => {
          hasFolders = true;
          go("search");
        });
        break;
    }
  };
  /** The search page, whatever is on it. */
  const show = () => {
    if (view === "search") return;
    pendingQuery = "";
    go("search");
  };
  const home = () => {
    show();
    finder.clear();
    finder.focus();
  };
  const search = (query: string) => {
    if (view !== "search") {
      pendingQuery = query;
      go("search");
    } else finder.setQuery(query);
    finder.focus();
  };

  // ---- The files in the space
  let points: Point[] = [];
  let pending = 0;
  const waiting = () => view === "setup" || pending > 0;
  const fill = async () => {
    const answer = await api.ask<{ points: Point[]; links?: [number, number, number][] }>({ op: "map", limit: 4000 });
    points = answer.points;
    field?.load(points, answer.links ?? []);
    field?.expect(waiting());
  };
  const ready = fill().catch(() => {
    if (points.length) return;
    field?.load([], []);
    field?.expect(waiting());
  });
  const frontName = (tile: Spot | null) => {
    front.hidden = !tile;
    if (!tile) return;
    const [x, y, , height] = tile.now;
    front.style.transform = `translate(${Math.round(x - front.offsetWidth / 2)}px, ${Math.round(y + height / 2 + 12)}px)`;
    if (front.dataset.file === String(tile.file)) return;
    front.dataset.file = String(tile.file);
    front.replaceChildren(h("b", fileName(tile.path)), h("small", day(tile.modified)));
  };
  const tip = h("div.tip", { hidden: true });
  frame.append(tip);
  if (field) {
    field.onFront = frontName;
    field.onPick = (tile) => look(tile ? asHit(tile) : null);
    front.addEventListener("click", () => {
      const tile = points.find((point) => String(point.file) === front.dataset.file);
      if (tile) look(asHit(tile));
    });
    field.onHover = (tile) => {
      tip.hidden = !tile || (atHome() && front.dataset.file === String(tile.file));
      if (tile && !tip.hidden) tip.replaceChildren(h("b", fileName(tile.path)), h("small", atHome() ? day(tile.modified) : folderOf(tile.path)));
    };
    field.canvas.addEventListener("pointermove", (event) => {
      tip.style.transform = `translate(${Math.min(event.clientX + 16, innerWidth - tip.offsetWidth - 12)}px, ${Math.min(event.clientY + 18, innerHeight - tip.offsetHeight - 12)}px)`;
    });
  }

  // ---- What's being read, at the foot
  const pause = h("button.plain", { type: "button" });
  pause.addEventListener("click", async () => {
    const now = await api.getConfig();
    api.setConfig({ ...now, paused: !now.paused }).catch(report);
  });
  const words = h("span");
  const current = h("span.current");
  const meter = h("i");
  status.append(h("div.meter", meter), words, pause, current);
  let filled = -1;
  const showIndex = (state: IndexState) => {
    const now = statusLine(state, files);
    words.textContent = now.text;
    const reading = state.running && state.total > 0 && (state.phase === "reading" || state.phase === "deepening");
    status.classList.toggle("reading", state.running);
    const found = reading || state.phase === "loading";
    pending = !state.running ? 0 : reading ? state.total - state.done : 1;
    field?.expect(waiting());
    status.classList.toggle("searching", state.running && !reading);
    meter.style.width = reading ? `${(state.done / state.total) * 100}%` : "";
    current.textContent = state.running && state.current ? fileName(state.current) : state.no_reader ? t("status.noReader") : state.failed > 0 ? t("status.failed", { n: number(state.failed) }) : "";
    pause.hidden = !state.running && !state.paused;
    pause.textContent = state.paused ? t("status.go") : t("status.pause");
    // The space fills with the files as soon as they are found, and their places follow as they are read.
    if (state.running && found && state.done !== filled && performance.now() - lastFill > 9000) {
      filled = state.done;
      lastFill = performance.now();
      void fill().catch(() => {});
    }
  };
  let lastFill = 0;
  const refresh = async () => {
    try {
      const now = await api.status();
      files = now.counts.files;
      showIndex(now.index_state);
    } catch {
      /* the helper isn't up yet */
    }
  };

  // A saved search keeps watch: after files are read, it says how many new ones it finds.
  const loadCollections = async (announce = false) => {
    try {
      const { collections } = await api.ask<{ collections: Collection[] }>({ op: "collections", fresh: true });
      if (announce) for (const one of collections) if (one.fresh > 0) toast(t("watch.new", { n: one.fresh, name: one.name }));
      kept.replaceChildren(
        ...(collections.length ? [h("h2", t("nav.collections"))] : []),
        ...collections.map((one) => {
          const open = h("button", { type: "button", title: one.query }, one.name, one.fresh ? h("i", t("collections.fresh", { n: one.fresh })) : null);
          open.addEventListener("click", () => {
            search(one.query);
            if (one.fresh) void api.ask({ op: "collection_seen", collection: one.id }).then(() => loadCollections());
          });
          const remove = h("button.remove", { type: "button", title: t("collections.remove"), "aria-label": `${t("collections.remove")} ${one.name}` }, icon("close", 14));
          remove.addEventListener("click", () => api.ask({ op: "collection_remove", collection: one.id }).then(() => loadCollections(), report));
          return h("div", open, remove);
        }),
      );
    } catch {
      /* the helper isn't up yet */
    }
  };

  // ---- The keyboard
  window.addEventListener("keydown", (event) => {
    if (view === "setup" || event.defaultPrevented) return;
    const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement;
    if (event.ctrlKey && event.key === "k") {
      event.preventDefault();
      togglePalette(
        () => [
          ...places.map(([place, label]) => ({ label, run: () => (place === "search" ? home() : go(place)) })),
          { label: t("nav.duplicates"), run: () => go("duplicates") },
          { label: t("nav.settings"), hint: "Ctrl ,", run: () => go("settings") },
          { label: t("sketch.open"), run: () => draw.click() },
          { label: t("palette.index"), run: () => void api.indexNow().catch(report) },
          { label: t("palette.language"), run: () => void api.getConfig().then((now) => api.setConfig({ ...now, language: locale === "vi" ? "en" : "vi" })).then(() => location.reload(), report) },
        ],
        search,
      );
    } else if (event.ctrlKey && (event.key === "f" || event.key === "l")) {
      event.preventDefault();
      show();
      finder.focus();
    } else if (event.ctrlKey && event.key === ",") {
      event.preventDefault();
      go("settings");
    } else if (event.key === "Escape" && frame.classList.contains("looking") && view !== "search") {
      look(null);
    } else if (!typing && !event.ctrlKey && !event.altKey && !event.metaKey && event.key.length === 1 && event.key !== " ") {
      // Typing anywhere is asking.
      if (document.querySelector(".lightbox, .veil")) return;
      event.preventDefault();
      pendingQuery = "";
      if (view !== "search") go("search");
      finder.clear();
      input.focus();
      input.value = event.key;
      void finder.run(true);
    } else if (atHome() && !input.value && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      field?.roll(event.key === "ArrowDown" ? 1 : -1);
    }
  });
  bar.addEventListener("dblclick", (event) => {
    if ((event.target as HTMLElement).hasAttribute("data-tauri-drag-region")) void appWindow.toggleMaximize();
  });

  api.on<IndexState>("index", showIndex);
  api.on("index-finished", () => {
    void refresh();
    void loadCollections(true);
    void fill().catch(() => {});
    if (view === "search" && (finder.query || finder.example)) void finder.run(false);
  });
  api.on<api.Config>("config", (next) => {
    hasFolders = next.roots.length > 0;
    facesOn = !!next.faces;
    requestAnimationFrame(() => field?.colours());
  });
  api.on<{ view: View | null; query: string | null }>("navigate", (target) => {
    if (target.query) search(target.query);
    else if (target.view) go(target.view);
  });

  go(view);
  void api.launchTarget().then((target) => {
    if (!target || view === "setup") return;
    if (target.query) search(target.query);
    else if (target.view) go(target.view as View);
  });
  void refresh();
  void loadCollections();
  // A newer version: a word in the bar that opens the website's install section.
  if (settings.updates !== false) {
    api.ask<{ newer: boolean; latest: string }>({ op: "update_check" }).then((found) => {
      if (found.newer) news.append(h("button", { type: "button", onclick: () => void api.openSite("#install").catch(report) }, t("update.there", { v: found.latest })));
    }, () => {});
  }
}

/** Once answers are shown the question sits in one line next to the buttons: it gets as large as fits, so none of it is cut. */
function fitQuestion(frame: HTMLElement, line: HTMLElement, input: HTMLInputElement): void {
  const canvas = document.createElement("canvas").getContext("2d");
  const fit = () => {
    const found = frame.getAttribute("data-view") === "found";
    input.title = found ? input.value : "";
    input.setAttribute("aria-label", t("search.placeholder"));
    delete line.dataset.wrap;
    if (!canvas || !found || !input.value) return void line.style.removeProperty("--fit");
    const style = getComputedStyle(input);
    canvas.font = `${style.fontWeight} 100px ${style.fontFamily}`;
    const perPixel = canvas.measureText(input.value).width / 100 - 0.035 * input.value.length;
    const room = input.getBoundingClientRect().width - 4;
    const wanted = room / Math.max(perPixel, 0.1);
    if (wanted < 22) {
      line.dataset.wrap = "2";
      const mirrored = line.querySelector(".mirror span");
      if (mirrored) mirrored.textContent = input.value;
      // Two lines end in "…" when the question is longer: the whole of it is what the field is called, and what its tooltip says.
      input.setAttribute("aria-label", `${t("search.placeholder")}: ${input.value}`);
      return void line.style.setProperty("--fit", "24px");
    }
    const size = Math.floor(Math.min(36, wanted));
    line.style.setProperty("--fit", `${size}px`);
  };
  // While the person is typing in it, the field shows its own text; the two lines come back when the question is sent.
  input.addEventListener("input", () => (line.dataset.edit = "1"));
  input.addEventListener("keydown", (event) => event.key === "Enter" && delete line.dataset.edit);
  input.addEventListener("blur", () => delete line.dataset.edit);
  input.addEventListener("input", fit);
  new ResizeObserver(fit).observe(input);
  new MutationObserver(fit).observe(frame, { attributes: true, attributeFilter: ["data-view"] });
}
