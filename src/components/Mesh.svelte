<script lang="ts">
  // The tag mesh (PLAN.md §5): every note as a dot, placed by meaning, so notes about the same
  // thing sit together whatever they are tagged. Dots take their first tag's colour; the faint
  // lines join close neighbours; the words are what each group is about.
  //
  // The core gives a 2D projection and the groups; here a small force layout pulls linked notes
  // together and pushes overlapping dots apart. The side panel lists the same groups as buttons.
  import { onMount } from "svelte";

  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Mesh, MeshPoint } from "../lib/types";
  import Icon from "./Icon.svelte";

  let mesh = $state<Mesh | null>(null);
  let failed = $state(false);
  let canvas: HTMLCanvasElement | undefined = $state();
  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);
  let tipX = $state(0);
  let tipY = $state(0);
  let openGroups = $state(new Set<number>());

  /** Layout positions in world units (about -500…500). */
  let px = new Float32Array(0);
  let py = new Float32Array(0);
  let vx = new Float32Array(0);
  let vy = new Float32Array(0);
  let homeX = new Float32Array(0);
  let homeY = new Float32Array(0);
  let ticks = 0;
  let frame = 0;

  /** The view: world → screen. */
  let zoom = 1;
  let panX = 0;
  let panY = 0;
  let fitted = false;

  const WORLD = 450;
  const TICKS = 260;
  const DOT = 4.5;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  onMount(() => {
    api
      .mesh()
      .then((m) => {
        mesh = m;
        start(m);
      })
      .catch(() => (failed = true));
    // The theme is a data attribute on <html>: redraw in its colours.
    const themed = new MutationObserver(() => draw());
    themed.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      cancelAnimationFrame(frame);
      themed.disconnect();
    };
  });

  function start(m: Mesh) {
    const n = m.points.length;
    px = new Float32Array(n);
    py = new Float32Array(n);
    vx = new Float32Array(n);
    vy = new Float32Array(n);
    homeX = new Float32Array(n);
    homeY = new Float32Array(n);
    m.points.forEach((p, i) => {
      // A little jitter so identical notes don't sit on one spot.
      const j = ((i * 2654435761) >>> 0) / 2 ** 32 - 0.5;
      homeX[i] = px[i] = p.x * WORLD + j * 6;
      homeY[i] = py[i] = p.y * WORLD - j * 6;
    });
    ticks = 0;
    fitted = false;
    if (reduced) {
      while (ticks < TICKS) step();
      draw();
    } else {
      loop();
    }
  }

  function loop() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      for (let k = 0; k < 3 && ticks < TICKS; k++) step();
      draw();
      if (ticks < TICKS) loop();
    });
  }

  /** One step of the force layout. */
  function step() {
    const m = mesh;
    if (!m) return;
    const n = m.points.length;
    const heat = 1 - ticks / TICKS;
    const fx = new Float32Array(n);
    const fy = new Float32Array(n);

    // Each group pulls its notes towards its middle.
    const k = m.clusters.length;
    const cx = new Float32Array(k);
    const cy = new Float32Array(k);
    const cn = new Float32Array(k);
    m.points.forEach((p, i) => {
      cx[p.cluster] += px[i];
      cy[p.cluster] += py[i];
      cn[p.cluster]++;
    });
    for (let c = 0; c < k; c++) if (cn[c]) (cx[c] /= cn[c]), (cy[c] /= cn[c]);
    m.points.forEach((p, i) => {
      fx[i] += (cx[p.cluster] - px[i]) * 0.012 + (homeX[i] - px[i]) * 0.006;
      fy[i] += (cy[p.cluster] - py[i]) * 0.012 + (homeY[i] - py[i]) * 0.006;
    });

    // Links are springs: closer notes want to sit closer.
    for (const [a, b, sim] of m.links) {
      const dx = px[b] - px[a];
      const dy = py[b] - py[a];
      const d = Math.hypot(dx, dy) || 1;
      const rest = 18 + (1 - sim) * 70;
      const f = ((d - rest) / d) * 0.02;
      fx[a] += dx * f;
      fy[a] += dy * f;
      fx[b] -= dx * f;
      fy[b] -= dy * f;
    }

    // Dots push apart when they overlap (a grid keeps this linear).
    const R = 16;
    const grid = new Map<number, number[]>();
    const cell = (x: number, y: number) => (Math.floor(x / R) + 4096) * 8192 + (Math.floor(y / R) + 4096);
    for (let i = 0; i < n; i++) {
      const key = cell(px[i], py[i]);
      const list = grid.get(key);
      if (list) list.push(i);
      else grid.set(key, [i]);
    }
    for (let i = 0; i < n; i++) {
      const gx = Math.floor(px[i] / R);
      const gy = Math.floor(py[i] / R);
      for (let ox = -1; ox <= 1; ox++) {
        for (let oy = -1; oy <= 1; oy++) {
          const list = grid.get((gx + ox + 4096) * 8192 + (gy + oy + 4096));
          if (!list) continue;
          for (const j of list) {
            if (j <= i) continue;
            const dx = px[j] - px[i];
            const dy = py[j] - py[i];
            const d2 = dx * dx + dy * dy;
            if (d2 >= R * R) continue;
            const d = Math.sqrt(d2) || 0.01;
            const f = ((R - d) / d) * 0.25;
            fx[i] -= dx * f;
            fy[i] -= dy * f;
            fx[j] += dx * f;
            fy[j] += dy * f;
          }
        }
      }
    }

    for (let i = 0; i < n; i++) {
      vx[i] = (vx[i] + fx[i]) * 0.78;
      vy[i] = (vy[i] + fy[i]) * 0.78;
      const cap = 4 + 20 * heat;
      const v = Math.hypot(vx[i], vy[i]);
      if (v > cap) (vx[i] *= cap / v), (vy[i] *= cap / v);
      px[i] += vx[i];
      py[i] += vy[i];
    }
    ticks++;
  }

  // ---- drawing ------------------------------------------------------------------------------------

  function colours() {
    const css = getComputedStyle(document.documentElement);
    const get = (v: string) => css.getPropertyValue(v).trim();
    return {
      get,
      text: get("--text"),
      muted: get("--muted"),
      faint: get("--faint"),
      line: get("--line"),
      bg: get("--bg"),
      accent: get("--accent"),
    };
  }

  /** Fits the layout to the canvas (until the user pans or zooms). */
  function fit() {
    if (!mesh || mesh.points.length === 0 || !width || !height) return;
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (let i = 0; i < px.length; i++) {
      minX = Math.min(minX, px[i]);
      maxX = Math.max(maxX, px[i]);
      minY = Math.min(minY, py[i]);
      maxY = Math.max(maxY, py[i]);
    }
    const pad = 60;
    zoom = Math.min((width - pad * 2) / Math.max(maxX - minX, 1), (height - pad * 2) / Math.max(maxY - minY, 1), 2.5);
    panX = width / 2 - ((minX + maxX) / 2) * zoom;
    panY = height / 2 - ((minY + maxY) / 2) * zoom;
  }

  const sx = (x: number) => x * zoom + panX;
  const sy = (y: number) => y * zoom + panY;

  function dotColour(p: MeshPoint, c: ReturnType<typeof colours>): string {
    return p.colour ? c.get(`--tag-${p.colour}`) : c.muted;
  }

  function draw() {
    const m = mesh;
    if (!canvas || !m) return;
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    }
    if (!fitted) fit();
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const c = colours();
    const focus = hover !== null ? m.points[hover] : null;

    // Links.
    ctx.lineWidth = 1;
    for (const [a, b, sim] of m.links) {
      const lit = hover === a || hover === b;
      ctx.globalAlpha = lit ? 0.7 : 0.1 + (sim - 0.45) * 0.5;
      ctx.strokeStyle = lit ? c.accent : c.faint;
      ctx.beginPath();
      ctx.moveTo(sx(px[a]), sy(py[a]));
      ctx.lineTo(sx(px[b]), sy(py[b]));
      ctx.stroke();
    }
    ctx.globalAlpha = 1;

    // Dots.
    const r = Math.max(2.5, Math.min(7, DOT * Math.sqrt(zoom)));
    m.points.forEach((p, i) => {
      ctx.globalAlpha = focus && p.cluster !== focus.cluster ? 0.35 : 1;
      ctx.fillStyle = dotColour(p, c);
      ctx.beginPath();
      ctx.arc(sx(px[i]), sy(py[i]), i === hover ? r + 2.5 : r, 0, Math.PI * 2);
      ctx.fill();
      if (app.note?.id === p.id) {
        ctx.strokeStyle = c.text;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(sx(px[i]), sy(py[i]), r + 4, 0, Math.PI * 2);
        ctx.stroke();
      }
    });
    ctx.globalAlpha = 1;

    // Group labels, over the dots.
    if (m.clusters.length > 1) {
      const k = m.clusters.length;
      const cx = new Float32Array(k);
      const cy = new Float32Array(k);
      const top = new Float32Array(k).fill(Infinity);
      m.points.forEach((p, i) => {
        cx[p.cluster] += px[i];
        cy[p.cluster] += py[i];
        top[p.cluster] = Math.min(top[p.cluster], py[i]);
      });
      ctx.font = "600 12.5px system-ui, -apple-system, sans-serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "bottom";
      m.clusters.forEach((cl, i) => {
        if (!cl.size || !cl.label.length) return;
        const text = cl.label.slice(0, 3).join(" · ");
        const x = sx(cx[i] / cl.size);
        const y = sy(top[i]) - 12;
        ctx.globalAlpha = focus && focus.cluster !== i ? 0.4 : 1;
        ctx.lineWidth = 4;
        ctx.strokeStyle = c.bg;
        ctx.strokeText(text, x, y);
        ctx.fillStyle = c.text;
        ctx.fillText(text, x, y);
      });
      ctx.globalAlpha = 1;
    }
  }

  // Redraw on resize, on hover, and when the theme changes.
  $effect(() => {
    void width;
    void height;
    void hover;
    if (mesh) draw();
  });

  // ---- interaction --------------------------------------------------------------------------------

  function nearest(e: MouseEvent): number | null {
    if (!mesh || !canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    let best: number | null = null;
    let bestD = 14 * 14;
    for (let i = 0; i < px.length; i++) {
      const d = (sx(px[i]) - x) ** 2 + (sy(py[i]) - y) ** 2;
      if (d < bestD) (bestD = d), (best = i);
    }
    return best;
  }

  let drag: { x: number; y: number; panX: number; panY: number; moved: boolean } | null = null;

  function onDown(e: PointerEvent) {
    drag = { x: e.clientX, y: e.clientY, panX, panY, moved: false };
    canvas?.setPointerCapture(e.pointerId);
  }

  function onMove(e: PointerEvent) {
    if (drag) {
      const dx = e.clientX - drag.x;
      const dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
      if (drag.moved) {
        fitted = true;
        panX = drag.panX + dx;
        panY = drag.panY + dy;
        draw();
        return;
      }
    }
    hover = nearest(e);
    if (hover !== null) {
      tipX = sx(px[hover]);
      tipY = sy(py[hover]);
    }
  }

  function onUp(e: PointerEvent) {
    const wasDrag = drag?.moved;
    drag = null;
    if (wasDrag) return;
    const i = nearest(e);
    if (i !== null && mesh) openNote(mesh.points[i].id);
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const factor = Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0025));
    const next = Math.max(0.2, Math.min(8, zoom * factor));
    panX = x - ((x - panX) * next) / zoom;
    panY = y - ((y - panY) * next) / zoom;
    zoom = next;
    fitted = true;
    draw();
  }

  function refit() {
    fitted = false;
    draw();
  }

  function openNote(id: string) {
    void app.show(id);
  }

  function toggleGroup(i: number) {
    const s = new Set(openGroups);
    if (s.has(i)) s.delete(i);
    else s.add(i);
    openGroups = s;
  }

  const groups = $derived.by(() => {
    if (!mesh) return [];
    return mesh.clusters.map((cl, i) => ({
      ...cl,
      index: i,
      notes: mesh!.points
        .map((p, j) => ({ ...p, j }))
        .filter((p) => p.cluster === i)
        .sort((a, b) => a.title.localeCompare(b.title)),
    }));
  });

  const SHOWN = 6;
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !app.settingsOpen && (app.meshOpen = false)} />

<section class="mesh" aria-label="Map of your notes">
  <div class="stage" bind:clientWidth={width} bind:clientHeight={height}>
    {#if failed}
      <p class="empty">The map couldn't be drawn.</p>
    {:else if mesh && mesh.points.length < 2}
      <p class="empty">
        The map needs a few notes to draw.<br /><span>Write some more, and notes about the same thing will gather here.</span>
      </p>
    {:else if mesh}
      <canvas
        bind:this={canvas}
        aria-hidden="true"
        class:pointer={hover !== null}
        onpointerdown={onDown}
        onpointermove={onMove}
        onpointerup={onUp}
        onpointerleave={() => (hover = null)}
        onwheel={onWheel}
      ></canvas>
      {#if hover !== null && mesh.points[hover]}
        <div class="tip" style:left="{tipX}px" style:top="{tipY}px">
          {mesh.points[hover].title || "Untitled"}
        </div>
      {/if}
      <div class="tools">
        <button class="icon-btn" title="Fit to the window" aria-label="Fit to the window" onclick={refit}>
          <Icon name="mesh" size={16} />
        </button>
      </div>
      <p class="legend">
        Notes about the same thing sit together. Colours are tags. Scroll to zoom, drag to move.
      </p>
    {/if}
  </div>

  <aside class="side">
    <div class="side-head">
      <h2>Map</h2>
      <button class="icon-btn" aria-label="Close the map" title="Close (Esc)" onclick={() => (app.meshOpen = false)}>
        <Icon name="close" size={16} />
      </button>
    </div>
    {#if mesh}
      <p class="count">
        {mesh.points.length} notes in {mesh.clusters.length}
        {mesh.clusters.length === 1 ? "group" : "groups"}{#if mesh.leftOut}<br />{mesh.leftOut} more not shown{/if}
      </p>
      <ul class="groups">
        {#each groups as g (g.index)}
          <li>
            <h3>{g.label.length ? g.label.slice(0, 3).join(" · ") : "Other notes"} <span>{g.size}</span></h3>
            <ul>
              {#each openGroups.has(g.index) ? g.notes : g.notes.slice(0, SHOWN) as p (p.id)}
                <li>
                  <button
                    onclick={() => openNote(p.id)}
                    onmouseenter={() => ((hover = p.j), (tipX = sx(px[p.j])), (tipY = sy(py[p.j])))}
                    onmouseleave={() => (hover = null)}
                    onfocus={() => ((hover = p.j), (tipX = sx(px[p.j])), (tipY = sy(py[p.j])))}
                    onblur={() => (hover = null)}
                  >
                    <span class="swatch {p.colour ? `tag-${p.colour}` : ''}"></span>{p.title || "Untitled"}
                  </button>
                </li>
              {/each}
            </ul>
            {#if g.notes.length > SHOWN}
              <button class="more" onclick={() => toggleGroup(g.index)}>
                {openGroups.has(g.index) ? "Show fewer" : `${g.notes.length - SHOWN} more`}
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if !failed}
      <p class="count">Drawing…</p>
    {/if}
  </aside>
</section>

<style>
  .mesh {
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }

  .stage {
    position: relative;
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }

  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    cursor: grab;
    touch-action: none;
  }

  canvas:active {
    cursor: grabbing;
  }

  canvas.pointer {
    cursor: pointer;
  }

  .tip {
    position: absolute;
    transform: translate(-50%, calc(-100% - 12px));
    padding: 4px 9px;
    border-radius: 7px;
    background: var(--text);
    color: var(--bg);
    font-size: 12.5px;
    max-width: 260px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
    box-shadow: var(--shadow);
  }

  .tools {
    position: absolute;
    top: 10px;
    left: 10px;
  }

  .legend {
    position: absolute;
    left: 14px;
    bottom: 8px;
    margin: 0;
    font-size: 12px;
    color: var(--faint);
    pointer-events: none;
  }

  .empty {
    height: 100%;
    display: grid;
    place-content: center;
    text-align: center;
    color: var(--muted);
    margin: 0;
    padding: 24px;
  }

  .empty span {
    color: var(--faint);
    font-size: 13.5px;
  }

  .side {
    width: 270px;
    flex-shrink: 0;
    overflow-y: auto;
    border-left: 1px solid var(--line);
    background: var(--panel);
    padding: 10px 14px 20px;
  }

  .side-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h2 {
    margin: 0;
    font-size: 15px;
  }

  .count {
    margin: 2px 0 12px;
    font-size: 12.5px;
    color: var(--faint);
  }

  .groups,
  .groups ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .groups > li {
    margin-bottom: 14px;
  }

  h3 {
    margin: 0 0 4px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--muted);
  }

  h3 span {
    font-weight: 400;
    color: var(--faint);
  }

  .groups ul button {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    border: 0;
    background: none;
    padding: 3px 4px;
    border-radius: 6px;
    text-align: left;
    font-size: 13px;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .groups ul button:hover,
  .groups ul button:focus-visible {
    background: var(--panel-2);
  }

  .swatch {
    --c: var(--tag, var(--muted));
    flex-shrink: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--c);
  }

  .more {
    border: 0;
    background: none;
    padding: 2px 4px;
    font-size: 12.5px;
    color: var(--accent);
  }

  .more:hover {
    text-decoration: underline;
  }
</style>
