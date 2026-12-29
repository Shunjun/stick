<script lang="ts">
  const icons = {
    keyboard:
      "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2ZM6 9h.2M10 9h.2M14 9h.2M18 9h.2M6 12h.2M10 12h.2M14 12h.2M18 12h.2M9 15.5h6",
    history: "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l3 2",
    devices:
      "M11 17H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v1M6 21h5M9 17v4M16 10h4a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-4a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2M17.5 18h1",
    settings:
      "M9 4 10 2h4l1 2 2 1 2-.2 2 3.5-1 2v3.4l1 2-2 3.5-2-.2-2 1-1 2h-4l-1-2-2-1-2 .2-2-3.5 1-2v-3.4l-1-2 2-3.5L7 5ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0",
    plus: "M5 12h14M12 5v14",
    close: "M6 6l12 12M6 18 18 6",
    search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6",
    copy: "M10 8h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2ZM16 5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2",
    delete: "M3 6h18M9 6V3h6v3M5 6l1 13q.1 2 2 2h8q1.9 0 2-2l1-13M10 10v7M14 10v7",
    clipboard:
      "M8 5H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M9 3h6q1 0 1 1v2q0 1-1 1H9Q8 7 8 6V4q0-1 1-1ZM12 11v6m-3-3 3 3 3-3",
    text: "M4 8V5h16v3M12 5v14m-4 0h8",
    link: "m10 14 4-4m-6 0-2 2a4.3 4.3 0 0 0 6 6l2-2m-4-8 2-2a4.3 4.3 0 0 1 6 6l-2 2",
    image:
      "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM3 17l5-5 4 4 4-5 5 6M10 8a1 1 0 1 1-2 0 1 1 0 1 1 2 0",
    color: "M12 2c-1 4-7 8-7 13a7 7 0 1 0 14 0C19 10 13 6 12 2ZM8 15q0 3 3 3",
    check: "m5 12 4 4 10-10",
  };
  let { name, size = 16 }: { name: keyof typeof icons; size?: number } = $props();
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linejoin="round"
  stroke-linecap="round"
>
  <path d={icons[name]} />
</svg>
