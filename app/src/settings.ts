// Settings: the folders, what's left out, how files are read, the app itself, and the local search door.

import * as api from "./api";
import { Config, Status } from "./api";
import { setLanguage, t } from "./i18n";
import { report } from "./results";
import { assistantsParts } from "./assistants";
import { kitCard, listening as listenSwitch } from "./kits";
import { applyAppearance, bytes, h, number, toast } from "./ui";

export function toggle(checked: boolean, onChange: (value: boolean) => void, label: string): HTMLButtonElement {
  const element = h("button.switch", { type: "button", role: "switch", "aria-checked": String(checked), "aria-label": label });
  element.addEventListener("click", () => {
    const next = element.getAttribute("aria-checked") !== "true";
    element.setAttribute("aria-checked", String(next));
    onChange(next);
  });
  return element;
}

export function segmented<T extends string>(options: [T, string][], value: T, onChange: (value: T) => void): HTMLElement {
  const group = h("div.segmented", { role: "group" });
  for (const [key, label] of options) {
    const button = h("button", { type: "button", "aria-pressed": String(key === value) }, label);
    button.addEventListener("click", () => {
      for (const other of group.children) other.setAttribute("aria-pressed", "false");
      button.setAttribute("aria-pressed", "true");
      onChange(key);
    });
    group.append(button);
  }
  return group;
}

function field(label: string, control: HTMLElement, note?: string): HTMLElement {
  return h("div.field", h("div.label", h("span", label), note ? h("small", note) : null), control);
}

/** "Ctrl+Shift+Space" from a key press, or null while only modifiers are down. */
function shortcutOf(event: KeyboardEvent): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(event.key)) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Super");
  if (!parts.length) return null;
  const key =
    event.code === "Space" ? "Space"
    : event.code.startsWith("Key") ? event.code.slice(3)
    : event.code.startsWith("Digit") ? event.code.slice(5)
    : /^F\d{1,2}$/.test(event.key) ? event.key
    : null;
  return key ? [...parts, key].join("+") : null;
}

/** What the settings page last listened to; a new visit ends it, so visits don't pile up listeners. */
let listening: (() => void)[] = [];

export async function mountSettings(container: HTMLElement): Promise<void> {
  let settings: Config = await api.getConfig();
  let current: Status | null = null;
  const index = h("nav");
  const page = h("div.sections");
  const scroller = h("div.scroll", h("div.settings", h("header", h("h1", t("settings.title")), index), page));
  container.replaceChildren(scroller);

  let saving = 0;
  let lastSave: Promise<unknown> = Promise.resolve();
  const inTurn = <T>(task: () => Promise<T>): Promise<T> => {
    saving += 1;
    const turn = lastSave.then(task).finally(() => (saving -= 1));
    lastSave = turn.catch(() => undefined);
    return turn;
  };

  const save = async (change: (draft: Config) => void, redraw = false) => {
    try {
      settings = await inTurn(async () => {
        const draft = await api.getConfig();
        change(draft);
        return api.setConfig(draft);
      });
    } catch (error) {
      report(error);
      settings = await api.getConfig();
      redraw = true;
    }
    applyAppearance(settings.theme);
    if (redraw) draw();
  };

  const vault = await api.vaultState();

  const phrase = h("input", { type: "password", autocomplete: "off", "aria-label": t("settings.keep.passphrase"), placeholder: t("settings.keep.passphrase") });
  const result = h("p", { role: "status" });

  /** Privacy: what the lock covers, Windows Hello, and the export of what can't be made again. */
  const privacyParts = (): HTMLElement[] => {
    const run = (task: (passphrase: string) => Promise<string | null>) => async () => {
      if (phrase.value.length < 8) {
        result.textContent = t("settings.keep.need");
        return;
      }
      try {
        result.textContent = (await task(phrase.value)) ?? "";
      } catch (error) {
        result.textContent = String(error);
      }
    };
    const save = h("button", { type: "button", onclick: run(async (passphrase) => {
      const made = await api.keepExport(passphrase);
      return made ? t("settings.keep.saved", { people: made.people, collections: made.collections, faces: made.faces }) : null;
    }) }, t("settings.keep.export"));
    const restore = h("button", { type: "button", onclick: run(async (passphrase) => {
      const back = await api.keepImport(passphrase);
      if (!back) return null;
      // The door's token belongs to this computer: the one it has now stays.
      settings = await inTurn(async () => {
        const { token, token_made } = (await api.getConfig()).door;
        return api.setConfig({ ...back.settings, door: { ...back.settings.door, token, token_made } });
      });
      applyAppearance(settings.theme);
      drawWhenFree();
      return t("settings.keep.restored", {
        people: back.people,
        collections: back.collections,
        faces: back.faces,
        waiting: back.faces_waiting ? t("settings.keep.waiting", { n: back.faces_waiting }) : "",
      });
    }) }, t("settings.keep.import"));
    const lock = vault.hello_supported
      ? (() => {
          const control = toggle(vault.hello_on, async (on) => {
            try {
              await api.helloSet(on);
              vault.hello_on = on;
            } catch (error) {
              control.setAttribute("aria-checked", String(!on));
              report(error);
            }
          }, t("settings.hello"));
          return field(t("settings.hello"), control, t("settings.hello.body"));
        })()
      : h("p", t("settings.hello.missing"));
    const plain = vault.plain_copies > 0 ? [h("p", { role: "status" }, t("settings.privacy.plain", { n: vault.plain_copies }))] : [];
    return [h("p", t("settings.privacy.body")), ...plain, lock, h("h3", t("settings.keep")), h("p", t("settings.keep.body")), phrase, h("div.buttons", save, restore), result];
  };

  const assistants = assistantsParts();

  const draw = () => {
    // Folders
    const folders = h("div.folder-list");
    if (!settings.roots.length) folders.append(h("p", t("settings.folders.none")));
    for (const root of settings.roots) {
      folders.append(
        h(
          "div.folder",
          h("span", { title: root.path }, root.path),
          h(
            "button.plain",
            { type: "button", onclick: () => void save((draft) => (draft.roots = draft.roots.filter((other) => other.path !== root.path)), true) },
            t("settings.folders.remove"),
          ),
        ),
      );
    }
    const addFolders = h(
      "button.button",
      {
        onclick: async () => {
          const picked = await api.pickFolders();
          if (!picked.length) return;
          await save((draft) => {
            for (const path of picked) {
              if (!draft.roots.some((root) => root.path.toLowerCase() === path.toLowerCase())) draft.roots.push({ path, exclude: [] });
            }
          }, true);
        },
      },
      t("settings.folders.add"),
    );
    const skipFolders = h("textarea", { placeholder: t("settings.skip.folders"), "aria-label": t("settings.skip.folders"), spellcheck: false, value: settings.rules.skip_folders.join("\n") });
    skipFolders.addEventListener("change", () =>
      void save((draft) => (draft.rules.skip_folders = skipFolders.value.split("\n").map((line) => line.trim()).filter(Boolean))),
    );
    const skipTypes = h("input", { type: "text", placeholder: t("settings.skip.extensions"), "aria-label": t("settings.skip.extensions"), spellcheck: false, value: settings.rules.skip_extensions.join(", ") });
    skipTypes.addEventListener("change", () =>
      void save((draft) => (draft.rules.skip_extensions = skipTypes.value.split(/[\s,;]+/).map((ext) => ext.replace(/^\./, "").trim().toLowerCase()).filter(Boolean))),
    );

    // Reading
    const speed = current?.speed ?? null;
    const speedNote = h(
      "small",
      speed
        ? t("settings.speed.result", {
            image: speed.image.toFixed(2),
            passage: speed.passage.toFixed(2),
            sound: speed.sound.toFixed(2),
            device: speed.device === "gpu" ? (speed.gpu_name ?? t("settings.device.gpu")) : t("settings.device.cpu"),
          })
        : t("settings.speed.none"),
    );
    const measure = h("button.button", { type: "button" }, t("settings.speed.run"));
    measure.addEventListener("click", () => {
      measure.disabled = true;
      measure.textContent = t("settings.speed.running");
      api.speedCheck().catch(report);
    });
    const languages = h("small");
    languages.textContent = t("settings.ocr.body", { languages: "…" });

    // The door
    const door = settings.door;
    const address = `http://127.0.0.1:${door.port}/search?q=…`;
    const doorExpired = door.token_made > 0 && Date.now() / 1000 > door.token_made + 90 * 86400;
    const doorDetails = door.enabled
      ? [
          h("div.field", h("div.label", h("span", t("settings.door.address")), h("small", address))),
          h(
            "div.field",
            h("div.label", h("span", t("settings.door.token")), h("small", `${door.token.slice(0, 10)}…${door.token.slice(-6)}`)),
            h("button.button", { type: "button", onclick: () => void navigator.clipboard.writeText(door.token).then(() => toast(t("action.copied"))) }, t("settings.door.copy")),
          ),
          doorExpired
            ? h(
                "div.field",
                h("div.label", h("span", t("settings.door.expired")), h("small", t("settings.door.expired.body"))),
                h("button.button", { type: "button", onclick: () => void save((draft) => (draft.door.token = ""), true) }, t("settings.door.renew")),
              )
            : null,
          h("pre", `curl -H "Authorization: Bearer <token>" "http://127.0.0.1:${door.port}/search?q=lighthouse+at+dusk"`),
        ]
      : [];

    // The index
    const counts = current?.counts;
    const indexLine = counts
      ? t("settings.index.body", { files: number(counts.files), vectors: number(counts.vectors), size: bytes(current!.index_bytes) })
      : "…";

    const sections: [string, (HTMLElement | null)[]][] = [
      [t("settings.folders"), [h("p", t("settings.folders.body")), folders, h("div", addFolders), h("h3", t("settings.skip")), skipFolders, skipTypes]],
      [
        t("settings.reading"),
        [
          current && !current.ffmpeg ? h("p.wrong", t("settings.ffmpeg.missing")) : null,
          h("div.field", h("div.label", h("span", t("settings.ocr")), languages), toggle(settings.ocr, (value) => void save((draft) => (draft.ocr = value)), t("settings.ocr"))),
          field(t("settings.pause"), toggle(settings.paused, (value) => void save((draft) => (draft.paused = value)), t("settings.pause"))),
          field(t("settings.power"), toggle(settings.only_on_power, (value) => void save((draft) => (draft.only_on_power = value)), t("settings.power"))),
          field(
            t("settings.device"),
            segmented(
              [["auto", t("settings.device.auto")], ["cpu", t("settings.device.cpu")], ["gpu", t("settings.device.gpu")]],
              settings.device,
              (value) => void save((draft) => (draft.device = value)),
            ),
          ),
          h("div.field", h("div.label", h("span", t("settings.speed")), speedNote), measure),
          kitCard("speech", t("kit.speech.title"), t("kit.speech"), listenSwitch),
          h(
            "div.field",
            h("div.label", h("span", t("settings.index")), h("small", indexLine)),
            h("button.button", { type: "button", onclick: () => void api.indexNow().catch(report) }, t("settings.index.now")),
          ),
          current?.index_state.no_reader
            ? field(t("settings.index.noReader"), h("button.button", { type: "button", onclick: () => void api.indexNow().catch(report) }, t("settings.index.retry")), t("settings.index.noReader.body", { reason: current.index_state.no_reader }))
            : null,
          counts && counts.failed > 0
            ? field(t("settings.index.failed", { n: number(counts.failed) }), h("button.button", { type: "button", onclick: () => void api.indexRetry().catch(report) }, t("settings.index.retry")))
            : null,
        ],
      ],
      [
        t("settings.app"),
        [
          field(t("settings.hotkey"), hotkeyButton()),
          field(t("settings.autostart"), toggle(settings.autostart, (value) => void save((draft) => (draft.autostart = value)), t("settings.autostart"))),
          field(t("settings.updates"), toggle(settings.updates !== false, (value) => void save((draft) => (draft.updates = value)), t("settings.updates"))),
          field(
            t("settings.theme"),
            segmented(
              [["system", t("settings.theme.system")], ["light", t("settings.theme.light")], ["dark", t("settings.theme.dark")]],
              settings.theme,
              (value) => void save((draft) => (draft.theme = value)),
            ),
          ),
          field(
            t("settings.language"),
            segmented(
              [["auto", t("settings.language.auto")], ["en", "English"], ["vi", "Tiếng Việt"]],
              settings.language,
              (value) =>
                void save((draft) => (draft.language = value)).then(() => {
                  setLanguage(settings.language);
                  location.reload();
                }),
            ),
          ),
          field(t("settings.feedback"), h("button.button", { type: "button", onclick: () => void api.appVersion().then((version) => api.openSite(`?v=${version}#feedback`)) }, t("settings.feedbackGo"))),
        ],
      ],
      [
        t("settings.privacy"),
        privacyParts(),
      ],
      [
        t("settings.door"),
        [
          h("p", t("settings.door.body")),
          field(t("settings.door.enable"), toggle(door.enabled, (value) => void save((draft) => (draft.door.enabled = value), true), t("settings.door.enable"))),
          ...doorDetails,
        ],
      ],
      [t("as.title"), assistants],
    ];
    const places = sections.map(([title, parts]) => h("section", h("h2", title), ...parts));
    page.replaceChildren(...places, h("p.about", t("settings.about", { version: current?.version ?? "" })));
    index.replaceChildren(...sections.map(([title], at) => h("button", { type: "button", onclick: () => places[at].scrollIntoView({ behavior: "smooth", block: "start" }) }, title)));

    api.ocrLanguages().then(
      (found) => (languages.textContent = t("settings.ocr.body", { languages: found.join(", ") || "—" })),
      () => (languages.textContent = t("settings.ocr.body", { languages: "—" })),
    );
  };

  const hotkeyButton = () => {
    const button = h("button.button", { type: "button" }, settings.hotkey);
    let recording = false;
    button.addEventListener("click", () => {
      if (recording) return;
      recording = true;
      button.replaceChildren(t("settings.hotkey.record"));
      const onKey = (event: KeyboardEvent) => {
        // The page moved on, or Tab: recording ends and the key does what it always does, so the keyboard is never
        // held here.
        if (!button.isConnected || (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey)) {
          return stop(true);
        }
        event.preventDefault();
        event.stopPropagation();
        if (event.key === "Escape") return done(settings.hotkey);
        const shortcut = shortcutOf(event);
        if (shortcut) done(shortcut);
      };
      const onPointer = (event: PointerEvent) => {
        if (event.target !== button) stop(true);
      };
      const stop = (redraw: boolean) => {
        recording = false;
        window.removeEventListener("keydown", onKey, true);
        window.removeEventListener("pointerdown", onPointer, true);
        if (redraw && button.isConnected) button.replaceChildren(settings.hotkey);
      };
      const done = (shortcut: string) => {
        stop(false);
        void save((draft) => (draft.hotkey = shortcut), true);
      };
      window.addEventListener("keydown", onKey, true);
      window.addEventListener("pointerdown", onPointer, true);
    });
    return button;
  };

  let isDrawOwed = false;
  const drawWhenFree = () => {
    const at = document.activeElement;
    isDrawOwed = page.contains(at) && (at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement);
    if (!isDrawOwed && container.contains(page)) draw();
  };
  page.addEventListener("focusout", () =>
    setTimeout(() => {
      if (isDrawOwed && !saving) drawWhenFree();
    }),
  );

  draw();
  const refresh = async () => {
    try {
      current = await api.status();
      drawWhenFree();
    } catch {
      /* the helper isn't there yet */
    }
  };
  // Ended here rather than at the start, so a visit that overtook this one while it loaded is ended too.
  for (const stop of listening.splice(0)) stop();
  listening.push(
    api.on<{ event: string }>("speed", (event) => {
      if (event.event === "finished" || event.event === "error") void refresh();
    }),
    api.on("index-finished", () => void refresh()),
    api.on<Config>("config", (now) => {
      if (saving || JSON.stringify(now) === JSON.stringify(settings)) return;
      settings = now;
      drawWhenFree();
    }),
  );
  void refresh();
}
