import { expect, test, type Page } from "@playwright/test";

type Entry = { id: number; recency: number; text: string; source: string; createdAt: number };
declare global {
  interface Window {
    fixture: {
      emit(name: string, payload: unknown): void;
      resolvePage?: (entries: Entry[]) => void;
      copied: number[];
      autostart: boolean;
      access: "missing" | "pending" | "ready";
      openFails: boolean;
      accessChecks: number;
      settingsOpened: number;
      guideWindows: boolean[];
      saved?: { limit: number; edge: string };
      deleted: number[];
      requests: { query: string; before: number | null; kind: string }[];
    };
  }
}
const entry = (id: number, text: string, recency = id): Entry => ({
  id,
  recency,
  text,
  source: "测试设备",
  createdAt: 1000,
});

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const names = new Map<string, number>();
    const fixture: Window["fixture"] = {
      copied: [],
      autostart: false,
      access: "ready",
      openFails: false,
      accessChecks: 0,
      settingsOpened: 0,
      guideWindows: [],
      deleted: [],
      requests: [],
      emit(name, payload) {
        const callback = callbacks.get(names.get(name)!);
        if (!callback) throw Error("Missing subscription: " + name);
        callback({ event: name, payload });
      },
    };
    window.fixture = fixture;
    Object.assign(window, {
      __TAURI_EVENT_PLUGIN_INTERNALS__: {
        unregisterListener(event: string, id: number) {
          if (names.get(event) === id) names.delete(event);
          callbacks.delete(id);
        },
      },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) {
          const id = callbacks.size + 1;
          callbacks.set(id, fn);
          return id;
        },
        async invoke(
          cmd: string,
          args: {
            event: string;
            enabled?: boolean;
            visible: boolean;
            settings: { limit: number; edge: string };
            confirmed: number;
            handler: number;
            id: number;
            query: string;
            before: number | null;
            kind: string;
          },
        ) {
          switch (cmd) {
            case "plugin:event|listen":
              names.set(args.event, args.handler);
              return args.handler;
            case "plugin:event|unlisten":
              return;
            case "get_state":
              return {
                deviceName: "测试机",
                groupId: "同组",
                peers: [],
                platform: "linux",
              };
            case "autostart":
              if (args?.enabled !== undefined) fixture.autostart = args.enabled;
              return fixture.autostart;
            case "paste_access":
              fixture.accessChecks++;
              return fixture.access;
            case "paste_guide_window":
              fixture.guideWindows.push(args.visible);
              return true;
            case "open_paste_settings":
              fixture.settingsOpened++;
              if (fixture.openFails) throw Error("Cannot open System Settings");
              return;
            case "preview_settings":
              return args.settings.limit === 25 ? 3 : 0;
            case "save_settings":
              if (args.settings.limit === 25 && args.confirmed !== 3)
                throw Error("missing confirmation");
              fixture.saved = args.settings;
              fixture.emit("stick-state", {
                deviceName: "测试机",
                groupId: "同组",
                peers: [],
                platform: "linux",
                settings: args.settings,
              });
              return;
            case "history_count":
              return document.querySelectorAll(".entries li").length;
            case "list_history":
              fixture.requests.push({ query: args.query, before: args.before, kind: args.kind });
              return new Promise<Entry[]>((resolve) => {
                fixture.resolvePage = resolve;
              });
            case "delete_entry":
              fixture.deleted.push(args.id);
              return;
            case "copy_entry":
              fixture.copied.push(args.id);
              return;
            default:
              throw Error("Unexpected IPC: " + cmd);
          }
        },
      },
    });
  });
  await page.goto("/");
});
async function openShelf(page: Page) {
  await page.getByRole("button", { name: "快速粘贴", exact: true }).click();
  await page.waitForFunction(() => !!window.fixture.resolvePage);
}

test("淘汰边界覆盖并发快照、陈旧事件和分页，长文本按原 ID 复制", async ({ page }) => {
  await openShelf(page);
  const old = entry(120, "已淘汰");
  const kept = entry(145, "甲".repeat(399) + "😀" + "乙".repeat(2000));
  await page.evaluate(
    ({ old, kept }) => {
      const { emit, resolvePage } = window.fixture;
      emit("stick-entry", old);
      emit("stick-pruned", old.id);
      emit("stick-pruned", old.id - 1);
      emit("stick-entry", old);
      emit("stick-delivery", { id: old.id, recency: old.recency, total: 1, confirmed: 1 });
      resolvePage!(
        Array.from({ length: 30 }, (_, i) => ({
          ...kept,
          id: kept.id - i,
          recency: kept.recency - i,
        })),
      );
    },
    { old, kept },
  );
  const rows = page.locator(".entries li");
  await expect(rows).toHaveCount(25);
  await expect(rows.first().locator("pre")).toHaveText("甲".repeat(399) + "…");
  await expect(page.getByRole("button", { name: "加载更多" })).toHaveCount(0);
  await rows.first().getByRole("button", { name: "复制" }).press("Enter");
  expect(await page.evaluate(() => window.fixture.copied)).toEqual([145]);
  await page.evaluate(() => window.fixture.emit("stick-pruned", 144));
  await expect(rows).toHaveCount(1);
  await page.evaluate(() => window.fixture.emit("stick-error", "剪贴板权限被拒绝"));
  await expect(page.getByRole("alert")).toHaveText("剪贴板权限被拒绝");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /设备与配对/ }).click();
  await expect(page.getByRole("button", { name: "使用邀请加入" })).toBeDisabled();
  await page.evaluate(() =>
    window.fixture.emit("stick-state", {
      deviceName: "测试机",
      groupId: null,
      peers: [],
      platform: "linux",
    }),
  );
  await expect(page.getByRole("button", { name: "使用邀请加入" })).toBeEnabled();
});

test("重复制按 recency 置顶，合并分页快照并隔离每次投递", async ({ page }) => {
  await openShelf(page);
  const initial = Array.from({ length: 30 }, (_, i) => entry(100 - i, "记录" + i, 300 - i));
  const text = "乙".repeat(500) + "Needle";
  const old = entry(5, text, 210);
  const promoted = { ...old, recency: 301, source: "新设备" };
  await page.evaluate((entries) => window.fixture.resolvePage!(entries), initial);
  const rows = page.locator(".entries li");
  await expect(rows).toHaveCount(30);
  await page.getByRole("button", { name: "加载更多" }).click();
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.before)).toBe(271);
  await page.evaluate(
    ({ old, promoted }) => {
      const f = window.fixture;
      f.emit("stick-entry", promoted);
      f.emit("stick-entry", old);
      f.resolvePage!([old]);
      f.emit("stick-delivery", { id: old.id, recency: old.recency, confirmed: 1, total: 1 });
    },
    { old, promoted },
  );
  await expect(rows).toHaveCount(31);
  await expect(rows.first().locator("strong")).toHaveText("新设备");
  await expect(rows.first().locator("small")).toBeEmpty();
  await page.evaluate(() => window.fixture.emit("stick-pruned", 300));
  await expect(rows).toHaveCount(1);

  const search = page.getByRole("searchbox");
  await search.fill("无关");
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.query)).toBe("无关");
  await page.evaluate(({ id, recency }) => {
    const f = window.fixture;
    f.resolvePage!([]);
    f.emit("stick-delivery", { id, recency, confirmed: 1, total: 1 });
  }, promoted);
  await search.fill("needle");
  await expect
    .poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.query))
    .toBe("needle");
  await page.evaluate(
    ({ old, promoted }) => {
      const f = window.fixture;
      f.emit("stick-entry", promoted);
      f.emit("stick-delivery", { id: old.id, recency: old.recency, confirmed: 0, total: 1 });
      f.resolvePage!([]);
    },
    { old, promoted },
  );
  await expect(rows.first().locator("small")).toHaveText("已全部送达");
  await page.evaluate((e) => {
    const f = window.fixture;
    f.emit("stick-delivery", { id: e.id, recency: 302, confirmed: 1, total: 2 });
  }, promoted);
  await expect(rows.first().locator("small")).toHaveText("已全部送达");
  await page.evaluate((e) => {
    const f = window.fixture;
    f.emit("stick-pruned", 301);
    f.emit("stick-entry", { ...e, recency: 302 });
    f.emit("stick-delivery", { id: e.id, recency: e.recency, confirmed: 1, total: 1 });
  }, promoted);
  await expect(rows).toHaveCount(1);
  await expect(rows.first().locator("small")).toHaveText("已确认 1 / 2");
  await rows.first().getByRole("button", { name: "复制" }).click();
  await rows.first().getByRole("button", { name: "删除" }).click();
  await expect(rows).toHaveCount(0);
  expect(
    await page.evaluate(() => [
      window.fixture.copied,
      window.fixture.deleted,
      window.fixture.requests.length,
    ]),
  ).toEqual([[5], [5], 4]);
});

test("类型和关键词共同筛选，实时事件保持类型，面板删除同步", async ({ page }) => {
  await openShelf(page);
  const color = { ...entry(2, "#f59"), kind: "color", detail: "#ff5599" };
  const link = { ...entry(3, "https://example.org/notes"), kind: "link", detail: "example.org" };
  const picture = {
    ...entry(4, "1 × 1"),
    kind: "image",
    detail: "1 × 1",
    thumbnail:
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
  };
  const rows = page.locator(".entries li");
  await page.evaluate((items) => window.fixture.resolvePage!(items), [picture, link, color]);
  await expect(rows).toHaveCount(3);
  await expect(rows.locator("img")).toHaveJSProperty("naturalWidth", 1);
  await expect(rows.locator(".swatch")).toHaveCSS("background-color", "rgb(255, 85, 153)");
  await expect(rows.locator("b")).toHaveText("example.org");
  await page.getByRole("button", { name: "颜色", exact: true }).click();
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.kind)).toBe("color");
  await page.evaluate(
    ({ color, picture }) => {
      window.fixture.resolvePage!([color]);
      window.fixture.emit("stick-entry", picture);
    },
    { color, picture },
  );
  await expect(rows).toHaveCount(1);
  await page.getByRole("searchbox").fill("F59");
  await expect
    .poll(() => page.evaluate(() => window.fixture.requests.at(-1)))
    .toEqual({ query: "F59", kind: "color", before: null });
  await page.evaluate(
    ({ color, link }) => {
      window.fixture.resolvePage!([]);
      window.fixture.emit("stick-entry", color);
      window.fixture.emit("stick-entry", link);
    },
    { color, link },
  );
  await expect(rows.locator("pre")).toHaveText("#f59");
  await page.evaluate(() => window.fixture.emit("stick-deleted", 2));
  await expect(rows).toHaveCount(0);
  await page.evaluate(() => window.fixture.emit("stick-settings", null));
  await expect(page.getByRole("dialog")).not.toBeVisible();
  await expect(page.getByRole("heading", { name: "通用" })).toBeVisible();
});

test("卡片键盘导航、复制、删除及窄屏排版", async ({ page }) => {
  await openShelf(page);
  const records = [entry(3, "第一条"), entry(2, "第二条"), entry(1, "第三条")];
  await page.evaluate((items) => window.fixture.resolvePage!(items), records);
  const rows = page.locator(".entries li");
  await rows.first().locator(".select-card").click();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Enter");
  await expect.poll(() => page.evaluate(() => window.fixture.copied)).toEqual([2]);
  await page.keyboard.press("Control+Backspace");
  await expect.poll(() => page.evaluate(() => window.fixture.deleted)).toEqual([2]);
  await page.keyboard.press("Control+f");
  await expect(page.getByRole("searchbox")).toBeFocused();
  for (const width of [320, 375, 680, 900]) {
    await page.setViewportSize({ width, height: 660 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
      width,
    );
    await expect(page.getByRole("button", { name: "图片", exact: true })).toBeVisible();
  }
});

test("容量淘汰只移除指定记录，移动端不提供桌面自动采集开关", async ({ page }) => {
  await openShelf(page);
  const records = [entry(3, "最新"), entry(2, "中间"), entry(1, "保留的旧图片")];
  await page.evaluate((items) => {
    window.fixture.emit("stick-evicted", [2]);
    window.fixture.resolvePage!(items);
    window.fixture.emit("stick-state", {
      deviceName: "手机",
      groupId: null,
      peers: [],
      platform: "ios",
    });
  }, records);
  await expect(page.locator(".entries li pre")).toHaveText(["最新", "保留的旧图片"]);
  await expect(page.getByRole("button", { name: "颜色", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "设置" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible();
  await expect(page.getByRole("heading", { name: "通用" })).toBeVisible();
  await expect(page.getByRole("switch")).toHaveCount(0);
});

test("设置可修改历史保留时间、条数和图片保留时间，缩减时预览并确认", async ({ page }) => {
  await page.getByRole("button", { name: "存储与清理" }).click();
  await page.getByLabel("历史保留时间").selectOption("168", { timeout: 2500 });
  const limit = page.getByLabel("最多保留条数");
  await limit.fill("0");
  await expect(page.getByRole("button", { name: "保存设置" })).toBeDisabled();
  await limit.fill("25");
  await page.getByLabel("图片保留时间").selectOption("1");
  await page.getByRole("button", { name: "保存设置" }).click();
  await expect(page.getByText(/清理 3 条/)).toBeVisible();
  expect(await page.evaluate(() => window.fixture.saved)).toBeUndefined();
  await page.getByRole("button", { name: "确认清理" }).click();
  expect(await page.evaluate(() => window.fixture.saved)).toMatchObject({
    limit: 25,
    hours: 168,
    imageHours: 1,
  });
  await expect(page.getByRole("dialog")).not.toBeVisible();
});

for (const [edge, name] of Object.entries({ bottom: "底部", top: "顶部", left: "左侧", right: "右侧" })) {
  test(`${name}历史浮层溢出时不移动卡片，拖动细条后可点外部关闭`, async ({ page }) => {
    const side = edge === "left" || edge === "right";
    await page.setViewportSize({ width: 860, height: 600 });
    if (edge !== "bottom") {
      await page.getByRole("radio", { name }).check();
      await expect.poll(() => page.evaluate(() => window.fixture.saved?.edge)).toBe(edge);
    }
    await openShelf(page);
    const shelf = page.getByRole("dialog", { name: "快速粘贴" });
    const thumb = shelf.locator(".scroll-thumb");
    const first = shelf.locator(".entries li").first();
    await page.evaluate((one) => window.fixture.resolvePage!([one]), entry(1, "one"));
    await expect(first).toBeVisible();
    const before = await first.boundingBox();
    const panel = await shelf.boundingBox();
    if (side) expect(panel!.width).toBe(360);
    const scrollPosition = () => shelf.locator(".entries").evaluate((e) => e.scrollLeft + e.scrollTop);
    await expect(thumb).not.toBeVisible();
    await page.evaluate((items) => {
      for (const e of items) window.fixture.emit("stick-entry", e);
    }, Array.from({ length: 14 }, (_, i) => entry(i + 2, String(i))));
    await expect(shelf.locator(".entries li")).toHaveCount(15);
    expect(await first.boundingBox()).toEqual(before);
    expect(await shelf.boundingBox()).toEqual(panel);
    await expect(thumb).toBeVisible();
    const bar = (await thumb.boundingBox())!;
    expect(side ? bar.width : bar.height).toBe(3);
    await page.mouse.move(bar.x + bar.width / 2, bar.y + bar.height / 2);
    await page.mouse.down();
    await page.mouse.move(bar.x + (side ? 1 : 240), bar.y + (side ? 180 : 1));
    await page.mouse.up();
    await expect.poll(scrollPosition).toBeGreaterThan(0);
    const dragged = await scrollPosition();
    await page.mouse.move(before!.x + 40, before!.y + 40);
    await page.mouse.wheel(0, -50);
    await expect.poll(scrollPosition).toBeLessThan(dragged);
    await shelf.getByRole("searchbox").click();
    await page.mouse.click(panel!.x + 5, panel!.y + 40);
    await expect(shelf).toBeVisible();
    await page.mouse.click(edge === "left" ? 820 : 30, edge === "top" ? 570 : 30);
    await expect(shelf).not.toBeVisible();
    expect(await page.evaluate(() => window.fixture.copied)).toEqual([]);
  });
}

test.describe("触屏历史浮层", () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 730 } });
  test("输入时保留浮层，轻触背景关闭", async ({ page }) => {
    await expect(page.getByRole("button", { name: "快速粘贴", exact: true })).toBeEnabled();
    await page.evaluate(() => window.fixture.emit("stick-state", { platform: "android", peers: [] }));
    await openShelf(page);
    const shelf = page.locator("dialog.shelf");
    await shelf.getByRole("searchbox").tap();
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await expect(shelf).toBeVisible();
    await page.touchscreen.tap(100, 30);
    await expect(shelf).not.toBeVisible();
  });
});

test("桌面端切出窗口时关闭历史浮层", async ({ page }) => {
  await openShelf(page);
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect(page.locator("dialog.shelf")).not.toBeVisible();
});

test("主窗口没有历史，浮层按选择的边缘打开", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "通用" })).toBeVisible({ timeout: 2500 });
  await expect(page.getByRole("searchbox")).toHaveCount(0);
  expect(await page.evaluate(() => window.fixture.requests)).toEqual([]);
  await page.getByRole("radio", { name: "左侧" }).check();
  await expect.poll(() => page.evaluate(() => window.fixture.saved?.edge)).toBe("left");
  await page.getByRole("button", { name: "快速粘贴", exact: true }).click();
  await expect(page.getByRole("searchbox")).toBeVisible();
  const box = await page.getByRole("dialog", { name: "快速粘贴" }).boundingBox();
  expect(box!.x).toBeLessThan(20);
  expect(box!.width).toBeLessThan(500);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("searchbox")).toHaveCount(0);
});

test("托盘平台的启动开关读取系统状态，设置页不加载任何历史内容", async ({ page }) => {
  await expect(page.getByRole("button", { name: "快速粘贴", exact: true })).toBeEnabled({
    timeout: 2500,
  });
  await page.evaluate(() =>
    window.fixture.emit("stick-state", {
      deviceName: "工作电脑",
      groupId: null,
      peers: [],
      platform: "windows",
    }),
  );
  const startup = page.getByRole("switch", { name: /登录时自动启动/ });
  await expect(startup).toBeEnabled();
  await startup.check();
  await expect.poll(() => page.evaluate(() => window.fixture.autostart)).toBe(true);
  await expect(page.getByText(/系统托盘/).first()).toBeVisible();
  await page.evaluate(() =>
    window.fixture.emit("stick-entry", { id: 3, recency: 3, text: "private" }),
  );
  await expect(page.getByText("private")).toHaveCount(0);
  await expect(page.getByRole("searchbox")).toHaveCount(0);
  await page.getByRole("button", { name: "快捷键" }).click();
  await expect(page.getByText("打开设置")).toBeVisible();
  await page.evaluate(() => window.fixture.emit("stick-settings", null));
  await expect(page.getByRole("heading", { name: "通用" })).toBeVisible();
  expect(await page.evaluate(() => window.fixture.requests)).toEqual([]);
});

test("小尺寸偏好设置在桌面保持左右分栏，常用选项不需要滚动", async ({ page }) => {
  await expect(page.getByRole("button", { name: "快速粘贴", exact: true })).toBeEnabled();
  for (const platform of ["macos", "windows"]) {
    for (const [width, height] of [
      [600, 370],
      [550, 330],
    ]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(
        (platform) =>
          window.fixture.emit("stick-state", {
            deviceName: "办公电脑",
            groupId: "9c06ff91-8b34-4fad-8d71-6cc21121bce0",
            peers: [
              { id: "1", name: "客厅电脑", online: true },
              { id: "2", name: "家里的 Mac", online: false },
            ],
            platform,
            captureImages: true,
          }),
        platform,
      );
      for (const name of ["通用", "存储与清理", "设备与配对", "快捷键"]) {
        await page.getByRole("navigation").getByRole("button", { name }).click();
        await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
        const layout = await page.evaluate(() => {
          const nav = document.querySelector("nav")!.getBoundingClientRect();
          const main = document.querySelector("main")!;
          return {
            twoColumns: nav.right <= main.getBoundingClientRect().left,
            scrolls:
              document.documentElement.scrollHeight > innerHeight ||
              main.scrollHeight > main.clientHeight,
            overflows:
              document.documentElement.scrollWidth > innerWidth ||
              main.scrollWidth > main.clientWidth,
          };
        });
        expect(layout, platform + " " + name).toEqual({
          twoColumns: true,
          scrolls: false,
          overflows: false,
        });
        if (name === "通用") {
          await expect(page.getByRole("radio")).toHaveCount(4);
          const strip = await page.getByRole("radiogroup").boundingBox();
          expect(strip!.height).toBeLessThanOrEqual(36);
          await expect(page.getByRole("switch", { name: /自动记录图片/ })).toBeChecked();
          await expect(page.getByRole("switch", { name: /跨设备粘贴图片/ })).toBeChecked();
        }
      }
    }
  }
});

async function openMac(page: Page, access: "missing" | "pending" | "ready") {
  await expect(page.getByRole("button", { name: "快速粘贴", exact: true })).toBeEnabled();
  await page.evaluate(value => {
    window.fixture.access = value;
    window.fixture.emit("stick-state", {
      deviceName: "Mac",
      groupId: null,
      peers: [],
      platform: "macos",
    });
  }, access);
}

test("首次未授权先说明用途，点击后打开系统设置并自动识别授权，不重放粘贴", async ({ page }) => {
  await page.setViewportSize({ width: 550, height: 330 });
  await openMac(page, "missing");
  const guide = page.getByRole("dialog", { name: "开启自动粘贴" });
  await expect(guide).toBeVisible();
  await expect(guide).toContainText("辅助功能");
  await expect(guide).toContainText("密码框");
  await expect(guide).toContainText("⌘V");
  expect(await page.evaluate(() => window.fixture.settingsOpened)).toBe(0);
  expect(await page.evaluate(() => window.fixture.guideWindows)).toEqual([true]);
  await guide.getByRole("button", { name: "打开系统设置" }).click();
  await expect(guide).toContainText("等待授权");
  await page.evaluate(() => { window.fixture.access = "ready"; });
  await expect(guide).toContainText("已开启自动粘贴");
  await guide.getByRole("button", { name: "完成" }).click();
  await expect(guide).not.toBeVisible();
  await expect.poll(() => page.evaluate(() => window.fixture.guideWindows)).toEqual([true, false]);
  expect(await page.evaluate(() => window.fixture.settingsOpened)).toBe(1);
  expect(await page.evaluate(() => window.fixture.copied)).toEqual([]);
});

test("跳过后重启不再弹窗，仍可在通用里授权，跳转失败保留手动路径", async ({ page }) => {
  await openMac(page, "missing");
  await page.getByRole("button", { name: "稍后再说" }).click();
  await page.reload();
  await openMac(page, "missing");
  const button = page.getByRole("button", { name: "开启辅助功能" });
  await expect(button).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.evaluate(() => { window.fixture.openFails = true; });
  await button.click();
  const guide = page.getByRole("dialog");
  await expect(guide.getByRole("alert")).toContainText("隐私与安全性");
  await page.evaluate(() => { window.fixture.openFails = false; window.fixture.access = "pending"; });
  await guide.getByRole("button", { name: "打开系统设置" }).click();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(guide).toContainText("重新启动 Stick");
  await page.keyboard.press("Escape");
  await expect(guide).not.toBeVisible();
  expect(await page.evaluate(() => window.fixture.guideWindows)).toEqual([]);
});

test("已授权不打扰，撤销后重新聚焦会刷新，Windows 不请求辅助功能", async ({ page }) => {
  await openMac(page, "ready");
  await expect(page.getByText("辅助功能已授权")).toBeVisible();
  await page.evaluate(() => {
    window.fixture.access = "missing";
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.getByRole("button", { name: "开启辅助功能" })).toBeVisible();
  expect(await page.evaluate(() => window.fixture.guideWindows)).toEqual([]);
  await page.reload();
  await expect(page.getByRole("button", { name: "快速粘贴", exact: true })).toBeEnabled();
  await page.evaluate(() => window.fixture.emit("stick-state", { platform: "windows", peers: [] }));
  await expect(page.getByRole("switch", { name: /登录时自动启动/ })).toBeEnabled();
  expect(await page.evaluate(() => window.fixture.accessChecks)).toBe(0);
});

test("关闭 Mac 窗口也会结束引导，重新打开设置时不保留遮罩", async ({ page }) => {
  await openMac(page, "missing");
  await page.getByRole("button", { name: "打开系统设置" }).click();
  await expect(page.getByRole("dialog")).toContainText("等待授权");
  await page.evaluate(() => window.fixture.emit("stick-preferences-hidden", null));
  await expect(page.getByRole("dialog")).not.toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(page.getByRole("button", { name: "开启辅助功能" })).toBeVisible();
  expect(await page.evaluate(() => window.fixture.guideWindows)).toEqual([true]);
});
