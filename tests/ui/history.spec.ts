import { expect, test } from "@playwright/test";

type Entry = { id: number; text: string; source: string; createdAt: number };
declare global {
  interface Window {
    fixture: {
      emit(name: string, payload: unknown): void;
      resolvePage?: (entries: Entry[]) => void;
      copied: number[];
    };
  }
}
const entry = (id: number, text: string): Entry => ({
  id,
  text,
  source: "测试设备",
  createdAt: 1000,
});

test("淘汰边界覆盖并发快照、陈旧事件和分页，长文本按原 ID 复制", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const names = new Map<string, number>();
    const fixture: Window["fixture"] = {
      copied: [],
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
          args: { event: string; handler: number; id: number },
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
              return new Promise<Entry[]>((resolve) => {
                fixture.resolvePage = resolve;
              });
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
  const old = entry(120, "已淘汰");
  const kept = entry(145, "甲".repeat(399) + "😀" + "乙".repeat(2000));
  await page.evaluate(
    ({ old, kept }) => {
      const { emit, resolvePage } = window.fixture;
      emit("stick-entry", old);
      emit("stick-pruned", old.id);
      emit("stick-pruned", old.id - 1);
      emit("stick-entry", old);
      emit("stick-delivery", { id: old.id, total: 1, confirmed: 1 });
      resolvePage!(
        Array.from({ length: 30 }, (_, i) => ({ ...kept, id: kept.id - i })),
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
