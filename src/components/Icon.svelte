<script lang="ts">
  // A small set of line icons (24px grid, drawn with the current colour).
  let { name, size = 18 }: { name: string; size?: number } = $props();

  const paths: Record<string, string> = {
    search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4.2-4.2",
    sidebar: "M4 5h16v14H4zM9.5 5v14",
    new: "M12 5v14M5 12h14",
    settings:
      "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
    close: "M6 6l12 12M18 6L6 18",
    back: "M15 18l-6-6 6-6",
    more: "M5 12h.01M12 12h.01M19 12h.01",
    pin: "M9 4h6l-1 6 3 3v2H7v-2l3-3zM12 15v5",
    trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
    restore: "M4 12a8 8 0 1 0 2.3-5.7M4 4v4h4",
    tag: "M3 12V4h8l9 9-8 8zM7.5 7.5h.01",
    export: "M12 4v11M7 9l5-5 5 5M5 20h14",
    import: "M12 15V4M7 10l5 5 5-5M5 20h14",
    bold: "M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z",
    italic: "M10 5h8M6 19h8M14 5l-4 14",
    link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
    check: "M4 6h3v3H4zM10 7.5h10M4 15l1.5 1.5L8 14M10 15.5h10",
    lock: "M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3",
    key: "M14 10a4 4 0 1 0-1.2 2.8L20 20M17 17l2-2",
    copy: "M8 8h11v11H8zM5 16V5h11",
    doc: "M6 3h8l4 4v14H6zM14 3v4h4",
    calendar: "M4 6h16v14H4zM4 10h16M8 3v5M16 3v5",
    mesh: "M6 7a2 2 0 1 0 0-.01M17 5a2 2 0 1 0 0-.01M12 14a2 2 0 1 0 0-.01M5 18a2 2 0 1 0 0-.01M19 17a2 2 0 1 0 0-.01M7.5 8.5l3.2 4M15.6 6.6l-2.6 5.6M10.4 15.2l-3.8 2M13.8 14.6l3.6 1.8",
    chevronLeft: "M15 18l-6-6 6-6",
    chevronRight: "M9 18l6-6-6-6",
    sparkle: "M12 4l1.8 4.6L18.5 10l-4.7 1.6L12 16l-1.8-4.4L5.5 10l4.7-1.4zM18 16l.8 1.9 1.9.8-1.9.7L18 21.5l-.8-2.1-1.9-.7 1.9-.8z",
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name] ?? ""} />
</svg>
