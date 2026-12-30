import { cleanup, mount, Scroll, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Usb, UsbDevice, type UsbDeviceInfo, type UsbHotplugEvent } from "nsh-usb";

function formatHex16(value: number): string {
  return `0x${value.toString(16).padStart(4, "0")}`;
}

function formatError(err: unknown): string {
  if (err && typeof err === "object") {
    const code = "code" in err ? String((err as { code?: unknown }).code ?? "") : "";
    const message = "message" in err ? String((err as { message?: unknown }).message ?? err) : String(err);
    return code ? `[${code}] ${message}` : message;
  }
  return String(err);
}

function ActionButton(props: { label: string; disabled: boolean; primary?: boolean; onPress: () => void }) {
  const baseClass = props.primary
    ? "rounded-md bg-primary px-4 py-2 active:bg-primary/90"
    : "rounded-md border border-border bg-secondary px-4 py-2";
  const textClass = props.primary ? "text-primary-foreground" : "text-secondary-foreground";
  return (
    <View
      role="button"
      onPress={() => {
        if (!props.disabled) {
          props.onPress();
        }
      }}
      class={baseClass}
    >
      <Text class={textClass}>{props.label}</Text>
    </View>
  );
}

function App() {
  const busy = signal(false);
  const watching = signal(false);
  const scanStatus = signal("Idle — press Scan USB Devices to enumerate attached USB hardware");
  const watchStatus = signal("Hotplug watch inactive");
  const inspectionSummary = signal("Select a device to inspect its USB configuration descriptors");
  const devices = signal<UsbDeviceInfo[]>([]);
  const hotplugLog = signal<string[]>([]);

  let stopHotplug: (() => void) | null = null;

  const stopWatchInternal = () => {
    const stop = stopHotplug;
    stopHotplug = null;
    if (stop) {
      stop();
    }
    watching.set(false);
  };

  cleanup(() => {
    stopWatchInternal();
  });

  const scanDevices = async () => {
    busy.set(true);
    scanStatus.set("Scanning USB devices...");
    try {
      const found = await Usb.listDevices();
      devices.set(found);
      scanStatus.set(`Scan complete: ${found.length} USB device(s) detected`);
    } catch (err) {
      scanStatus.set(`Scan failed: ${formatError(err)}`);
    } finally {
      busy.set(false);
    }
  };

  const startWatch = () => {
    if (stopHotplug) {
      return;
    }
    try {
      stopHotplug = Usb.watchDevices((event: UsbHotplugEvent) => {
        const entry = `${event.kind}: ${formatHex16(event.device.vendorId)}:${formatHex16(event.device.productId)} (${event.device.product ?? event.device.id})`;
        hotplugLog.set([entry, ...hotplugLog()].slice(0, 20));
      });
      watching.set(true);
      watchStatus.set("Hotplug watch active");
    } catch (err) {
      watching.set(false);
      watchStatus.set(`Hotplug watch failed: ${formatError(err)}`);
    }
  };

  const stopWatch = () => {
    stopWatchInternal();
    watchStatus.set("Hotplug watch stopped");
  };

  const inspectDevice = async (dev: UsbDeviceInfo) => {
    busy.set(true);
    inspectionSummary.set(`Opening ${formatHex16(dev.vendorId)}:${formatHex16(dev.productId)}...`);
    let handle: UsbDevice | null = null;
    try {
      handle = await UsbDevice.open(dev.id);
      const configs = handle.configurations();
      const totalInterfaces = configs.reduce((sum, cfg) => sum + cfg.interfaces.length, 0);
      inspectionSummary.set(
        `Inspected ${formatHex16(dev.vendorId)}:${formatHex16(dev.productId)}: ${configs.length} config(s), ${totalInterfaces} interface(s)`,
      );
    } catch (err) {
      inspectionSummary.set(`Inspect failed: ${formatError(err)}`);
    } finally {
      handle?.close();
      busy.set(false);
    }
  };

  return (
    <Scroll class="flex-1 bg-background">
      <View class="p-6 gap-4">
        <Text class="text-2xl font-semibold text-foreground">USB Device Inspector</Text>
        <Text class="text-sm text-muted-foreground">
          Enumerate host USB devices and monitor live hotplug events with nsh-usb.
        </Text>

        <View class="flex-row gap-3">
          <ActionButton
            label="Scan USB Devices"
            primary
            disabled={busy()}
            onPress={() => void scanDevices()}
          />
          <ActionButton
            label="Start Hotplug Watch"
            disabled={watching()}
            onPress={startWatch}
          />
          <ActionButton
            label="Stop Hotplug Watch"
            disabled={!watching()}
            onPress={stopWatch}
          />
        </View>

        <View class="gap-1 rounded-md border border-border bg-card p-4">
          <Text class="text-sm font-medium text-foreground">{scanStatus()}</Text>
          <Text class="text-xs text-muted-foreground">{watchStatus()}</Text>
          <Text class="text-xs text-muted-foreground">{inspectionSummary()}</Text>
        </View>

        <View class="gap-2">
          <Text class="text-sm font-semibold text-foreground">{`Enumerated Devices (${devices().length})`}</Text>
          {devices().length === 0 ? (
            <View class="rounded-md border border-border bg-card p-4">
              <Text class="text-xs text-muted-foreground">
                No USB devices enumerated yet or none attached to this host.
              </Text>
            </View>
          ) : (
            <View class="gap-2">
              {devices().map((dev) => (
                <View class="flex-row items-center justify-between rounded-md border border-border bg-card p-3 gap-3">
                  <View class="gap-1 flex-1">
                    <Text class="text-sm font-medium text-foreground">
                      {`${formatHex16(dev.vendorId)}:${formatHex16(dev.productId)} · ${dev.product ?? "Unknown Product"}`}
                    </Text>
                    <Text class="text-xs text-muted-foreground">
                      {`Manufacturer: ${dev.manufacturer ?? "N/A"} · Bus ${dev.busNumber} Addr ${dev.deviceAddress} · Speed: ${dev.speed ?? "unknown"}`}
                    </Text>
                  </View>
                  <ActionButton
                    label="Inspect"
                    disabled={busy()}
                    onPress={() => void inspectDevice(dev)}
                  />
                </View>
              ))}
            </View>
          )}
        </View>

        {hotplugLog().length > 0 ? (
          <View class="gap-1 rounded-md border border-border bg-card p-4">
            <Text class="text-sm font-semibold text-foreground">Recent Hotplug Events</Text>
            {hotplugLog().map((line) => (
              <Text class="text-xs text-muted-foreground">{line}</Text>
            ))}
          </View>
        ) : null}
      </View>
    </Scroll>
  );
}

mount(() => (
  <Window id="main" title="nsh-usb Device Inspector" width={760} height={580}>
    {App}
  </Window>
));
