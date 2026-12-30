<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";

  type Access = "missing" | "pending" | "ready";
  const seen = "stick.pasteGuideSeen";
  let access = $state<Access>();
  let dialog: HTMLDialogElement;
  let openedWindow = false;
  let requesting = $state(false);
  let waiting = $state(false);
  let failure = $state("");
  let timer: ReturnType<typeof setTimeout>;
  let deadline = 0;
  let active = true;
  let revision = 0;

  async function check() {
    const current = ++revision;
    clearTimeout(timer);
    try {
      const status = await invoke<Access>("paste_access");
      if (!active || current !== revision) return;
      access = status;
      if (access === "ready") {
        waiting = false;
        failure = "";
      }
    } catch {
      if (!active || current !== revision) return;
      failure = "暂时无法检查权限，请稍后重试。";
    }
    if (waiting && dialog.open && Date.now() < deadline) {
      timer = setTimeout(check, 1000);
    } else {
      waiting = false;
    }
  }

  async function guideOnLaunch() {
    await check();
    if (!active) return;
    window.addEventListener("focus", check);
    if (!access || localStorage.getItem(seen)) return;
    // Remember only that the introduction was shown. Permission is always read from macOS.
    if (access !== "ready") {
      try {
        openedWindow = await invoke<boolean>("paste_guide_window", { visible: true });
      } catch {
        return;
      }
      if (!active) return;
      dialog.showModal();
    }
    localStorage.setItem(seen, "1");
  }

  async function request() {
    if (requesting) return;
    if (!dialog.open) dialog.showModal();
    requesting = true;
    failure = "";
    try {
      await invoke("open_paste_settings");
      if (!active || !dialog.open) return;
      waiting = true;
      deadline = Date.now() + 120000;
      await check();
    } catch {
      failure = "无法自动跳转。请打开「系统设置 → 隐私与安全性 → 辅助功能」，允许 Stick。";
    } finally {
      requesting = false;
    }
  }

  function finish() {
    clearTimeout(timer);
    waiting = false;
    failure = "";
    if (openedWindow) {
      openedWindow = false;
      void invoke("paste_guide_window", { visible: false }).catch(() => {});
    }
  }

  onMount(() => {
    const stop = listen("stick-preferences-hidden", () => {
      // The red close button hides the webview instead of destroying it.
      openedWindow = false;
      if (dialog.open) dialog.close();
    });
    void guideOnLaunch();
    return () => {
      active = false;
      void stop.then((unlisten) => unlisten());
      clearTimeout(timer);
      window.removeEventListener("focus", check);
    };
  });
</script>

<div class="pref-row">
  <span class="field-name">自动粘贴</span>
  <div class="actions">
    {#if access === "ready"}
      <span class="granted"><Icon name="check" size={14} />辅助功能已授权</span>
    {:else}
      <button disabled={requesting} onclick={request}>
        {access === "pending" ? "查看辅助功能" : "开启辅助功能"}
      </button>
      <span class="help">{access === "pending" ? "请重新启动 Stick" : "可手动粘贴"}</span>
    {/if}
  </div>
</div>

<dialog bind:this={dialog} class="paste-guide" aria-labelledby="paste-heading" onclose={finish}>
  <div class="guide-title">
    <span class="guide-icon" class:ready={access === "ready"}>
      <Icon name={access === "ready" ? "check" : "clipboard"} size={21} />
    </span>
    <h2 id="paste-heading">{access === "ready" ? "已开启自动粘贴" : "开启自动粘贴"}</h2>
  </div>
  {#if access === "ready"}
    <p>回到输入框，按 ⌘⇧V 打开历史，选中记录后按回车即可粘贴。</p>
    <div class="actions"><button class="primary" onclick={() => dialog.close()}>完成</button></div>
  {:else}
    <p>开启「辅助功能」后，Stick 可将选中的记录粘贴到当前输入框，也能帮你跳过从密码框复制的内容。暂不开启时，可按 ⌘V 手动粘贴。</p>
    {#if failure}
      <p role="alert" class="warning">{failure}</p>
    {:else if access === "pending"}
      <p role="status">辅助功能已授权，但系统尚未允许发送粘贴键。若仍未生效，请重新启动 Stick。</p>
    {:else if waiting}
      <p role="status">等待授权。请开启 Stick 旁的开关。若列表中没有 Stick，点按「＋」添加应用。</p>
    {:else}
      <p class="help">在「隐私与安全性 → 辅助功能」中开启 Stick。</p>
    {/if}
    <div class="actions">
      <button onclick={() => dialog.close()}>稍后再说</button>
      <button class="primary" disabled={requesting} onclick={request}>打开系统设置</button>
    </div>
  {/if}
</dialog>

<style>
  .guide-title, .granted {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .granted {
    color: #147740;
    gap: 4px;
  }
  .guide-icon {
    display: grid;
    place-items: center;
    width: 33px;
    height: 33px;
    background: var(--red);
    border-radius: 9px;
    color: white;
  }
  .guide-icon.ready {
    background: #21834e;
  }
  .paste-guide .actions {
    justify-content: flex-end;
  }
  .paste-guide p {
    line-height: 1.6;
  }
  .paste-guide p[role="status"] {
    color: #565661;
    background: #f4f4f6;
    padding: 7px 10px;
    border-radius: 7px;
  }
</style>
