<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { untrack } from "svelte";
  import PasteAccess from "./PasteAccess.svelte";
  import { edges, type Preferences, type Category } from "./preferences";
  let {
    saved,
    section,
    platform,
    captureImages,
    busy,
    action,
  }: {
    saved: Preferences;
    section: Category;
    platform: string;
    captureImages: boolean;
    busy: boolean;
    action: (work: () => Promise<void>, message: string) => Promise<void>;
  } = $props();
  const places = Object.keys(edges) as (keyof typeof edges)[];
  let desktop = $derived(["windows", "macos"].includes(platform));
  let mobile = $derived(["ios", "android"].includes(platform));
  let mac = $derived(platform === "macos");
  let mod = $derived(mac ? "⌘" : "Ctrl");
  let startup = $state<boolean | null>(null);
  let startError = $state("");
  let draft = $state(untrack(() => ({ ...saved })));
  let position = $derived(saved.edge);
  let confirmation = $state(0);
  let savedCleanup = $state(false);
  let valid = $derived(Number.isInteger(draft.limit) && draft.limit > 0 && draft.limit <= 10000);
  let dirty = $derived(
    draft.hours !== saved.hours ||
      draft.imageHours !== saved.imageHours ||
      draft.limit !== saved.limit,
  );
  const times = [
    [1, "1 小时"],
    [6, "6 小时"],
    [24, "24 小时"],
    [72, "3 天"],
    [168, "7 天"],
    [720, "30 天"],
    [2160, "90 天"],
    [8760, "1 年"],
  ] as const;
  async function readStartup() {
    if (!desktop) return;
    try {
      startup = await invoke<boolean>("autostart");
      startError = "";
    } catch (e) {
      startError = "读取登录启动状态失败，" + String(e);
    }
  }
  $effect(() => {
    if (!desktop) return;
    void readStartup();
    window.addEventListener("focus", readStartup);
    return () => window.removeEventListener("focus", readStartup);
  });
  function setStartup(enabled: boolean) {
    void action(
      async () => {
        startup = await invoke<boolean>("autostart", { enabled });
        if (startup !== enabled) throw Error("请检查系统的登录项设置");
      },
      enabled ? "已开启登录启动" : "已关闭登录启动",
    );
  }
  function update(patch: Partial<Preferences>) {
    void action(async () => {
      try {
        await invoke("save_settings", { settings: { ...saved, ...patch }, confirmed: 0 });
      } catch (error) {
        position = saved.edge;
        throw error;
      }
    }, "");
  }
  function save() {
    if (!valid || busy) return;
    const settings = {
      ...saved,
      limit: draft.limit,
      hours: draft.hours,
      imageHours: draft.imageHours,
    };
    void action(async () => {
      savedCleanup = false;
      const confirmed = confirmation;
      confirmation = 0;
      if (!confirmed) {
        const count = await invoke<number>("preview_settings", { settings });
        if (count) {
          confirmation = count;
          return;
        }
      }
      await invoke("save_settings", { settings, confirmed });
      savedCleanup = true;
    }, "");
  }
  let shift = $derived(mac ? "⇧" : "Shift");
  function edited() {
    confirmation = 0;
    savedCleanup = false;
  }
</script>

{#if section === "settings"}
  {#if desktop}
    <section class="pref-block">
      <div class="pref-row">
        <span class="field-name">启动</span>
        <div>
          <label class="check">
            <input
              role="switch"
              type="checkbox"
              disabled={busy || startup === null}
              checked={startup === true}
              onchange={(e) => {
                const enabled = e.currentTarget.checked;
                e.currentTarget.checked = startup === true;
                setStartup(enabled);
              }}
            />
            登录时自动启动 Stick
          </label>
          {#if startError}<p class="warning" role="alert">{startError}</p>{/if}
          <p class="help">启动后仅在{mac ? "菜单栏" : "系统托盘"}显示图标。</p>
        </div>
      </div>
    </section>
  {/if}
  <section class="pref-block">
    <div class="pref-row">
      <span class="field-name" id="placement">浮层位置</span>
      <div class="places" role="radiogroup" aria-labelledby="placement">
        {#each places as edge}
          <label class:chosen={position === edge}>
            <input
              type="radio"
              name="edge"
              value={edge}
              disabled={busy}
              bind:group={position}
              onchange={() => update({ edge })}
            />
            <span class="monitor {edge}" aria-hidden="true"></span>
            {edges[edge]}
          </label>
        {/each}
      </div>
    </div>
    {#if desktop}
      <div class="pref-row">
        <span class="field-name">呼出历史</span>
        <div>
          <span class="keys">{@render keys([mod, shift, "V"])}</span>
          {#if !mac}<p class="help">左键点击图标打开历史，右键显示菜单。</p>{/if}
        </div>
      </div>
      {#if mac}<PasteAccess />{/if}
    {:else}
      <p class="help indent">点击「快速粘贴」可查看和搜索历史记录。</p>
    {/if}
  </section>
  {#if !mobile}
    <section class="pref-block">
      <div class="pref-row">
        <span class="field-name">图片</span>
        <div>
          <label class="check">
            <input
              role="switch"
              type="checkbox"
              checked={captureImages}
              disabled={busy}
              onchange={(e) => {
                const enabled = e.currentTarget.checked;
                e.currentTarget.checked = captureImages;
                void action(() => invoke("set_capture_images", { enabled }), "");
              }}
            />
            自动记录图片
          </label>
          <label class="check">
            <input
              role="switch"
              type="checkbox"
              checked={saved.syncImages}
              disabled={busy}
              onchange={(e) => {
                const syncImages = e.currentTarget.checked;
                e.currentTarget.checked = saved.syncImages;
                update({ syncImages });
              }}
            />
            跨设备粘贴图片
          </label>
          <p class="help">
            {saved.syncImages
              ? captureImages
                ? "先同步预览，粘贴时再下载原图。"
                : "只共享手动导入的图片。"
              : "关闭后，其他设备无法从本机获取原图。"}
          </p>
        </div>
      </div>
    </section>
  {/if}
{:else if section === "history"}
  <section class="pref-block">
    <label class="pref-row">
      <span class="field-name">历史保留时间</span>
      <select disabled={busy} bind:value={draft.hours} onchange={edited}>
        <option value={0}>不限时间</option>
        {#each times as [value, text]}<option {value}>{text}</option>{/each}
      </select>
    </label>
    {#if !mobile}
      <label class="pref-row">
        <span class="field-name">图片保留时间</span>
        <select disabled={busy} bind:value={draft.imageHours} onchange={edited}>
          {#each times as [value, text]}<option {value}>{text}</option>{/each}
        </select>
      </label>
      <p class="help indent">图片按两项中较短的时间保留。</p>
    {/if}
  </section>
  <section class="pref-block">
    <label class="pref-row">
      <span class="field-name">最多保留条数</span>
      <span class="number-field">
        <input
          disabled={busy}
          type="number"
          min="1"
          max="10000"
          step="1"
          aria-invalid={!valid}
          bind:value={draft.limit}
          oninput={edited}
        />
        <span aria-hidden="true">条</span>
      </span>
    </label>
    <p class="help indent" class:warning={!valid}>
      {valid ? "超过上限时，优先清理最早的记录。" : "请输入 1 到 10000 之间的整数。"}
    </p>
  </section>
  {#if confirmation}
    <p class="warning" role="alert">将从本机清理 {confirmation} 条记录，清理后无法恢复。</p>
  {/if}
  <div class="save actions">
    {#if savedCleanup && !dirty}<span class="help" role="status">已保存</span>{/if}
    {#if dirty}
      <button
        disabled={busy}
        onclick={() => {
          draft = { ...saved };
          edited();
        }}
      >
        取消
      </button>
      <button class="primary" disabled={busy || !valid} onclick={save}>
        {confirmation ? "确认清理" : "保存设置"}
      </button>
    {/if}
  </div>
{:else if section === "keyboard"}
  {#if desktop}
    <section class="pref-block shortcuts">
      <h2>全局</h2>
      {@render shortcut("呼出历史浮层", [mod, shift, "V"])}
      {@render shortcut("打开设置", [mod, mac ? "⌥" : "Alt", shift, "V"])}
    </section>
  {/if}
  <section class="pref-block shortcuts">
    <h2>历史浮层内</h2>
    {@render shortcut("搜索记录", [mod, "F"])}
    {@render shortcut("选择记录", ["←", "↑", "↓", "→"])}
    {#if desktop}{@render shortcut("上一页 / 下一页", ["Page Up", "Page Down"])}{/if}
    {@render shortcut(desktop ? "粘贴所选内容" : "复制所选内容", [mac ? "↩" : "Enter"])}
    {@render shortcut("删除所选记录", [mod, mac ? "⌫" : "Backspace"])}
    {@render shortcut("关闭浮层", ["Esc"])}
  </section>
{/if}

{#snippet keys(values: string[])}
  {#each values as value}<kbd>{value}</kbd>{/each}
{/snippet}
{#snippet shortcut(label: string, values: string[])}
  <div class="shortcut">{label}<span class="keys">{@render keys(values)}</span></div>
{/snippet}
