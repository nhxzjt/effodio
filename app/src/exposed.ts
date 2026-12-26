// Exposed: private data lying open in the person's own files. The list says what looks like it and where, never the value.
// A value is read again from its file when asked for, shown here, and hidden again when the page is left or the window is.

import * as api from "./api";
import { empty, heading } from "./albums";
import { t, Key } from "./i18n";
import { report } from "./results";
import { fileName, folderOf, h } from "./ui";
import type { Room } from "./window";

interface Row {
  id: number;
  path: string;
  kind: string;
  level: "likely" | "possible";
  why: string;
  line: number;
  ignored: boolean;
}

interface Listing {
  rows: Row[];
  open: number;
  files: number;
}

const KINDS = ["card", "iban", "ssn", "vn_id", "key", "private_key", "seed", "password"];
const word = (key: string) => t(key as Key);

export async function mountExposed(room: Room): Promise<void> {
  const body = h("div.exposed");
  const page = h("div.scroll", heading(t("exposed.title"), t("exposed.body")), body);
  room.content.replaceChildren(page);
  let showIgnored = false;
  let hideShown: Array<() => void> = [];
  const hideAll = () => hideShown.splice(0).forEach((hide) => hide());
  const onVisibility = () => document.hidden && hideAll();
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("blur", hideAll);
  // Leaving the page replaces its content: the values go with it, and the listeners are removed on the next look.
  const alive = () => {
    if (page.isConnected) return true;
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener("blur", hideAll);
    hideAll();
    return false;
  };

  const settings = await api.getConfig();
  if (!settings.exposed) {
    body.replaceChildren(
      h("div.nothing", h("h2", t("exposed.off")), h("button.button.primary", { type: "button", onclick: async () => {
        await api.setConfig({ ...(await api.getConfig()), exposed: true });
        void mountExposed(room);
      } }, t("exposed.turnOn"))),
    );
    return;
  }

  // Files indexed before Exposed existed (or before it was turned on) are looked at once, in small steps.
  const status = h("p.exposed-status", { role: "status" }, t("exposed.looking", { n: 0 }));
  body.replaceChildren(status);
  let checked = 0;
  let after = 0;
  const first = await api.ask<Listing>({ op: "exposed_list", ignored: true });
  if (!first.rows.length) {
    for (;;) {
      if (!alive()) return;
      const step = await api.ask<{ next: number | null; checked: number }>({ op: "exposed_rescan", after, limit: 200 }).catch((error) => (report(error), { next: null, checked: 0 }));
      checked += step.checked;
      status.textContent = t("exposed.looking", { n: checked });
      if (step.next === null) break;
      after = step.next;
    }
  }

  const draw = async () => {
    if (!alive()) return;
    hideAll();
    const listing = await api.ask<Listing>({ op: "exposed_list", ignored: showIgnored }).catch((error) => (report(error), { rows: [], open: 0, files: 0 }));
    const parts: HTMLElement[] = [];
    const bar = h("div.exposed-bar", h("p", listing.open ? t("exposed.count", { n: listing.open, files: listing.files }) : t("exposed.none")));
    const again = h("label.check", h("input", { type: "checkbox", checked: showIgnored, onchange: (event: Event) => { showIgnored = (event.target as HTMLInputElement).checked; void draw(); } }), t("exposed.showIgnored"));
    const off = h("button.button", { type: "button", onclick: async () => {
      await api.ask({ op: "exposed_clear" });
      await api.setConfig({ ...(await api.getConfig()), exposed: false });
      void mountExposed(room);
    } }, t("exposed.turnOff"));
    bar.append(again, off);
    parts.push(bar);
    if (!listing.rows.length) parts.push(empty(t("exposed.none")));
    for (const kind of KINDS) {
      const rows = listing.rows.filter((row) => row.kind === kind);
      if (!rows.length) continue;
      parts.push(h("section.exposed-kind", h("h2", word(`exposed.kind.${kind}`), h("i", String(rows.length))), ...rows.map((row) => card(row))));
    }
    body.replaceChildren(...parts);
  };

  const card = (row: Row): HTMLElement => {
    const message = h("p.exposed-note", { role: "status" });
    const slot = h("div.exposed-value");
    const actions = h("div.exposed-actions");
    const say = (text: string) => (message.textContent = text);
    const refuse = (reason: string) => say(word(`exposed.refused.${reason}`) || t("exposed.refused.gone"));
    const show = h("button.button", { type: "button" }, t("exposed.show"));
    let timer = 0;
    const hide = () => {
      clearTimeout(timer);
      slot.replaceChildren();
      show.textContent = t("exposed.show");
      show.setAttribute("aria-expanded", "false");
    };
    show.setAttribute("aria-expanded", "false");
    show.onclick = async () => {
      if (slot.childElementCount) return hide();
      const answer = await api.ask<{ value?: string; refused?: string }>({ op: "exposed_reveal", finding: row.id }).catch((error) => (report(error), {} as { value?: string; refused?: string }));
      if (answer.refused) return refuse(answer.refused);
      if (answer.value === undefined) return;
      say("");
      slot.replaceChildren(h("span.secret", { tabindex: "0" }, answer.value), h("small", t("exposed.hiddenAgain")));
      show.textContent = t("exposed.hide");
      show.setAttribute("aria-expanded", "true");
      hideShown.push(hide);
      timer = window.setTimeout(hide, 30000);
    };
    const folder = h("button.button", { type: "button", onclick: () => api.reveal(row.path).catch(report) }, t("exposed.folder"));
    const ignore = h("button.button", { type: "button", onclick: async () => {
      await api.ask({ op: "exposed_ignore", finding: row.id, ignore: !row.ignored });
      void draw();
    } }, row.ignored ? t("exposed.count.again") : t("exposed.ignore"));
    const recycle = h("button.button", { type: "button" }, t("exposed.recycle"));
    recycle.onclick = () => {
      const confirm = h("div.exposed-confirm", { role: "group", "aria-label": t("exposed.confirm.title") },
        h("p", t("exposed.confirm.body", { name: fileName(row.path) })),
        h("button.button.primary", { type: "button", onclick: async () => {
          const answer = await api.ask<{ recycled?: boolean; refused?: string }>({ op: "exposed_recycle", finding: row.id }).catch((error) => (report(error), {} as { recycled?: boolean; refused?: string }));
          if (answer.recycled) return void draw();
          confirm.remove();
          recycle.hidden = false;
          if (answer.refused) refuse(answer.refused);
        } }, t("exposed.confirm.yes")),
        h("button.button", { type: "button", onclick: () => { confirm.remove(); recycle.hidden = false; recycle.focus(); } }, t("exposed.confirm.no")),
      );
      recycle.hidden = true;
      actions.after(confirm);
      (confirm.querySelector("button.primary") as HTMLElement).focus();
    };
    actions.append(show, folder, ignore, recycle);
    return h("article.exposed-row", row.ignored ? { "data-ignored": "" } : {},
      h("div.exposed-what",
        h("strong", fileName(row.path)),
        h("small", folderOf(row.path)),
        h("p", `${t("exposed.line", { n: row.line })} · ${t(row.level === "likely" ? "exposed.level.likely" : "exposed.level.possible")}`),
        h("p.exposed-why", word(`exposed.why.${row.why}`)),
      ),
      slot,
      actions,
      message,
    );
  };

  await draw();
}
