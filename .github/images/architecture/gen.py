#!/usr/bin/env python3
"""Generate the README architecture diagram (light + dark).

GitHub's markdown sanitizer strips inline <svg>, so the diagram ships as two
committed files that the README switches between with a <picture>. Edit here
and re-run; never hand-edit the .svg files.

    python3 .github/images/architecture/gen.py

The diagram answers one question: what runs where, and what travels between
the parts. Four bands run top to bottom: your devices, your server, our
services, other companies. An arrow points from the part that starts a
request. Every label names its actor, so a reader can check each one against
agents/build/privacy-boundary.md.
"""
import html
import os

OUT = os.path.dirname(os.path.abspath(__file__))
SANS = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"

# Each theme is a full palette: ink for text and lines, mute for labels, and a
# fill and an edge for each of the three kinds of band.
THEMES = {
    "light": dict(ink="#1f2328", mute="#4d555e", edge="#b9bec5", yours="#f4f5f6",
                  boxfill="#ffffff", ours="#e3effc", ours_edge="#6da4dd",
                  theirs="#fbf0dc", theirs_edge="#d3a44f"),
    "dark": dict(ink="#e6e8eb", mute="#aab1ba", edge="#474d55", yours="#1c2026",
                 boxfill="#0f1318", ours="#14304f", ours_edge="#4f8fd1",
                 theirs="#3a2c10", theirs_edge="#b3893d"),
}

W, H = 900, 785
# Labels stay at 12px or more: GitHub shows the diagram about 830px wide.
LABEL_SIZE = 12


def render(t):
    bands, lines, shapes = [], [], []
    fills = {"yours": (t["yours"], t["edge"]), "ours": (t["ours"], t["ours_edge"]),
             "theirs": (t["theirs"], t["theirs_edge"])}

    def band(x, y, w, h, label, kind):
        fill, edge = fills[kind]
        bands.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="10" '
                     f'fill="{fill}" stroke="{edge}" stroke-width="1.2"/>')
        bands.append(f'<text x="{x + 16}" y="{y + 22}" font-size="13" font-weight="700" '
                     f'fill="{t["ink"]}">{label}</text>')

    def box(x, y, w, h, title, sub, kind=None):
        fill, edge = fills[kind] if kind else (t["boxfill"], t["ink"])
        cx = x + w / 2
        shapes.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="6" '
                      f'fill="{fill}" stroke="{edge}" stroke-width="1.2"/>')
        shapes.append(f'<text x="{cx}" y="{y + h / 2 - 4}" text-anchor="middle" font-size="14" '
                      f'font-weight="600" fill="{t["ink"]}">{html.escape(title)}</text>')
        shapes.append(f'<text x="{cx}" y="{y + h / 2 + 14}" text-anchor="middle" '
                      f'font-size="{LABEL_SIZE}" fill="{t["mute"]}">{html.escape(sub)}</text>')

    def label(x, y, rows, anchor="start"):
        for i, row in enumerate(rows):
            shapes.append(f'<text x="{x}" y="{y + 16 * i}" text-anchor="{anchor}" '
                          f'font-size="{LABEL_SIZE}" fill="{t["mute"]}">{html.escape(row)}</text>')

    def line(d, *, arrow=True, two_way=False, dashed=False):
        end = ' marker-end="url(#end)"' if arrow else ""
        start = ' marker-start="url(#start)"' if two_way else ""
        dash = ' stroke-dasharray="5 4"' if dashed else ""
        lines.append(f'<path d="{d}" fill="none" stroke="{t["ink"]}" stroke-width="1.4"'
                     f'{end}{start}{dash}/>')

    # Your devices
    band(10, 10, 880, 100, "Your devices", "yours")
    box(250, 40, 410, 58, "Virtues app for Mac and iPhone",
        "Shows your pages and collects data from your device")

    # The app and your server: one encrypted connection, direct or through the relay.
    line("M340 100 L340 242", two_way=True)
    label(328, 136, ["The app connects to your server directly,",
                     "and the connection is encrypted end to end.",
                     "It sends device data, and your server",
                     "sends your pages back."], "end")
    line("M520 128 L520 100", dashed=True)
    line("M520 188 L520 242", dashed=True)
    box(440, 130, 160, 56, "Virtues Relay", "Forwards encrypted traffic", "ours")
    label(612, 136, ["The app and your server use Virtues Relay",
                     "when they can't connect directly.",
                     "The connection is still encrypted,",
                     "and Virtues Relay can't decrypt it."])

    # Your server
    band(10, 210, 880, 112, "Your server", "yours")
    box(24, 244, 206, 64, "Postgres and a file store", "Core stores your data here")
    box(250, 244, 410, 64, "Core", "One Rust program")
    box(680, 244, 196, 64, "Search", "Core searches with this model")
    line("M230 276 L250 276", arrow=False)
    line("M660 276 L680 276", arrow=False)

    # What Core starts
    line("M330 308 L330 470")
    label(318, 366, ["Core sends AI requests, web searches,",
                     "bank data requests, and on a subscription,",
                     "Gmail and Google Calendar requests."], "end")
    line("M560 308 L560 470")
    label(548, 404, ["Core checks your account", "and subscription."], "end")
    line("M640 308 L640 412 L863 412 L863 690")
    # Without a subscription, Core reaches Google itself: a branch into the Google box.
    line("M863 640 L560 640 L560 690")
    label(652, 352, ["Core connects to these companies",
                     "directly, and to Google when you",
                     "have no subscription."])

    # Our services
    band(10, 440, 825, 112, "Our services", "ours")
    box(150, 472, 360, 64, "virtues-api", "Passes each request on to another company")
    box(540, 472, 280, 64, "virtues-atlas", "Stores your account and takes payments")
    line("M180 536 L180 690")
    label(192, 592, ["virtues-api sends AI requests and web",
                     "searches through the Vercel AI Gateway."])
    line("M440 536 L440 690")
    label(452, 592, ["virtues-api sends Google requests through Truto,",
                     "and bank requests through Plaid."])

    # Other companies
    band(10, 660, 880, 112, "Other companies", "theirs")
    box(40, 692, 280, 64, "Model and search providers", "Answer AI requests and web searches")
    box(340, 692, 245, 64, "Google and your bank", "Return your mail, calendar, and bank data")
    box(600, 692, 276, 64, "Your AI provider, other accounts",
        "Notion, Strava, X, GitHub, meeting tools")

    head = f'fill="{t["ink"]}"'
    defs = (
        '<defs>'
        '<marker id="end" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" '
        f'markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" {head}/></marker>'
        '<marker id="start" viewBox="0 0 10 10" refX="1" refY="5" markerWidth="7" '
        f'markerHeight="7" orient="auto"><path d="M10 0L0 5L10 10z" {head}/></marker>'
        '</defs>'
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" '
        f'height="{H}" font-family="{SANS}" role="img" aria-label="Virtues architecture">'
        + defs + "".join(bands) + "".join(lines) + "".join(shapes) + "</svg>\n"
    )


for name, t in THEMES.items():
    with open(os.path.join(OUT, f"architecture-{name}.svg"), "w") as f:
        f.write(render(t))
    print(f"architecture-{name}.svg  {W}x{H}")
