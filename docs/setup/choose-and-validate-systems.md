---
title: Choose and validate your systems
description: What your server needs to run Virtues: Operating systems, RAM, storage, GPU and network - and what affects its speed.
updated: 2026-12-08
reviewed: 2026-12-08
---

## Hardware and Software System Requirements

You must select a hardware and software system that are compatible with Virtues.
Your hardware will stay on 24/7 because the server writes your Day Pages at
night, and your devices send it data continuously. After you choose your
systems, validate the requirements outlined below.

### Hardware Requirements

Before you choose a system, review the necessary requirements to run Virtues.

- 8 GB of RAM
- 128 GB of free space
- An SSD
- 64-bit processor

**Note**: No GPU is required. You can make searches faster with a GPU or NPU.
[Follow GPU and NPU setup](/docs/setup/accelerators).

### Software Requirements

Your operating system must be on the following versions:

- **On Linux**: Ubuntu 22.04 or later.
- **On a Mac**: macOS 26.2 or later.

<!-->

- **Free Space on what is this called**: Minimum of 128 GB of free space:
- **At least 128 GB of free space for your data.** Your server keeps everything
  it collects: recordings, photos, documents, mail and messages. With an iPhone,
  a Mac and Google connected, a server uses about 50 GB a year. At that rate,
  128 GB lasts about two years and 256 GB about five.
- **An SSD (recommended).** The disk type affects search speed more than
  anything else. For what each type means, see
  [How Virtues uses storage](#how-virtues-uses-storage).
- **A 64-bit processor:** `x86_64` or `aarch64` on Linux, or Apple silicon (M1
  or later) on a Mac. An Intel Mac can't run the server.
- **No GPU is required.** To make search faster with a GPU or NPU, follow
  [GPU and NPU acceleration](/docs/setup/accelerators).

Your server can be an old laptop, a mini PC, a Mac mini, a rack server you
already have, or a single-board computer with enough RAM. Whichever you choose,
keep it on 24/7. Your server writes your day pages at night, and your devices
send it data all day.

## Operating system

- **On Linux: Ubuntu 22.04 or later.** We test Virtues on Ubuntu 22.04, and
  haven't tested 26.04 yet.
- **On a Mac: macOS 26.2 or later,** the version the Virtues app needs. -->

## Validate your systems

It's optional to validate your systems formally. You can verify with the steps
below:

## Validate Linux system requirements

In your command line interface on your server: ?????????????

1. To verify 8GB of memory, run `free -h`.
   - In the `total` column of the `Mem` row, confirm you see a number below 8.
     For example, `7.6Gi` or `7.7Gi`.
2. To verify 128 GB compatability, run `df -h /` > check the `Avail` column.
3. To verify SSD compatability, run `uname -m`.
4. To verify Ubuntu version, run `cat /etc/os-release` > read the `VERSION`
   line.
5. Verify disk type HOW?????????????????????

<!--

- **Memory:** run `free -h` and read the `total` column of the `Mem` row. A
  machine with 8 GB shows a little under 8, such as `7.6Gi` or `7.7Gi`, because
  the system reserves some RAM. That's enough.
- **Free space:** run `df -h /` and read the `Avail` column.
- **Processor:** run `uname -m`.
- **Ubuntu version:** run `cat /etc/os-release` and read the `VERSION` line.
- **Disk type:** the installer reports it before it installs anything.
-->

#### Validate Mac requirements

Open your Mac to verify these requirements.

1. At the top left, open the Apple menu > **About This Mac**.
2. Verify the following:
   1. **Chip**:
   2. **Memory**:
   3. **macOS**:
3. Open the Apple menu > **System Settings**.
4. In System Settings, open the **General** tab > **Storage**.
5. Verify the following: ????????

## Next steps

When your machine meets these requirements, continue with
[Install Virtues on Linux](/docs/setup/install) or
[Install Virtues on a Mac mini](/docs/setup/install-mac-mini).

---

workflow

1. choose nad validate systems
2. set up mac or linux hardware
3. connect a device for the first time > enable collectors
4. good to go
