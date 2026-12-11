import { expect, test } from "@playwright/test";

type Entry = { id: number; recency: number; text: string; source: string; createdAt: number };
declare global {
  interface Window {
    fixture: {
      emit(name: string, payload: unknown): void;
      resolvePage?: (entries: Entry[]) => void;
      copied: number[];
      deleted: number[];
      requests: { query: string; before: number | null }[];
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
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) {
          const id = callbacks.size + 1;
          callbacks.set(id, fn);
          return id;
        },
        async invoke(
          cmd: string,
          args: { event: string; handler: number; id: number; query: string; before: number | null },
        ) {
          switch (cmd) {
            case "plugin:event|listen":
              names.set(args.event, args.handler);
              return args.handler;
            case "get_state":
              return {
                deviceName: "测试机",
                groupId: "同组",
                peers: [],
                platform: "linux",
              };
            case "list_history":
              fixture.requests.push({query: args.query, before: args.before});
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
  await page.waitForFunction(() => !!window.fixture.resolvePage);
});

test("淘汰边界覆盖并发快照、陈旧事件和分页，长文本按原 ID 复制", async ({
  page,
}) => {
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
        Array.from({ length: 30 }, (_, i) => ({ ...kept, id: kept.id - i, recency: kept.recency - i })),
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
  await page.evaluate(() =>
    window.fixture.emit("stick-error", "剪贴板权限被拒绝"),
  );
  await expect(page.getByRole("alert")).toHaveText("剪贴板权限被拒绝");
  await page.getByRole("button", { name: /设备与配对/ }).click();
  await expect(
    page.getByRole("button", { name: "使用邀请加入" }),
  ).toBeDisabled();
  await page.evaluate(() =>
    window.fixture.emit("stick-state", {
      deviceName: "测试机",
      groupId: null,
      peers: [],
      platform: "linux",
    }),
  );
  await expect(
    page.getByRole("button", { name: "使用邀请加入" }),
  ).toBeEnabled();
});

test("重复制按 recency 置顶，合并分页快照并隔离每次投递", async ({ page }) => {
  const initial = Array.from({length: 30}, (_, i) => entry(100 - i, "记录" + i, 300 - i));
  const text = "乙".repeat(500) + "Needle";
  const old = entry(5, text, 210);
  const promoted = {...old, recency: 301, source: "新设备"};
  await page.evaluate((entries) => window.fixture.resolvePage!(entries), initial);
  const rows = page.locator(".entries li");
  await expect(rows).toHaveCount(30);
  await page.getByRole("button", {name: "加载更多"}).click();
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.before)).toBe(271);
  await page.evaluate(({old, promoted}) => {
    const f = window.fixture;
    f.emit("stick-entry", promoted);
    f.emit("stick-entry", old);
    f.resolvePage!([old]);
    f.emit("stick-delivery", {id: old.id, recency: old.recency, confirmed: 1, total: 1});
  }, {old, promoted});
  await expect(rows).toHaveCount(31);
  await expect(rows.first().locator("strong")).toHaveText("新设备");
  await expect(rows.first().locator("small")).toBeEmpty();
  await page.evaluate(() => window.fixture.emit("stick-pruned", 300));
  await expect(rows).toHaveCount(1);

  const search = page.getByRole("searchbox");
  await search.fill("无关");
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.query)).toBe("无关");
  await page.evaluate(({id, recency}) => {
    const f = window.fixture;
    f.resolvePage!([]);
    f.emit("stick-delivery", {id, recency, confirmed: 1, total: 1});
  }, promoted);
  await search.fill("needle");
  await expect.poll(() => page.evaluate(() => window.fixture.requests.at(-1)?.query)).toBe("needle");
  await page.evaluate(({old, promoted}) => {
    const f = window.fixture;
    f.emit("stick-entry", promoted);
    f.emit("stick-delivery", {id: old.id, recency: old.recency, confirmed: 0, total: 1});
    f.resolvePage!([]);
  }, {old, promoted});
  await expect(rows.first().locator("small")).toHaveText("已全部送达");
  await page.evaluate((e) => {
    const f = window.fixture;
    f.emit("stick-delivery", {id: e.id, recency: 302, confirmed: 1, total: 2});
  }, promoted);
  await expect(rows.first().locator("small")).toHaveText("已全部送达");
  await page.evaluate((e) => {
    const f = window.fixture;
    f.emit("stick-pruned", 301);
    f.emit("stick-entry", {...e, recency: 302});
    f.emit("stick-delivery", {id: e.id, recency: e.recency, confirmed: 1, total: 1});
  }, promoted);
  await expect(rows).toHaveCount(1);
  await expect(rows.first().locator("small")).toHaveText("已确认 1 / 2");
  await rows.first().getByRole("button", {name: "复制"}).click();
  await rows.first().getByRole("button", {name: "删除"}).click();
  await expect(rows).toHaveCount(0);
  expect(await page.evaluate(() => [window.fixture.copied, window.fixture.deleted, window.fixture.requests.length])).toEqual([[5], [5], 4]);
});
