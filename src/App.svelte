<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";

  type Peer = { id: string; name: string; online: boolean };
  type State = {
    deviceName: string;
    groupId: string | null;
    peers: Peer[];
    platform: string;
  };
  type Entry = { id: number; recency: number; text: string; source: string; createdAt: number };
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
      preview: text.length > previewLimit ? text.slice(0, end) + "…" : text,
    };
  }

  const pageSize = 30;
  const historyLimit = 1000;
  const dateFormat = new Intl.DateTimeFormat("zh-CN", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  let deviceState = $state<State | null>(null);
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
  let section = $state<"history" | "devices">("history");
  let dialog: HTMLDialogElement;
  let dialogOpen = $state(false);
  let modal = $state<"send" | "invite" | "join">("send");
  let alive = false,
    generation = 0;
  let timer: ReturnType<typeof setTimeout>;
  const deletedDuringPage = new Set<number>();
  let prunedThrough = 0;
  let online = $derived(
    deviceState?.peers.filter((peer) => peer.online).length ?? 0,
  );

  function combine(entries: Preview[]) {
    const latest = new Map<number, Preview>();
    for (const entry of entries) {
      const previous = latest.get(entry.id);
      if (!previous || previous.recency < entry.recency) latest.set(entry.id, entry);
    }
    return [...latest.values()]
      .sort((a, b) => b.recency - a.recency)
      .slice(0, historyLimit);
  }
  // SQLite lower() folds ASCII characters when matching stored history.
  function fold(text: string) {
    return text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
  }
  function matches(e: Entry) {
    return !query || fold(e.text).includes(fold(query));
  }
  function remove(id: number) {
    if (loading) deletedDuringPage.add(id);
    rows = rows.filter((row) => row.id !== id);
    for (const status of Object.values(deliveries)) {
      if (status.id === id) delete deliveries[status.recency];
    }
  }

  function recordDelivery(d: Delivery) {
    if (d.recency <= prunedThrough) return;
    const previous = deliveries[d.recency];
    if (previous && previous.confirmed >= d.confirmed) return;
    deliveries[d.recency] = d;
    const statuses = Object.values(deliveries);
    if (statuses.length > historyLimit) {
      const oldest = statuses.reduce((a, b) => a.recency < b.recency ? a : b);
      delete deliveries[oldest.recency];
    }
  }
  async function page(reset: boolean) {
    const version = ++generation;
    if (reset) {
      query = input.trim();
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
      });
      if (!alive || version !== generation) return;
      rows = combine([
        ...rows,
        ...entries
          .filter((e) => e.recency > prunedThrough && !deletedDuringPage.has(e.id))
          .map(preview),
      ]);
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
          prunedThrough = Math.max(recency, prunedThrough);
          rows = rows.filter((row) => row.recency > prunedThrough);
          for (const status of Object.values(deliveries)) {
            if (status.recency <= prunedThrough) delete deliveries[status.recency];
          }
          if (before !== null && before <= prunedThrough + 1) more = false;
        });
        if (!alive) return;
        await subscribe<Entry>("stick-entry", (e) => {
          if (e.recency > prunedThrough && matches(e)) rows = combine([...rows, preview(e)]);
        });
        if (!alive) return;
        await subscribe<Delivery>("stick-delivery", recordDelivery);
        if (!alive) return;
        const initial = invoke<State>("get_state").then((s) => {
          if (alive && !stateChanged) deviceState = s;
        });
        ready = true;
        await Promise.all([initial, page(true)]);
      } catch (e) {
        if (alive) error = "连接本机服务失败：" + String(e);
      }
    }
    void start();
    return () => {
      alive = false;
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
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function openModal(kind: typeof modal) {
    modal = kind;
    invite = "";
    token = "";
    result = "";
    error = "";
    await tick();
    dialog.showModal();
    dialogOpen = true;
  }
  function close() {
    dialog.close();
  }
  function deliveryLabel(d: Delivery) {
    if (!d.total) return "发送时无在线设备";
    return d.confirmed === d.total
      ? "已全部送达"
      : "已确认 " + d.confirmed + " / " + d.total;
  }
</script>

<header>
  <div class="bar">
    <a
      class="brand"
      href="#history"
      onclick={() => (section = "history")}
      aria-label="Stick 历史记录"
    >
      <span class="mark" aria-hidden="true">▤</span>Stick
    </a><span class="product">局域网剪贴板</span><span class="local">
      <i class:active={!!deviceState}></i>{deviceState?.deviceName ??
        "本机服务"}
    </span>
  </div>
</header>
<main>
  <aside>
    <nav aria-label="工作区">
      <button
        class:selected={section === "history"}
        aria-current={section === "history" ? "page" : undefined}
        onclick={() => (section = "history")}
      >
        <span aria-hidden="true">▤</span> 历史记录
      </button><button
        class:selected={section === "devices"}
        aria-current={section === "devices" ? "page" : undefined}
        onclick={() => (section = "devices")}
      >
        <span aria-hidden="true">▦</span> 设备与配对
      </button>
    </nav>
    <div class="network">
      <i class:active={online > 0}></i><span>
        {deviceState ? online + " 台设备在线" : "等待本机服务"}
      </span>
    </div>
  </aside>
  <section class="content">
    <div class="title">
      <h1>{section === "history" ? "历史记录" : "设备与配对"}</h1>
      {#if section === "history"}<button
          class="primary"
          disabled={!ready}
          onclick={() => openModal("send")}
        >
          ＋ 发送文本
        </button>{/if}
    </div>
    {#if error && !dialogOpen}<div class="alert" role="alert">{error}</div>{/if}
    {#if result && !dialogOpen}<div class="notice" role="status">
        {result}
      </div>{/if}
    {#if section === "history"}
      <div class="tools">
        <label class="search">
          <span aria-hidden="true">⌕</span><input
            type="search"
            placeholder="搜索历史文本"
            aria-label="搜索历史文本"
            bind:value={input}
            oninput={search}
          />
        </label><button
          disabled={!ready || busy}
          onclick={() =>
            action(() => invoke("import_clipboard"), "已导入剪贴板")}
        >
          从剪贴板导入
        </button>
      </div>
      {#if rows.length}
        <ul class="entries">
          {#each rows as e (e.id)}
            <li>
              <div class="meta">
                <strong>{e.source}</strong><time
                  datetime={new Date(e.createdAt).toISOString()}
                >
                  {dateFormat.format(e.createdAt)}
                </time>
              </div>
              <pre>{e.preview}</pre>
              <div class="foot">
                <small>
                  {deliveries[e.recency]?.id === e.id ? deliveryLabel(deliveries[e.recency]) : ""}
                </small><button
                  disabled={busy}
                  onclick={() =>
                    action(
                      () => invoke("copy_entry", { id: e.id }),
                      "已复制文本",
                    )}
                >
                  复制
                </button><button
                  class="delete"
                  disabled={busy}
                  onclick={() =>
                    action(async () => {
                      await invoke("delete_entry", { id: e.id });
                      remove(e.id);
                    }, "已删除记录")}
                >
                  删除
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {:else}
        <div class="empty">
          <div class="paper" aria-hidden="true"><b></b><b></b><b></b></div>
          <h2>
            {loading
              ? "正在读取历史"
              : !ready || error
                ? "历史暂不可用"
                : input.trim()
                  ? "没有匹配的记录"
                  : "暂无剪贴记录"}
          </h2>
          <p>
            {input.trim()
              ? "试试其他关键词。"
              : "在这里查看本机和组内设备收发的文本。"}
          </p>
        </div>
      {/if}
      {#if more}<button
          class="load"
          disabled={loading}
          onclick={() => page(false)}
        >
          {loading ? "读取中…" : "加载更多"}
        </button>{/if}
    {:else}
      <div class="card">
        <h2>设备组</h2>
        <p>
          {deviceState?.groupId
            ? "已加入设备组"
            : deviceState
              ? "本机尚未加入设备组"
              : "本机状态暂不可用"}
        </p>
        {#if deviceState?.groupId}<code>{deviceState.groupId}</code>{/if}
        <div class="actions">
          <button
            class="primary"
            disabled={!deviceState}
            onclick={() => openModal("invite")}
          >
            创建邀请
          </button><button
            disabled={!deviceState || deviceState.groupId !== null}
            onclick={() => openModal("join")}
          >
            使用邀请加入
          </button>
        </div>
      </div>
      <h2 class="sub">组内设备</h2>
      <div class="card peers">
        {#if deviceState}{#each deviceState.peers as peer (peer.id)}<div>
              <strong>{peer.name}</strong><span>
                <i class:active={peer.online}></i>{peer.online
                  ? "在线"
                  : "离线"}
              </span>
            </div>{:else}<p>暂无其他设备</p>{/each}{:else}<p>
            等待读取设备列表
          </p>{/if}
      </div>
    {/if}
  </section>
</main>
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
      {modal === "send"
        ? "发送文本"
        : modal === "join"
          ? "加入设备组"
          : "邀请设备"}
    </h2>
    <button aria-label="关闭" onclick={close}>×</button>
  </div>
  {#if modal === "send"}
    <label>
      文本内容<textarea placeholder="粘贴或输入文本…" bind:value={draft}
      ></textarea>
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
      邀请令牌<textarea bind:value={invite} placeholder="粘贴对方提供的邀请令牌"
      ></textarea>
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
      请通过可信渠道将一次性邀请交给对方。{deviceState?.groupId
        ? ""
        : "创建邀请时将建立设备组。"}
    </p>
    {#if token}<label>
        邀请令牌<textarea
          readonly
          value={token}
          onfocus={(e) => e.currentTarget.select()}></textarea>
      </label><button
        onclick={() =>
          action(() => navigator.clipboard.writeText(token), "已复制邀请")}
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
