# Manifest

A clean device manager for Linux, in a window. Every piece of hardware in your computer and
everything plugged into it, its driver and its live state, on one screen. Like the device manager
on Windows, but it reads sysfs, so it needs no root and no daemon.

- **Every device once**: graphics, monitors, disks, network, Bluetooth, audio, cameras,
  keyboards and pointers, power, USB devices and system devices. A network card, its interface
  and its radio switch are one row, not three.
- **Peripherals**: USB keyboards, mice and receivers with each input they provide. Paired
  Bluetooth headphones, keyboards and mice, with their battery, and a Connect button. Headphones
  in the audio jack.
- **Live**: plug something in and it shows at once with a "New" tag, from kernel uevents. The
  processor clock, load and temperature and the battery charge update every two seconds.
- **Drivers**: the driver and kernel module of each device, and the modules that would fit a
  device that has none. Fingerprint readers and other devices that work through a program are
  not marked as broken.
- **Details**: PCI and USB IDs, PCIe link speed, USB speed and port, disk model, serial and
  partitions with their use, monitor name, size and native mode from EDID, battery health and
  charge cycles. Click a value to copy it. Click "Connected to" to walk the device tree.
- **Actions**: eject a USB drive, mount or unmount its partitions, turn the Wi-Fi or Bluetooth
  radio on or off, connect or disconnect a paired Bluetooth device.
- **Add a Bluetooth device**: lists the devices in pairing mode nearby with their signal, then
  pairs, trusts and connects the one you pick. Passkeys and PINs show in the window.
- **Copy details**: every value of a device as text, for a bug report or a forum post.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

`manifest --list` prints the same list in a terminal. `--list --details` prints every value.

## Install

Reads `/usr/share/hwdata` for device names. Eject and mount need udisks2, Bluetooth needs BlueZ,
headphone detection needs PipeWire or PulseAudio (`pactl`).

```
yay -S soroi-manifest-bin    # prebuilt
yay -S soroi-manifest        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh manifest
```

## Develop

```
cargo run -p manifest                 # this machine
cargo run -p manifest -- --demo       # made-up devices, for screenshots
cargo run -p manifest -- --list       # the list as text
cargo test -p manifest
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.

## Keys

| Key                   | Action                                 |
| --------------------- | -------------------------------------- |
| `/` or `Ctrl F`       | Filter by name, driver, ID or node     |
| `↑` `↓` `PgUp` `PgDn` | Select a device                        |
| `Enter`               | Eject, or connect a Bluetooth device   |
| `Ctrl C`              | Copy the details of the device         |
| `R` or `F5`           | Scan again                             |
| `Esc`                 | Clear the filter                       |

## License

MIT
