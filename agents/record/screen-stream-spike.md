# Streaming the box's screen: spike

**Written 2026-12-07.** One evening on the live Dragon Q8B box testing whether
the box can stream a browser to a remote viewer smoothly enough to watch and
take over, using its hardware H.264 encoder and an iroh connection. The
[browser spike](browser-spike.md) of 2026-10-07 got about 2 fps from a CDP
screencast over a relay and concluded that no change on the box could fix it.
This spike measured the other method. Nothing here is built into the product.

## Answer

The box streams a 1280×800 Chrome window at a steady 60 fps over our relay,
with sharp text, about 90 ms from the box's screen to the Mac's screen and
about 150 ms from a click on the Mac to its result on screen. It costs about
one CPU core and 415 MB of memory, measured while the embedding sidecar was
using most of the box's eight cores. The 2 fps on 10-07 came from the
method (JPEG screencast frames), not from the box or the relay.

## Setup

- **Box:** Radxa Dragon Q8B, kernel 7.0.11-qcom, Ubuntu 24.04. Its video
  block is `qcom-iris`, exposed as V4L2 mem2mem devices (`/dev/video1` is
  the encoder, NV12 in, H.264 or HEVC out). Packages added for the spike:
  `ffmpeg` (6.1), `xvfb`, `v4l-utils`, `x11-utils`, `xdotool`, `unzip`.
- **Source:** Chrome for Testing 158 linux-arm64 in Xvfb at 1280×800,
  showing a test page that scrolls text and moves a block every animation
  frame. Chrome rendered it at 60 fps in software.
- **Pipeline on the box:** `ffmpeg -f x11grab` → `format=nv12` →
  `h264_v4l2m2m` → FLV on stdout → a small Rust sender that reframes each
  picture and writes it to an iroh QUIC stream.
- **Viewer on the Mac:** the same binary dials the box by endpoint ID and
  relays the stream to a local page over a WebSocket. The page decodes with
  WebCodecs (`VideoDecoder`, hardware preferred) onto a canvas and sends
  clicks back over the same stream. The box injects them with `xdotool`.
- **Transport:** `virtues_iroh::build_endpoint` with the default relay, so
  the handshake and relay match the product's. H.264 went over an iroh
  stream instead of WebRTC because iroh already does the hole punching and
  relaying that WebRTC's ICE would add, and the box already holds an iroh
  identity.
- **Limits:** both box processes ran as transient system units with
  `MemoryMax`, `MemorySwapMax=0` and `CPUQuota`, per the 10-07 lesson.

The spike code lives outside the repo, in `~/virtues-spikes/screen-stream`
on the owner's Mac (about 300 lines of Rust and one HTML file).

## How latency was measured

- **Glass to glass:** the test page paints `Date.now()` as 32 black and
  white blocks each frame. The viewer reads them back from the decoded
  frame and compares with its own clock. The clock offset between the two
  machines comes from pings over the same connection, taking the sample with
  the lowest round trip; it stayed within 2 ms of zero.
- **Box emit to Mac:** each frame carries the box's time at the moment the
  sender read it from ffmpeg.
- **Click to photon:** a 33rd block flips on every mousedown on the box.
  The viewer times from its own click to the first decoded frame showing the
  flip, so no clock sync is involved.

## Results

The Mac and the box were on different networks. iroh could not hole-punch
between them, so every run below is relayed: either through a Tailscale DERP
relay (when the box's Tailscale address was available to iroh) or through
`relay.virtues.ch` (when the sender was bound to the box's Wi-Fi address only).

| Run | Path, round trip | fps | Bitrate | Glass to glass p50 / p95 | Box to Mac p50 / p95 | Click to photon |
|---|---|---|---|---|---|---|
| 30 fps | Tailscale DERP, ~35 ms | 30 | 1.0–2.2 Mbit/s | 80 / 194 ms | 25 / 138 ms | 100–130 ms, one 207 |
| 30 fps | relay.virtues.ch, ~90 ms | 30 | 1.6 Mbit/s | 105 / 122 ms | 50 / 62 ms | 157–192 ms, one 258 |
| 60 fps | relay.virtues.ch, ~90 ms | 60 | 2.4 Mbit/s | 92 / 101 ms | 49 / 55 ms | 148–185 ms |
| 60 fps, 4+4 encoder buffers | relay.virtues.ch, ~90 ms | 60 | 2.3 Mbit/s | 87 / 105 ms | 49 / 54 ms | 135–157 ms |

Each row is 300 frames of latency samples and 8 clicks. No decode errors
and no dropped frames in any run.

**Where the time goes.** Glass to glass minus box-to-Mac is the time spent on
the box from paint to encoded frame: about 55 ms at 30 fps and about 40 ms
at 60 fps. Half a capture interval of that is waiting for the next grab,
which is why 60 fps helps. Shrinking ffmpeg's V4L2 buffer counts to 4 and 4
changed the median by 5 ms, which is within run-to-run noise. Click to
photon is about one network round trip more than glass to glass, plus the
`xdotool` spawn.

**The DERP run's tail** (p95 194 ms) came from the network: box-to-Mac p95
was 138 ms on that path against 55 ms on our relay.

## What it costs on the box

| Measure | Value |
|---|---|
| Hardware encode, 1280×800 synthetic source | 380 fps, 0.7 s of CPU per 600 frames |
| Software x264 `ultrafast` for comparison | 3.4 s of CPU per 600 frames |
| Capture and color conversion (ffmpeg) at 30 / 60 fps | 0.25 / 0.5 core |
| Chrome animating at 60 fps, software rendering | 0.4 core, 385 MB |
| Sender plus ffmpeg at 60 fps | 0.55 core, 30 MB |

The box's load average was 7 to 10 for the whole spike because the
embedding sidecar was running a backfill on all cores, so these are numbers
under contention. Most of ffmpeg's CPU is the screen grab and the BGRA to
NV12 conversion. The encoder itself costs almost nothing.

## Traps found

- **Frame height must be a multiple of 16.** ffmpeg 6.1's `h264_v4l2m2m`
  segfaults at 1920×1080 and 1440×900 and works at 1920×1088, 1440×896 and
  1280×800. The kernel logged nothing.
- **The encoder gives ffmpeg no extradata.** The FLV sequence header is
  empty, the payloads stay Annex B (start codes) instead of length-prefixed,
  and every frame is flagged inter. The sender has to find SPS, PPS and IDR
  units in each frame itself and build the decoder configuration from them.
- **Chrome for Testing shows an "only for automated testing" bar** that
  pushes the page down about 50 px. Anything that reads pixels at fixed
  positions has to find them first.
- Chrome logged `Creation of StagingBuffer's SharedImage failed` repeatedly
  when run as a system unit, but rendered correctly.

## What this changes

The 10-07 record says no change on the box can fix the live view. That holds
for the CDP screencast it measured, and does not hold for a hardware-encoded
stream: frame rate and sharpness are fine even over the relay. The 10-07
decision that the owner's own browser runs on the owner's device is the
owner's and is unchanged. What this spike makes practical is a live view
with take-over for browsing the box does unattended, for the moment it hits
a login, a passkey, a two-factor code or a CAPTCHA.

## Not tested

- A direct path. The Mac was not on the box's LAN and hole punching failed
  between the two networks, so no direct number exists. Direct should remove
  most of the 49 ms box-to-Mac time.
- Packet loss. One reliable QUIC stream blocks every later frame behind a
  lost packet. A product version would send frames as datagrams or one
  stream per group of pictures and request a keyframe on loss.
- Popups. OAuth buttons open new windows, which the 10-07 spike found a
  single-tab view misses. In Xvfb they appear on the same screen, but nothing
  here moves them into view.
- Keyboard input, scroll, Retina-scale capture, audio, more than one viewer,
  and WebCodecs on iOS.

## Who it serves

- **Narrative seeker and quantified self:** nothing directly. Their answers
  come from data, not from watching a browser.
- **Tech prosumer:** an agent browsing on your own box that you can watch
  and take over from anywhere, smoothly enough to show someone.
- **Data sovereign:** the stream leaves the box only end-to-end encrypted,
  through the open relay or directly, and the browser session and its
  cookies stay on the box.
- **Recovery:** neutral.
