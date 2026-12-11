---
title: System requirements
description: What your server needs to run Virtues - operating system, RAM, storage, GPU and network - and what affects its speed.
updated: 2026-12-08
reviewed: 2026-12-08
---

## Hardware

- **8 GB of RAM.**
- **At least 128 GB of free space for your data.** Your server keeps
  everything it collects: recordings, photos, documents, mail and messages.
  With an iPhone, a Mac and Google connected, a server uses about 50 GB a
  year. At that rate, 128 GB lasts about two years and 256 GB about five.
- **An SSD (recommended).** The disk type affects search speed more than
  anything else. For what each type means, see
  [How Virtues uses storage](#how-virtues-uses-storage).
- **A 64-bit processor:** `x86_64` or `aarch64` on Linux, or Apple silicon
  (M1 or later) on a Mac. An Intel Mac can't run the server.
- **No GPU is required.** To make search faster with a GPU or NPU, follow
  [GPU and NPU acceleration](/docs/setup/accelerators).

Your server can be an old laptop, a mini PC, a Mac mini, a rack server you
already have, or a single-board computer with enough RAM. Whichever you
choose, keep it on 24/7. Your server writes your day pages at night, and your
devices send it data all day.

## Operating system

- **On Linux: Ubuntu 22.04 or later.** We test Virtues on Ubuntu 22.04, and
  haven't tested 26.04 yet.
- **On a Mac: macOS 26.2 or later,** the version the Virtues app needs.

## How to check each requirement

### On Linux

Run these on the machine that will become your server:

- **Memory:** run `free -h` and read the `total` column of the `Mem` row. A
  machine with 8 GB shows a little under 8, such as `7.6Gi` or `7.7Gi`,
  because the system reserves some RAM. That's enough.
- **Free space:** run `df -h /` and read the `Avail` column.
- **Processor:** run `uname -m`.
- **Ubuntu version:** run `cat /etc/os-release` and read the `VERSION` line.
- **Disk type:** the installer reports it before it installs anything.

### On a Mac

- **Chip, memory and macOS version:** open the Apple menu, choose **About This
  Mac**, and read the **Chip**, **Memory** and **macOS** lines.
- **Free space:** open **System Settings → General → Storage**.

## Devices you connect with

To use Virtues, open the app on one of these devices. For the first pairing,
your device must be on the same network as your server.

- **A Mac with macOS 26.2 or later**, with the Virtues desktop app.
- **An iPhone with iOS 26.2 or later**, with the Virtues app.

A web browser on another computer can't connect to your server. Use the app
instead. To pair one, follow the steps for your [Mac](/docs/setup/devices/mac) or
[iPhone](/docs/setup/devices/iphone).

## Next steps

When your machine meets these requirements, continue with
[Install Virtues on Linux](/docs/setup/install) or
[Install Virtues on a Mac mini](/docs/setup/install-mac-mini).

---

## How Virtues uses RAM

| Process | RAM |
|---|---|
| PostgreSQL and the Virtues server | About 2 GB together |
| Embedding model server, on the same machine | About 2 GB, and on Linux never more than 3 GB |
| A second embedding model server, while search switches to a new model | The same again, until the switch finishes |

Virtues starts the embedding model server with one request slot, no prompt
cache and a 2048-token context. A model server's own defaults reserve memory
for more slots and a prompt cache, which an 8 GB server can't spare.

On Linux, the embedding model server runs at a low CPU priority, so the rest
of Virtues comes first when both need the processor, and indexing still uses
idle cores. Linux stops and restarts it if it ever uses more than 3 GB, so it can't take the
memory the rest of your server needs. On a Mac, it runs without these limits.

If your embedding server runs on another computer, your Virtues server needs
about 2 GB less RAM once the CPU engine Virtues installed is stopped. If you
chose your own server during the install, Virtues never starts that engine.
If you switch later, `virtues configure-inference` prints the command that
stops it.

## How Virtues uses the network

- **Outgoing connections only.** Virtues doesn't need any incoming port, so
  there's no port forwarding to set up on your router. Your paired devices
  reach your server by its key. For how, see
  [Reaching your server](/docs/operate/reach).
- **Two sites during the install.** The installer looks up the newest release
  at `virtues.com`, then downloads it from `github.com`. PostgreSQL comes
  inside the release. The installer checks that it can reach `github.com`
  before it changes anything. On a network that only allows sites by name,
  allow both.

## How search uses the GPU

- **The model that writes your day pages and answers your questions doesn't
  run on your server,** so it needs no GPU. It runs in the cloud, through our
  gateway, which asks every model provider for zero data retention, except for
  models marked as not zero retention. If you bring your own AI key, your
  provider's own terms apply.
- **The CPU engine doesn't offload to the GPU.** The model's math overflows
  16-bit arithmetic, which some GPU paths use. If you set up your own GPU
  server, Virtues checks it when you connect it.
- **Search doesn't use a reranker**, a second model that re-sorts results. The
  small rerankers we tested sorted results worse than search alone, so search
  runs one model.
- **Search speed also depends on how fast your embedding server answers.** If
  you choose your own embedding server, the installer measures its median
  (p50) latency and grades it: under 100 ms, searches feel instant. Up to 400
  ms, they feel a little slow. Above that, every search has a noticeable wait.

## How Virtues uses storage

- **Installing.** Virtues uses about 4 GB on `/`, for PostgreSQL, the Virtues
  programs, the search model and working space.
- **Ongoing storage.** Virtues stores your data in two places: the PostgreSQL
  database, under `/var/lib/virtues-postgres`, and a file store for
  attachments, recordings and documents, under `/var/lib/virtues`. On a Mac,
  they're under `/usr/local/var/virtues-postgres` and `/usr/local/var/virtues`.
  If you install with `DATA_DIR=<folder>`, the installer puts the file store
  in that folder instead, for example on another disk. The database stays
  where it is. The command is under
  [Alternate ways to install](/docs/setup/install#alternate-ways-to-install).

**Search speed depends on your disk's type, such as SSD or microSD, not on its
size.** To check your disk type on Linux, read the **Storage** line the
installer prints before it installs anything. It names one of the types below
and warns you about a slow or unsafe disk, without stopping the install. On a
Mac, your data goes on the Mac's built-in SSD, the fastest type.

| Disk type | What to expect |
|---|---|
| NVMe or SATA SSD | The fastest type. Virtues is designed for it. |
| eMMC | Works up to about 100,000 items. Building a large search index is slow, and the storage wears out over time. |
| microSD | Search feels slow, and the card wears out under the database's constant writes. |
| USB-attached disk | Works, but some USB adapters report data as saved before it is, so a power cut can corrupt it. |
| Hard disk | Each search takes several seconds. |
| NFS or SMB network share | Unsafe. PostgreSQL on a network share can corrupt your data. |

Note: some disks confirm a write before the data is physically saved, so a
power cut can still lose it. The installer times `fsync` to catch this, and
warns you when a disk's numbers are impossible for its type.
