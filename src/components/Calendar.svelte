<script lang="ts">
  // The date chip's calendar: pick a day (shift-click for a range), switch between the created
  // and edited dates. Days are shaded by how many notes were written, so it is also a timeline.
  import { app } from "../lib/app.svelte";
  import { api } from "../lib/api";
  import { DAY_MS, rangeLabel, startOfDay } from "../lib/format";
  import type { DateField } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const initial = app.range?.start ?? (app.range?.end ? app.range.end - 1 : Date.now());
  let shown = $state(new Date(new Date(initial).getFullYear(), new Date(initial).getMonth(), 1));
  let counts = $state(new Map<string, number>());
  /** The first day of a range being picked. */
  let anchor = $state<number | null>(null);

  const monthName = $derived(shown.toLocaleDateString(undefined, { month: "long", year: "numeric" }));
  const weekdays = Array.from({ length: 7 }, (_, i) =>
    new Date(2024, 0, 1 + i).toLocaleDateString(undefined, { weekday: "narrow" }),
  ); // 1 Jan 2024 was a Monday

  /** The days on screen: Monday of the first week to Sunday of the last. */
  const days = $derived.by(() => {
    const first = new Date(shown);
    const lead = (first.getDay() + 6) % 7;
    const start = new Date(first.getFullYear(), first.getMonth(), 1 - lead);
    const out: Date[] = [];
    for (let i = 0; i < 42; i++) out.push(new Date(start.getFullYear(), start.getMonth(), start.getDate() + i));
    // Drop a trailing week that is all next month.
    return out[35].getMonth() !== shown.getMonth() ? out.slice(0, 35) : out;
  });

  const key = (d: Date) =>
    `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

  $effect(() => {
    const list = days;
    const field = app.dateField;
    const from = list[0].getTime();
    const to = list[list.length - 1].getTime() + DAY_MS;
    void api
      .dayCounts(field, from, to)
      .then((rows) => (counts = new Map(rows)))
      .catch(() => (counts = new Map()));
  });

  function shade(n: number): string {
    if (!n) return "transparent";
    const pct = n === 1 ? 18 : n <= 3 ? 34 : n <= 6 ? 52 : 70;
    return `color-mix(in srgb, var(--accent) ${pct}%, transparent)`;
  }

  function inRange(d: Date): boolean {
    const r = app.range;
    if (!r) return false;
    const t = d.getTime();
    return (r.start === null || t >= r.start) && (r.end === null || t < r.end);
  }

  function pick(d: Date, e: MouseEvent) {
    const day = d.getTime();
    if (e.shiftKey && anchor !== null) {
      const [a, b] = anchor <= day ? [anchor, day] : [day, anchor];
      app.setDateRange({ start: a, end: startOfDay(b + DAY_MS + 3_600_000), field: app.dateField });
    } else {
      anchor = day;
      app.setDateRange({ start: day, end: startOfDay(day + DAY_MS + 3_600_000), field: app.dateField });
    }
  }

  function quick(which: "month" | "30" | "year" | "any") {
    const now = new Date();
    const today = startOfDay(now.getTime());
    const tomorrow = startOfDay(today + DAY_MS + 3_600_000);
    anchor = null;
    if (which === "any") {
      app.setDateRange(null);
      onclose();
      return;
    }
    const start =
      which === "month"
        ? new Date(now.getFullYear(), now.getMonth(), 1).getTime()
        : which === "year"
          ? new Date(now.getFullYear(), 0, 1).getTime()
          : startOfDay(today - 29 * DAY_MS + 3_600_000);
    app.setDateRange({ start, end: tomorrow, field: app.dateField });
  }

  function move(months: number) {
    shown = new Date(shown.getFullYear(), shown.getMonth() + months, 1);
  }

  const fields: { value: DateField; label: string }[] = [
    { value: "created", label: "Written" },
    { value: "updated", label: "Edited" },
  ];
</script>

<div class="calendar" role="dialog" aria-label="Dates">
  <div class="top">
    <div class="segmented" role="radiogroup" aria-label="Which date">
      {#each fields as f (f.value)}
        <button
          role="radio"
          aria-checked={app.dateField === f.value}
          class:on={app.dateField === f.value}
          onclick={() => app.setDateField(f.value)}>{f.label}</button
        >
      {/each}
    </div>
    <span class="current">{app.range ? rangeLabel(app.range) : "Any time"}</span>
  </div>

  <div class="nav">
    <button class="icon-btn" aria-label="Previous month" onclick={() => move(-1)}><Icon name="chevronLeft" size={16} /></button>
    <span class="month">{monthName}</span>
    <button class="icon-btn" aria-label="Next month" onclick={() => move(1)}><Icon name="chevronRight" size={16} /></button>
  </div>

  <div class="grid" role="grid" aria-label={monthName}>
    {#each weekdays as w, i (i)}<span class="wd" aria-hidden="true">{w}</span>{/each}
    {#each days as d (d.getTime())}
      {@const n = counts.get(key(d)) ?? 0}
      <button
        class="day"
        class:other={d.getMonth() !== shown.getMonth()}
        class:sel={inRange(d)}
        class:today={key(d) === key(new Date())}
        style:--shade={shade(n)}
        title={n ? `${n} ${n === 1 ? "note" : "notes"}` : "No notes"}
        aria-label="{d.toLocaleDateString(undefined, { day: 'numeric', month: 'long', year: 'numeric' })}, {n} notes"
        aria-pressed={inRange(d)}
        onclick={(e) => pick(d, e)}>{d.getDate()}</button
      >
    {/each}
  </div>
  <p class="hint">Shift-click a second day for a range. Darker days have more notes.</p>

  <div class="quick">
    <button class="link" onclick={() => quick("month")}>This month</button>
    <button class="link" onclick={() => quick("30")}>Last 30 days</button>
    <button class="link" onclick={() => quick("year")}>This year</button>
    <button class="link" onclick={() => quick("any")}>Any time</button>
  </div>
</div>

<style>
  .calendar {
    position: absolute;
    z-index: 30;
    top: calc(100% + 8px);
    left: 0;
    width: 290px;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--bg);
    box-shadow: var(--shadow);
    color: var(--text);
    cursor: default;
    animation: drop 0.12s var(--ease);
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .current {
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
  }

  .segmented button {
    border: 0;
    background: none;
    padding: 3px 10px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--muted);
  }

  .segmented button.on {
    background: var(--bg);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }

  .nav {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 8px 0 4px;
  }

  .month {
    font-weight: 600;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 2px;
  }

  .wd {
    text-align: center;
    font-size: 11px;
    color: var(--faint);
    padding: 2px 0;
  }

  .day {
    aspect-ratio: 1;
    border: 0;
    border-radius: 7px;
    background: var(--shade);
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    padding: 0;
  }

  .day:hover {
    outline: 1.5px solid var(--muted);
    outline-offset: -1.5px;
  }

  .day.other {
    color: var(--faint);
  }

  .day.today {
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .day.sel {
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--accent) 60%, transparent);
    color: var(--accent);
    font-weight: 600;
  }

  .hint {
    margin: 8px 0 4px;
    font-size: 11.5px;
    color: var(--faint);
  }

  .quick {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
  }

  .link {
    border: 0;
    background: none;
    padding: 2px 0;
    color: var(--accent);
    font-size: 13px;
  }

  .link:hover {
    text-decoration: underline;
  }

  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
