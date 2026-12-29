import { expect, open, test } from "nsh/test";

test("enumerates USB devices and toggles hotplug watcher cleanly", async () => {
  const app = await open("./App.tsx");

  await app.press("Scan USB Devices");
  await app.waitUntil(() => app.texts().some((line) => line.startsWith("Scan complete:")), {
    timeout: 10000,
  });
  expect(app.texts().some((line) => line.includes("USB device(s) detected"))).toBe(true);

  await app.press("Start Hotplug Watch");
  await app.waitFor("text:Hotplug watch active");

  await app.press("Stop Hotplug Watch");
  await app.waitFor("text:Hotplug watch stopped");
});
