import * as api from "./api";
import { empty, heading } from "./albums";
import { locale, t, Key } from "./i18n";
import { report } from "./results";
import { fileName, folderOf, h, toast } from "./ui";
import type { Room } from "./window";

interface Row {
  id: number;
  path: string;
  file_kind: string;
  page: number | null;
  day: string;
  other: string | null;
  is_month: boolean;
  kind: string;
  before: string;
  date: string;
  after: string;
  is_done: boolean;
  copies: number;
}

interface Listing {
  today: string;
  rows: Row[];
}

const DAY = 86_400_000;
const FIRST_ROWS = 40;
const word = (key: string) => t(key as Key);

const parts = (day: string) => day.split("-").map(Number) as [number, number, number];
const local = (day: string) => {
  const [year, month, date] = parts(day);
  return new Date(year, month - 1, date);
};
const between = (from: string, to: string) => {
  const [a, b] = [parts(from), parts(to)];
  return Math.round((Date.UTC(b[0], b[1] - 1, b[2]) - Date.UTC(a[0], a[1] - 1, a[2])) / DAY);
};

export function distance(days: number): string {
  const words = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const size = Math.abs(days);
  if (size < 60) return words.format(days, "day");
  if (size < 730) return words.format(Math.round(days / 30.44), "month");
  return words.format(Math.round(days / 365.25), "year");
}

export function groupOf(days: number): "late" | "week" | "month" | "later" {
  if (days < 0) return "late";
  if (days <= 7) return "week";
  return days <= 31 ? "month" : "later";
}

function long(day: string, is_month: boolean): string {
  return local(day).toLocaleDateString(locale, is_month ? { month: "long", year: "numeric" } : { weekday: "long", day: "numeric", month: "long", year: "numeric" });
}

export async function mountDue(room: Room): Promise<void> {
  const body = h("div.due");
  const page = h("div.scroll", heading(t("due.title"), t("due.body")), body);
  room.content.replaceChildren(page);
  const settings = await api.getConfig();
  const change = async (what: Partial<api.Config>) => {
    await api.setConfig({ ...(await api.getConfig()), ...what });
  };
  if (!settings.due) {
    const on = h("button.button.primary", { type: "button", onclick: async () => {
      await change({ due: true });
      void mountDue(room);
    } }, t("due.turnOn"));
    body.replaceChildren(h("div.nothing", h("h2", t("due.off")), on));
    return;
  }

  const status = h("p.due-status", { role: "status" }, t("due.looking", { n: 0 }));
  body.replaceChildren(status);
  for (let checked = 0; ; ) {
    if (!page.isConnected) return;
    const step = await api.ask<{ checked: number; left: number }>({ op: "due_look", limit: 300 }).catch((error) => (report(error), { checked: 0, left: 0 }));
    checked += step.checked;
    status.textContent = t("due.looking", { n: checked });
    if (!step.left) break;
  }

  let withDone = false;
  let shown = FIRST_ROWS;

  const card = (row: Row, today: string): HTMLElement => {
    const days = between(today, row.day);
    const open = () => void api.openResult(row.path, row.page).catch(report);
    const done = h("button.button", { type: "button", onclick: async () => {
      await api.ask({ op: "due_done", row: row.id, done: !row.is_done }).catch(report);
      void draw();
    } }, row.is_done ? t("due.notDone") : t("due.done"));
    const calendar = h("button.button", { type: "button", onclick: () => save(row.id) }, t("due.calendar"));
    const day = local(row.day);
    return h("article.due-row", { "data-group": groupOf(days), ...(row.is_done ? { "data-done": "" } : {}) },
      h("time", { datetime: row.day, title: long(row.day, row.is_month) },
        h("b", row.is_month ? day.toLocaleDateString(locale, { month: "short" }) : String(day.getDate())),
        h("span", row.is_month ? String(day.getFullYear()) : day.toLocaleDateString(locale, { month: "short", year: "numeric" })),
      ),
      h("div.due-what",
        h("p.due-when", h("strong", word(`due.kind.${row.kind}`)), ` ${distance(days)}`, row.other ? h("em", ` ${t("due.or", { day: long(row.other, false) })}`) : ""),
        h("p.due-line", row.before, h("mark", row.date), row.after),
        h("button.due-file", { type: "button", onclick: open, title: row.path },
          h("span", fileName(row.path)),
          h("small", [row.page && row.file_kind === "pdf" ? t("due.page", { n: row.page }) : "", folderOf(row.path), row.copies ? t("due.copies", { n: row.copies }) : ""].filter(Boolean).join(" · ")),
        ),
      ),
      h("div.due-actions", done, row.is_done ? "" : calendar),
    );
  };

  const save = (row: number | null) =>
    void api.dueSave(row).then((count) => {
      if (count !== null) toast(t("due.saved"));
    }, report);

  const draw = async () => {
    const listing = await api.ask<Listing>({ op: "due_list", done: withDone }).catch((error) => (report(error), { today: "2000-01-01", rows: [] }));
    if (!page.isConnected) return;
    const check = (label: string, value: boolean, set: (on: boolean) => void) =>
      h("label.check", h("input", { type: "checkbox", checked: value, onchange: (event: Event) => set((event.target as HTMLInputElement).checked) }), label);
    const current = await api.getConfig();
    const open = listing.rows.filter((row) => !row.is_done).length;
    const bar = h("div.due-bar",
      h("p", open ? t("due.count", { n: open }) : t("due.none")),
      check(t("due.tell"), current.due_tell, (on) => void change({ due_tell: on }).catch(report)),
      check(t("due.showDone"), withDone, (on) => ((withDone = on), void draw())),
      open ? h("button.button", { type: "button", onclick: () => save(null) }, t("due.calendarAll")) : "",
      h("button.button", { type: "button", onclick: async () => {
        await api.ask({ op: "due_clear" }).catch(report);
        await change({ due: false });
        void mountDue(room);
      } }, t("due.turnOff")),
    );
    const out: HTMLElement[] = [bar];
    if (!listing.rows.length) out.push(empty(t("due.noneBody")));
    const rows = listing.rows.slice(0, shown);
    for (const group of ["late", "week", "month", "later"] as const) {
      const own = rows.filter((row) => groupOf(between(listing.today, row.day)) === group);
      if (own.length) out.push(h("section.due-group", h("h2", word(`due.group.${group}`)), ...own.map((row) => card(row, listing.today))));
    }
    if (listing.rows.length > shown) {
      out.push(h("button.button", { type: "button", onclick: () => ((shown += 100), void draw()) }, t("due.more", { n: listing.rows.length - shown })));
    }
    const at = page.scrollTop;
    body.replaceChildren(...out);
    page.scrollTop = at;
  };
  await draw();
}
