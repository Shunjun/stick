<script lang="ts">
  import type { Snippet } from "svelte";

  let { list = $bindable(), vertical, count, children }: {
    list?: HTMLUListElement;
    vertical: boolean;
    count: number;
    children: Snippet;
  } = $props();

  let viewport = $state(0);
  let extent = $state(0);
  let position = $state(0);
  let length = $derived(Math.min(viewport, Math.max(28, viewport * viewport / (extent || 1))));
  let travel = $derived(viewport - length);
  let start = $derived(travel * Math.max(0, Math.min(1, position / (extent - viewport || 1))));

  function measure() {
    if (!list) return;
    viewport = vertical ? list.clientHeight : list.clientWidth;
    extent = vertical ? list.scrollHeight : list.scrollWidth;
    position = vertical ? list.scrollTop : list.scrollLeft;
  }
  $effect(() => {
    if (!list || !count) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    if (list.firstElementChild) observer.observe(list.firstElementChild);
    return () => observer.disconnect();
  });

  function wheel(event: WheelEvent) {
    if (!list || vertical || event.deltaX || event.ctrlKey || event.shiftKey || !travel) return;
    const previous = list.scrollLeft;
    const unit = event.deltaMode === 1 ? 32 : event.deltaMode === 2 ? viewport : 1;
    list.scrollLeft += event.deltaY * unit;
    if (list.scrollLeft !== previous) event.preventDefault();
  }

  let anchor = 0;
  function grab(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    anchor = (vertical ? event.clientY : event.clientX) - start;
  }
  function drag(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (!list || !travel || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const pixels = (vertical ? event.clientY : event.clientX) - anchor;
    list[vertical ? "scrollTop" : "scrollLeft"] = pixels * (extent - viewport) / travel;
  }
</script>

<div class="shelf-list" class:vertical>
  <ul class="entries" bind:this={list} onscroll={measure} onwheel={wheel}>
    {@render children()}
  </ul>
  {#if travel > 0}
    <span
      aria-hidden="true"
      class="scroll-thumb"
      style:--start={start + "px"}
      style:--length={length + "px"}
      onpointerdown={grab}
      onpointermove={drag}
    ></span>
  {/if}
</div>

<style>
  .shelf-list {
    position: relative;
    min-height: 0;
  }
  .entries {
    scrollbar-width: none;
  }
  .entries::-webkit-scrollbar {
    display: none;
  }
  .vertical {
    flex: 1;
  }
  .vertical .entries {
    height: 100%;
    align-content: start;
    overflow-y: auto;
    grid-template-columns: 1fr;
  }
  .scroll-thumb {
    position: absolute;
    background: #bcbec6;
    border-radius: 3px;
    touch-action: none;
    user-select: none;
  }
  .shelf-list:not(.vertical) .scroll-thumb {
    left: var(--start);
    bottom: -1px;
    width: var(--length);
    height: 3px;
  }
  .vertical .scroll-thumb {
    top: var(--start);
    right: -9px;
    height: var(--length);
    width: 3px;
  }
  .scroll-thumb::before {
    content: "";
    position: absolute;
    inset: -4px;
  }
</style>
