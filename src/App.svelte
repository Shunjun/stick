<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";

  import Icon from "./Icon.svelte";
  import Preferences from "./Preferences.svelte";
  import ShelfList from "./ShelfList.svelte";
  import { categories, defaults, type Category, type Preferences as Prefs } from "./preferences";
  const sections = Object.keys(categories) as Category[];
  const types = { all: "全部", text: "文本", link: "链接", image: "图片", color: "颜色" };
  type Filter = keyof typeof types;
  type Kind = Exclude<Filter, "all">;
  const filters = Object.keys(types) as Filter[];
  type Peer = { id: string; name: string; online: boolean };
  type State = {
    deviceName: string;
    groupId: string | null;
    peers: Peer[];
    platform: string;
    captureImages: boolean;
    settings?: Prefs;
  };
  type Entry = {
    id: number;
    recency: number;
    text: string;
    source: string;
    createdAt: number;
    kind: Kind;
    detail: string;
    thumbnail?: string;
    remote?: string;
    icon?: string;
  };
  type Delivery = { id: number; recency: number; confirmed: number; total: number };

  type Preview = Omit<Entry, "text"> & { preview: string };
  const previewLimit = 400;
  function preview({ text, ...meta }: Entry): Preview {
    // Keep surrogate pairs intact at the preview boundary.
    const end = /[\uD800-\uDBFF]/.test(text.charAt(previewLimit - 1))
      ? previewLimit - 1
      : previewLimit;
    return {
      ...meta,
      kind: meta.kind ?? "text",
      preview: text.length > previewLimit ? text.slice(0, end) + "…" : text,
    };
  }

  const pageSize = 30;
  const dateFormat = new Intl.DateTimeFormat("zh-CN", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  let deviceState = $state<State | null>(null);
  let historyLimit = $derived(deviceState?.settings?.limit ?? defaults.limit);
  let rows = $state<Preview[]>([]);
  let deliveries = $state<Record<number, Delivery>>({});
  let input = $state(""),
    query = "",
    before: number | null = null;
  let ready = $state(false),
    loading = $state(false),
    more = $state(false);
  let error = $state(""),
    result = $state(""),
    busy = $state(false);
  let draft = $state(""),
    invite = $state(""),
    token = $state("");
  let section = $state<Category>("settings");
  let shelf: HTMLDialogElement;
  let shelfOpen = $state(false);
  let edge = $derived(deviceState?.settings?.edge ?? "bottom");
  let native = $derived(["windows", "macos"].includes(deviceState?.platform ?? ""));
  let latestDelivery = $state<Delivery>();
  async function openShelf() {
    shelfOpen = true;
    kind = "all";
    input = "";
    await tick();
    shelf.showModal();
    void page(true);
  }
  function resetShelf() {
    shelfOpen = false;
    clearTimeout(timer);
    clearTimeout(countTimer);
    generation++;
    countVersion++;
    rows = [];
    loading = false;
    input = query = "";
    deletedDuringPage.clear();
  }
  function dismissOutside(event: PointerEvent) {
    // A modal dialog receives its own backdrop's events, including touches.
    if (event.target !== shelf) return;
    const { left, right, top, bottom } = shelf.getBoundingClientRect();
    if (event.clientX < left || event.clientX >= right || event.clientY < top || event.clientY >= bottom)
      shelf.close();
  }
  let kind = $state<Filter>("all");
  let total = $state(0);
  let selection = $state<number | null>(null);
  let selected = $derived(rows.find((r) => r.id === selection) ?? rows[0]);
  let mobile = $derived(["android", "ios"].includes(deviceState?.platform ?? ""));
  let mod = $derived(deviceState?.platform === "macos" ? "⌘" : "Ctrl");
  let grid = $state<HTMLUListElement>();
  let searchBox = $state<HTMLInputElement>();
  let stamp = $state(Date.now());
  let noticeTimer: ReturnType<typeof setTimeout>;
  let countTimer: ReturnType<typeof setTimeout>;
  let countVersion = 0;
  let dialog: HTMLDialogElement;
  let dialogOpen = $state(false);
  let modal = $state<"send" | "invite" | "join">("send");
  let alive = false,
    generation = 0;
  let timer: ReturnType<typeof setTimeout>;
  const deletedDuringPage = new Set<number>();
  let prunedThrough = 0;

  function combine(entries: Preview[]) {
    const latest = new Map<number, Preview>();
    for (const entry of entries) {
      const previous = latest.get(entry.id);
      if (!previous || previous.recency < entry.recency) latest.set(entry.id, entry);
    }
    return [...latest.values()].sort((a, b) => b.recency - a.recency).slice(0, historyLimit);
  }
  // SQLite lower() folds ASCII characters when matching stored history.
  function fold(text: string) {
    return text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
  }
  function matches(e: Entry) {
    return (
      (kind === "all" || (e.kind ?? "text") === kind) &&
      (!query || fold(e.text).includes(fold(query)))
    );
  }
  function recount() {
    if (!shelfOpen) return;
    const version = ++countVersion;
    clearTimeout(countTimer);
    countTimer = setTimeout(async () => {
      try {
        const count = await invoke<number>("history_count", { query, kind });
        if (alive && version === countVersion) total = count;
      } catch {
        if (alive && version === countVersion) total = rows.length;
      }
    }, 50);
  }
  function selectType(type: Filter) {
    clearTimeout(timer);
    kind = type;
    if (ready) void page(true);
  }
  function age(time: number) {
    const minutes = Math.floor((stamp - time) / 60000);
    return minutes < 1
      ? "刚刚"
      : minutes < 60
        ? minutes + " 分钟前"
        : minutes < 1440
          ? Math.floor(minutes / 60) + " 小时前"
          : Math.floor(minutes / 1440) + " 天前";
  }
  function copy(e: Preview) {
    return action(
      () => invoke("copy_entry", { id: e.id }),
      e.kind === "image" ? "已复制图片" : "已复制文本",
    );
  }
  function erase(e: Preview) {
    return action(async () => {
      await invoke("delete_entry", { id: e.id });
      remove(e.id);
    }, "已删除记录");
  }
  function keydown(event: KeyboardEvent) {
    if (dialogOpen || event.isComposing || !shelfOpen) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      searchBox?.focus();
      searchBox?.select();
      return;
    }
    if (!selected || !grid || busy) return;
    const searching = event.target === searchBox;
    if (searching && !["ArrowDown", "ArrowUp"].includes(event.key)) return;
    if ((event.ctrlKey || event.metaKey) && event.key === "Backspace") {
      event.preventDefault();
      if (!event.repeat) void erase(selected);
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const columns = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
    const deltas: Record<string, number> = {
      ArrowLeft: -1,
      ArrowRight: 1,
      ArrowUp: -columns,
      ArrowDown: columns,
    };
    if (event.key in deltas) {
      event.preventDefault();
      const index = rows.indexOf(selected);
      const next = searching
        ? 0
        : Math.max(0, Math.min(rows.length - 1, index + deltas[event.key]));
      selection = rows[next].id;
      grid.querySelectorAll<HTMLButtonElement>(".select-card")[next]?.focus();
    } else if (
      event.key === "Enter" &&
      (event.target === document.body ||
        (event.target as Element)?.classList?.contains("select-card"))
    ) {
      event.preventDefault();
      if (!event.repeat) void copy(selected);
    }
  }
  function showSettings() {
    if (shelf.open) shelf.close();
    if (dialog.open) close();
    section = "settings";
  }
  function remove(id: number) {
    removeEntries([id]);
  }
  function removeEntries(ids: number[]) {
    const removed = new Set(ids);
    if (loading) for (const id of removed) deletedDuringPage.add(id);
    const index = rows.findIndex((r) => r.id === selection);
    rows = rows.filter((row) => !removed.has(row.id));
    if (selection !== null && removed.has(selection))
      selection = rows[Math.min(index, rows.length - 1)]?.id ?? null;
    recount();
    for (const status of Object.values(deliveries)) {
      if (removed.has(status.id)) delete deliveries[status.recency];
    }
  }

  function recordDelivery(d: Delivery) {
    if (d.recency <= prunedThrough) return;
    const previous = deliveries[d.recency];
    if (previous && previous.confirmed >= d.confirmed) return;
    deliveries[d.recency] = d;
    if (!latestDelivery || latestDelivery.recency <= d.recency) latestDelivery = d;
    const statuses = Object.values(deliveries);
    if (statuses.length > historyLimit) {
      const oldest = statuses.reduce((a, b) => (a.recency < b.recency ? a : b));
      delete deliveries[oldest.recency];
    }
  }
  async function page(reset: boolean) {
    const version = ++generation;
    if (reset) {
      query = input.trim();
      selection = null;
      total = 0;
      before = null;
      rows = [];
      more = false;
    }
    deletedDuringPage.clear();
    loading = true;
    try {
      const entries = await invoke<Entry[]>("list_history", {
        query,
        before,
        limit: pageSize,
        kind,
      });
      if (!alive || version !== generation) return;
      rows = combine([
        ...rows,
        ...entries
          .filter((e) => e.recency > prunedThrough && !deletedDuringPage.has(e.id))
          .map(preview),
      ]);
      recount();
      before = entries.at(-1)?.recency ?? null;
      more =
        entries.length === pageSize &&
        before !== null &&
        before > prunedThrough + 1 &&
        rows.length < historyLimit;
    } catch (e) {
      if (alive && version === generation) error = "读取历史失败：" + String(e);
    } finally {
      if (version === generation) {
        loading = false;
        deletedDuringPage.clear();
      }
    }
  }
  function search() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (ready) void page(true);
    }, 220);
  }
  onMount(() => {
    alive = true;
    const clock = setInterval(() => (stamp = Date.now()), 30000);
    const stops: UnlistenFn[] = [];
    let stateChanged = false;
    async function subscribe<T>(name: string, receive: (payload: T) => void) {
      const stop = await listen<T>(name, (event) => {
        if (alive) receive(event.payload);
      });
      if (alive) stops.push(stop);
      else stop();
    }
    async function start() {
      try {
        await subscribe<State>("stick-state", (s) => {
          stateChanged = true;
          deviceState = s;
        });
        if (!alive) return;
        await subscribe<string>("stick-error", (message) => {
          error = message;
        });
        if (!alive) return;
        await subscribe<number>("stick-pruned", (recency) => {
          recount();
          prunedThrough = Math.max(recency, prunedThrough);
          rows = rows.filter((row) => row.recency > prunedThrough);
          for (const status of Object.values(deliveries)) {
            if (status.recency <= prunedThrough) delete deliveries[status.recency];
          }
          if (before !== null && before <= prunedThrough + 1) more = false;
        });
        if (!alive) return;
        await subscribe<Entry>("stick-entry", (e) => {
          if (
            shelfOpen &&
            e.recency > prunedThrough &&
            matches(e) &&
            !deletedDuringPage.has(e.id)
          ) {
            rows = combine([...rows, preview(e)]);
            recount();
          }
        });
        if (!alive) return;
        await subscribe<number>("stick-cached", (id) => {
          const row = rows.find((r) => r.id === id);
          if (row) row.remote = undefined;
        });
        await subscribe<number>("stick-deleted", remove);
        await subscribe<number[]>("stick-evicted", removeEntries);
        await subscribe<void>("stick-settings", showSettings);
        await subscribe<Delivery>("stick-delivery", recordDelivery);
        if (!alive) return;
        const initial = invoke<State>("get_state").then((s) => {
          if (alive && !stateChanged) deviceState = s;
        });
        await initial;
        ready = true;
      } catch (e) {
        if (alive) error = "连接本机服务失败：" + String(e);
      }
    }
    void start();
    return () => {
      alive = false;
      clearInterval(clock);
      clearTimeout(noticeTimer);
      clearTimeout(countTimer);
      generation++;
      clearTimeout(timer);
      stops.forEach((stop) => stop());
    };
  });
  async function action(work: () => Promise<void>, message: string) {
    if (busy) return;
    busy = true;
    error = "";
    result = "";
    try {
      await work();
      result = message;
      clearTimeout(noticeTimer);
      noticeTimer = setTimeout(() => (result = ""), 2200);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function openModal(next: typeof modal) {
    modal = next;
    invite = "";
    token = "";
    result = "";
    error = "";
    await tick();
    if (!dialog.open) dialog.showModal();
    dialogOpen = true;
  }
  function close() {
    dialog.close();
  }
  function deliveryLabel(d: Delivery) {
    if (!d.total) return "";
    return d.confirmed === d.total ? "已全部送达" : "已确认 " + d.confirmed + " / " + d.total;
  }
</script>

<svelte:window onkeydown={keydown} onblur={() => { if (!mobile && shelf?.open) shelf.close(); }} />

{#snippet status()}
  {#if error && !dialogOpen}<div class="alert" role="alert">
      {error}<button aria-label="关闭错误" class="icon" onclick={() => (error = "")}>
        <Icon name="close" />
      </button>
    </div>{/if}
  {#if result && !dialogOpen}<div class="notice toast" role="status">
      <Icon name="check" />{result}
    </div>{/if}
{/snippet}
<div class="preferences">
  <aside>
    <nav aria-label="设置分类">
      {#each sections.filter((item) => !mobile || item !== "keyboard") as item}
        <button
          class:selected={section === item}
          aria-current={section === item ? "page" : undefined}
          onclick={() => (section = item)}
        >
          <span class="category-icon {item}"><Icon name={item} size={15} /></span>
          {categories[item]}
        </button>
      {/each}
    </nav>
  </aside>
  <main>
    <div class="title">
      <h1>{categories[section]}</h1>
      {#if !native}
        <button disabled={!ready} onclick={openShelf}>
          <Icon name="history" />快速粘贴
        </button>
      {/if}
    </div>
    {#if !shelfOpen}{@render status()}{/if}
    {#if deviceState}
      <Preferences
        {section}
        saved={deviceState.settings ?? defaults}
        platform={deviceState.platform}
        captureImages={deviceState.captureImages ?? true}
        {busy}
        {action}
      />
    {/if}
    {#if section === "devices"}
      <section class="pref-block">
        <div class="pref-row">
          <span class="field-name">本机</span>
          <div class="device">
            <strong>{deviceState?.deviceName ?? "连接中"}</strong>
            {#if deviceState?.groupId}
              <details>
                <summary>设备组编号</summary>
                <code>{deviceState.groupId}</code>
              </details>
            {:else if deviceState}
              <span class="help">尚未配对</span>
            {/if}
          </div>
        </div>
        <div class="pref-row">
          <span class="field-name">配对</span>
          <div class="actions">
            <button disabled={!deviceState} onclick={() => openModal("invite")}>创建邀请</button>
            <button
              disabled={!deviceState || deviceState.groupId !== null}
              onclick={() => openModal("join")}
            >
              使用邀请加入
            </button>
          </div>
        </div>
      </section>
      <section class="pref-block">
        <div class="pref-row">
          <span class="field-name">组内设备</span>
          <div class="peers">
            {#each deviceState?.peers ?? [] as peer (peer.id)}
              <div>
                <span>{peer.name}</span>
                <span class="connection">
                  <i class:online={peer.online}></i>{peer.online ? "在线" : "离线"}
                </span>
              </div>
            {:else}
              <span class="help">暂无其他设备</span>
            {/each}
          </div>
        </div>
      </section>
      <section class="pref-block">
        <div class="pref-row">
          <span class="field-name">手动发送</span>
          <div>
            <div class="actions">
              <button
                aria-label="从剪贴板导入"
                disabled={!ready || busy}
                onclick={() => action(() => invoke("import_clipboard"), "已导入剪贴板")}
              >
                从剪贴板导入
              </button>
              <button disabled={!ready} onclick={() => openModal("send")}>发送文本</button>
            </div>
            <p class="help">仅发送给当前在线的设备，离线期间不补发。</p>
            {#if latestDelivery}<p class="help" role="status">
                {deliveryLabel(latestDelivery)}
              </p>{/if}
          </div>
        </div>
      </section>
    {/if}
  </main>
</div>
<dialog
  bind:this={shelf}
  class="shelf {edge}"
  onpointerdown={dismissOutside}
  onclose={resetShelf}
  aria-label="快速粘贴"
>
  {#if shelfOpen}
    {@render status()}
    <div class="tools">
      <label class="search">
        <Icon name="search" size={17} />
        <input
          type="search"
          placeholder="搜索剪贴板"
          aria-label="搜索历史文本"
          bind:this={searchBox}
          bind:value={input}
          oninput={search}
        />
        {#if !mobile && !input}<kbd>{mod} F</kbd>{/if}
      </label>
      <div class="filters" role="group" aria-label="按类型筛选">
        {#each filters.filter((t) => !mobile || t !== "image") as type}
          <button
            class:selected={kind === type}
            aria-pressed={kind === type}
            onclick={() => selectType(type)}
          >
            {types[type]}
          </button>
        {/each}
      </div>
      <span class="count" title="已显示 / 匹配总数">
        {rows.length} / {Math.max(rows.length, total)}
      </span>
      <button class="icon gear" aria-label="设置" onclick={showSettings}>
        <Icon name="settings" size={19} />
      </button>
      <button class="icon dismiss" aria-label="关闭历史" onclick={() => shelf.close()}>
        <Icon name="close" size={18} />
      </button>
    </div>
    {#if rows.length}
      <ShelfList bind:list={grid} vertical={edge === "left" || edge === "right"} count={rows.length}>
        {#each rows as e (e.id)}
          <li class:selected={selected?.id === e.id} class={e.kind}>
            <button
              class="select-card"
              title={e.source +
                " · " +
                dateFormat.format(e.createdAt) +
                (deliveries[e.recency]?.total === 0 ? " · 发送时无在线设备" : "")}
              aria-label={types[e.kind] + " · " + e.source + " · " + e.preview.slice(0, 60)}
              aria-pressed={selected?.id === e.id}
              onfocus={() => (selection = e.id)}
              onclick={() => (selection = e.id)}
              ondblclick={() => copy(e)}
            ></button>
            <div class="meta">
              {#if e.icon}
                <img src={"data:image/png;base64," + e.icon} alt="" width="17" height="17" />
              {:else}
                <span class="badge"><Icon name={e.kind} size={13} /></span>
              {/if}
              <strong title={e.source}>
                {e.source === deviceState?.deviceName ? "本机" : e.source}
              </strong>
              <div class="item-actions">
                <button
                  class="icon"
                  disabled={busy}
                  aria-label="复制"
                  title={e.kind === "image" ? "复制图片" : "复制并同步到在线设备"}
                  onclick={() => copy(e)}
                >
                  <Icon name="copy" size={15} />
                </button>
                <button
                  class="icon delete"
                  disabled={busy}
                  aria-label="删除"
                  title="删除"
                  onclick={() => erase(e)}
                >
                  <Icon name="delete" size={15} />
                </button>
              </div>
            </div>
            <div class="payload">
              {#if e.kind === "image" && e.thumbnail}
                <img
                  src={"data:image/png;base64," + e.thumbnail}
                  alt={"图片 " + e.detail}
                  loading="lazy"
                />
              {:else if e.kind === "color"}
                <div class="swatch" style:background-color={e.detail}></div>
                <pre>{e.preview}</pre>
              {:else}
                {#if e.kind === "link"}<b>{e.detail}</b>{/if}
                <pre>{e.preview}</pre>
              {/if}
            </div>
            <div class="foot">
              <span>{types[e.kind]}{e.remote ? " · 待下载" : ""}</span>
              <small>
                {deliveries[e.recency]?.id === e.id ? deliveryLabel(deliveries[e.recency]) : ""}
              </small>
              <time
                datetime={new Date(e.createdAt).toISOString()}
                title={dateFormat.format(e.createdAt)}
              >
                {age(e.createdAt)}
              </time>
            </div>
          </li>
        {/each}
      </ShelfList>
    {:else}
      <div class="empty">
        <div class="empty-icon"><Icon name={kind === "all" ? "clipboard" : kind} size={30} /></div>
        <h2>
          {loading
            ? "正在读取历史"
            : !ready || error
              ? "历史暂不可用"
              : input.trim()
                ? "没有匹配的记录"
                : kind === "all"
                  ? "暂无剪贴记录"
                  : "还没有" + types[kind] + "记录"}
        </h2>
        <p>
          {input.trim()
            ? "试试其他关键词或类型。"
            : mobile
              ? "导入剪贴板或接收其他在线设备发送的文本。"
              : "复制的内容会按类型自动归类。"}
        </p>
      </div>
    {/if}
    {#if more}<button class="load" disabled={loading} onclick={() => page(false)}>
        {loading ? "读取中…" : "加载更多"}
      </button>{/if}
  {/if}
</dialog>
<dialog
  bind:this={dialog}
  onclose={() => {
    dialogOpen = false;
    token = "";
    invite = "";
  }}
  aria-labelledby="dialog-title"
>
  <div class="title">
    <h2 id="dialog-title">
      {modal === "send" ? "发送文本" : modal === "join" ? "加入设备组" : "邀请设备"}
    </h2>
    <button class="icon" aria-label="关闭" onclick={close}><Icon name="close" size={18} /></button>
  </div>
  {#if modal === "send"}
    <label>
      文本内容<textarea placeholder="粘贴或输入文本…" bind:value={draft}></textarea>
    </label><button
      class="primary"
      disabled={busy || !draft.trim()}
      onclick={() =>
        action(async () => {
          await invoke("send_text", { text: draft });
          draft = "";
          close();
        }, "文本已提交")}
    >
      发送
    </button>
  {:else if modal === "join"}
    <label>
      邀请令牌<textarea bind:value={invite} placeholder="粘贴对方提供的邀请令牌"></textarea>
    </label><button
      class="primary"
      disabled={busy || !invite.trim() || deviceState?.groupId !== null}
      onclick={() =>
        action(async () => {
          await invoke("join_group", { invite: invite.trim() });
          close();
        }, "已加入设备组")}
    >
      加入设备组
    </button>
  {:else}
    <p>
      请通过可信渠道将一次性邀请交给对方。{deviceState?.groupId ? "" : "创建邀请时将建立设备组。"}
    </p>
    {#if token}<label>
        邀请令牌<textarea readonly value={token} onfocus={(e) => e.currentTarget.select()}
        ></textarea>
      </label><button
        onclick={() => action(() => navigator.clipboard.writeText(token), "已复制邀请")}
      >
        复制邀请
      </button>
    {:else}<button
        class="primary"
        disabled={busy}
        onclick={() =>
          action(async () => {
            token = await invoke<string>("create_invite");
          }, "邀请已生成")}
      >
        生成邀请
      </button>{/if}
  {/if}
  {#if error && dialogOpen}<div class="alert" role="alert">
      {error}
    </div>{/if}{#if result && dialogOpen}<div class="notice" role="status">
      {result}
    </div>{/if}
</dialog>
